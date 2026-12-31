//! Куда повёрнут датчик: гироскоп и акселерометр — в кватернион. Компас не нужен.
//!
//! Гироскоп точен секунды, акселерометр — в среднем: в повороте он показывает не вниз, а вдоль ноги, и верить ему сразу
//! нельзя — наклона не станет вовсе. VQF сглаживает его в земных осях, где левые и правые повороты гасят друг друга.

use crate::math::{degrees, radians, Quat, Vec3};
use crate::packet::Sample;

/// За сколько секунд верить акселерометру. У VQF по умолчанию 3 с, но на длинной или неравной дуге кант врёт на 7°, а за
/// 8 с — не больше 4 на любой; дольше — копится уход гироскопа. Числа — `sim/examples/trust.rs`.
const TRUST_S: f32 = 8.0;
const G: f32 = 9.80665;
/// Ноль гироскопа известен, когда ошибка его оценки меньше, °/с.
const KNOWN: f32 = 0.2;

/// Ноль гироскопа, каким он пришёл с завода. По паспорту LSM6DS3 это до ±10 °/с, а VQF ищет не дальше ±2. Полежал датчик
/// полторы секунды смирно — среднее и есть ноль.
#[derive(Clone, Copy, Debug, Default)]
struct Zero {
    offset: Option<Vec3>,
    gyro: Vec3,
    accel: Vec3,
    /// Самый дальний от первого отсчёт этого отрезка — и сам первый.
    first: Sample,
    count: u32,
}

/// Смирно: гироскоп гуляет не больше стольких °/с, акселерометр — стольких g.
const STILL_GYRO: f32 = 1.5;
const STILL_ACCEL: f32 = 0.04;
const STILL_S: f32 = 1.5;

impl Zero {
    fn next(&mut self, sample: Sample, rate_hz: f32) -> Option<Vec3> {
        let still = self.count > 0
            && degrees((sample.gyro - self.first.gyro).norm()) < STILL_GYRO
            && (sample.accel - self.first.accel).norm() < STILL_ACCEL;
        if !still {
            *self = Zero { offset: self.offset, first: sample, ..Zero::default() };
        }
        self.gyro = self.gyro + sample.gyro;
        self.accel = self.accel + sample.accel;
        self.count += 1;
        if self.offset.is_none() && self.count as f32 >= STILL_S * rate_hz {
            self.offset = Some(self.gyro * (1.0 / self.count as f32));
        }
        self.offset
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
        let known = self.zero.offset.is_some();
        let offset = self.zero.next(sample, self.rate_hz).unwrap_or_default();
        if !known && self.zero.offset.is_some() {
            self.filter.reset_state(); // до сих пор он крутился с заводским нулём
        }
        let gyro = sample.gyro - offset;
        let accel = sample.accel * G;
        self.filter.update([gyro.x, gyro.y, gyro.z], [accel.x, accel.y, accel.z], None);
        let turn = self.filter.quat_6d();
        Quat::new(turn.0, turn.1, turn.2, turn.3)
    }

    /// Ноль гироскопа измерен: датчик полежал или постоял спокойно.
    pub fn settled(&self) -> bool {
        self.zero.offset.is_some() && self.filter.bias_estimate().1 < radians(KNOWN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
