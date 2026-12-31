//! Куда повёрнут датчик: гироскоп и акселерометр — в кватернион. Компас не нужен.
//!
//! Гироскоп точен секунды, акселерометр — в среднем: в повороте он показывает не вниз, а вдоль ноги, и верить ему сразу
//! нельзя — наклона не станет вовсе. VQF сглаживает его в земных осях, где левые и правые повороты гасят друг друга.

use crate::math::{degrees, Quat, Vec3};
use crate::packet::Sample;

/// За сколько секунд верить акселерометру. У VQF по умолчанию 3 с, но на длинной или неравной дуге кант врёт на 7°, а за
/// 8 с — не больше 4 на любой; дольше — копится уход гироскопа. Числа — `sim/examples/trust.rs`.
const TRUST_S: f32 = 8.0;
const G: f32 = 9.80665;

/// Ноль гироскопа. С завода он врёт до ±10 °/с (паспорт LSM6DS3), а VQF ищет не дальше ±2. Полежал датчик полторы секунды
/// смирно — среднее и есть ноль. Записанный раньше ноль на морозе уползает: на столе — и только там, на теле так тихо не
/// бывает — он меряется заново.
#[derive(Clone, Copy, Debug, Default)]
struct Zero {
    offset: Option<Vec3>,
    /// Нынешний смирный отрезок: его первый отсчёт, сумма, сколько в нём отсчётов и насколько далеко они уходили, °/с.
    first: Sample,
    gyro: Vec3,
    count: u32,
    spread: f32,
}

/// Смирно: гироскоп гуляет не больше стольких °/с, акселерометр — стольких g.
const STILL_GYRO: f32 = 1.5;
const STILL_ACCEL: f32 = 0.04;
const STILL_S: f32 = 1.5;
/// На столе: гуляет не больше стольких °/с столько секунд. Ноль ушёл больше чем на столько °/с — взять новый; а ушёл дальше
/// десяти — это не ноль, а датчик едет на чём-то и поворачивает.
const TABLE_GYRO: f32 = 0.5;
const TABLE_S: f32 = 4.0;
const STALE: f32 = 0.5;
const ABSURD: f32 = 10.0;

impl Zero {
    /// Ноль на этот отсчёт; `true` — он только что стал другим.
    fn next(&mut self, sample: Sample, rate_hz: f32) -> (Vec3, bool) {
        let apart = degrees((sample.gyro - self.first.gyro).norm());
        let still = self.count > 0 && apart < STILL_GYRO && (sample.accel - self.first.accel).norm() < STILL_ACCEL;
        if !still {
            *self = Zero { offset: self.offset, first: sample, ..Zero::default() };
        }
        self.gyro = self.gyro + sample.gyro;
        self.count += 1;
        self.spread = if still { self.spread.max(apart) } else { 0.0 };
        let (seconds, mean) = (self.count as f32 / rate_hz, self.gyro * (1.0 / self.count as f32));
        let fresh = match self.offset {
            None => seconds >= STILL_S,
            Some(offset) => {
                let gone = degrees((mean - offset).norm());
                seconds >= TABLE_S && self.spread < TABLE_GYRO && gone > STALE && gone < ABSURD
            }
        };
        if fresh {
            self.offset = Some(mean);
        }
        (self.offset.unwrap_or_default(), fresh)
    }
}

pub struct Fusion {
    filter: vqf_rs::VQF,
    zero: Zero,
    rate_hz: f32,
}

impl Fusion {
    /// `rate_hz` — настоящая частота отсчётов, а не паспортная: у LSM6DS3 она гуляет на проценты, и на столько же ошибётся
    /// каждый поворот. Датчик меряет её по кварцу при включении.
    pub fn new(rate_hz: f32) -> Self {
        Fusion::trusting(rate_hz, TRUST_S)
    }

    /// То же со своим доверием к акселерометру — сравнивать.
    pub fn trusting(rate_hz: f32, trust_s: f32) -> Self {
        let params = vqf_rs::Params { tau_acc: trust_s, ..vqf_rs::Params::default() };
        Fusion { filter: vqf_rs::VQF::new(1.0 / rate_hz, None, None, Some(params)), zero: Zero::default(), rate_hz }
    }

    /// Ноль гироскопа, рад/с, известен заранее: измерен раньше и записан в датчик, или его уже вычла система телефона.
    pub fn set_zero(&mut self, offset: Vec3) {
        self.zero.offset = Some(offset);
    }

    /// Ноль гироскопа, рад/с, — записать в датчик.
    pub fn zero(&self) -> Option<Vec3> {
        self.zero.offset
    }

    pub fn next(&mut self, sample: Sample) -> Quat {
        let (offset, fresh) = self.zero.next(sample, self.rate_hz);
        if fresh {
            self.filter.reset_state(); // до сих пор он крутился с чужим нулём
        }
        let gyro = sample.gyro - offset;
        let accel = sample.accel * G;
        self.filter.update([gyro.x, gyro.y, gyro.z], [accel.x, accel.y, accel.z], None);
        let turn = self.filter.quat_6d();
        Quat::new(turn.0, turn.1, turn.2, turn.3)
    }

    /// Ноль гироскопа известен: измерен сейчас — датчик полежал смирно — или раньше.
    pub fn settled(&self) -> bool {
        self.zero.offset.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::radians;

    #[test]
    fn a_factory_zero_of_ten_degrees_a_second_is_found_at_rest() {
        let mut fusion = Fusion::new(104.0);
        let crooked = Vec3::new(radians(9.0), radians(-7.0), radians(5.0));
        let mut turn = Quat::NONE;
        for step in 0..600 {
            let shake = radians(0.1) * libm::sinf(step as f32);
            turn = fusion.next(Sample { gyro: crooked + Vec3::new(shake, shake, -shake), accel: Vec3::UP });
        }
        assert!(fusion.settled());
        assert!(degrees((fusion.zero().unwrap() - crooked).norm()) < 0.1);
        assert!(degrees(libm::acosf(turn.up().z)) < 0.5);
    }

    #[test]
    fn a_moving_sensor_has_no_zero_yet() {
        let mut fusion = Fusion::new(104.0);
        for step in 0..600 {
            let swing = radians(40.0) * libm::sinf(step as f32 * 0.05);
            fusion.next(Sample { gyro: Vec3::new(swing, 0.0, 0.0), accel: Vec3::UP });
        }
        assert!(fusion.zero().is_none() && !fusion.settled());
    }

    /// Датчик лежит, ноль гироскопа такой, °/с, шумит на столько.
    fn lie(fusion: &mut Fusion, zero: f32, noise: f32, seconds: u32) {
        for step in 0..seconds * 104 {
            let hiss = radians(noise) * libm::sinf(step as f32 * 2.3);
            fusion.next(Sample { gyro: Vec3::new(radians(zero) + hiss, 0.0, hiss), accel: Vec3::UP });
        }
    }

    #[test]
    fn a_remembered_zero_is_believed_at_once_and_measured_again_on_the_table() {
        let mut fusion = Fusion::new(104.0);
        fusion.set_zero(Vec3::new(radians(3.0), 0.0, 0.0));
        lie(&mut fusion, 0.0, 0.1, 1);
        assert!(fusion.settled());
        lie(&mut fusion, 0.0, 0.1, 5); // на морозе ноль ушёл на три градуса
        assert!(degrees(fusion.zero().unwrap().norm()) < 0.1);
    }

    #[test]
    fn a_slow_turn_of_the_body_is_not_a_zero() {
        let mut fusion = Fusion::new(104.0);
        fusion.set_zero(Vec3::default());
        lie(&mut fusion, 3.0, 0.6, 20); // сидит в автобусе, автобус поворачивает
        assert_eq!(fusion.zero(), Some(Vec3::default()));
    }
}
