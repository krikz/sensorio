//! Что датчик шлёт телефону по BLE. Числа — младшим байтом вперёд.
//!
//! Поза — раз в 40 мс, 42 байта. Обычного пакета BLE (20 байт) мало: телефон просит MTU побольше.
//!
//! | Байты | Что |
//! |---|---|
//! | 0 | номер пакета: по пропуску видно, что радио потеряло |
//! | 1 | состояние, см. [`state`] |
//! | 2–3 | батарея, мВ |
//! | 4–7 | когда снят последний поворот, 1/32768 с |
//! | 8–9 | наибольшее ускорение за эти 40 мс, тысячные g: по поворотам не видно ни приземления, ни удара пяткой |
//! | 10–41 | четыре поворота, старший первым: `w x y z`, каждый — 16 бит, единица — 32767 |
//!
//! Сырой звук датчика — по просьбе: на нём проверяют и доводят само ядро.
//!
//! | Байты | Что |
//! |---|---|
//! | 0, 1 | номер и состояние, как у позы |
//! | 2 | сколько отсчётов |
//! | 3 | отсчётов в секунду, делённое на 2 |
//! | 4–7 | когда снят последний, 1/32768 с |
//! | дальше | по 12 байт: гироскоп `x y z` (0,07 °/с), акселерометр `x y z` (0,488 тысячных g) — как отдаёт LSM6DS |

use crate::math::{radians, Quat, Vec3};

/// Служба датчика. Поза и сырой звук приходят сами, стоит подписаться; толчок телефон пишет: два байта — сколько
/// миллисекунд трясти моторчиком.
pub const SERVICE: &str = "5e4501a0-7c1e-4b5a-9a3d-0c6b7f5e2d10";
pub const POSE: &str = "5e4501a1-7c1e-4b5a-9a3d-0c6b7f5e2d10";
pub const RAW: &str = "5e4501a2-7c1e-4b5a-9a3d-0c6b7f5e2d10";
pub const NUDGE: &str = "5e4501a3-7c1e-4b5a-9a3d-0c6b7f5e2d10";

/// Биты состояния.
pub mod state {
    /// Заряжается.
    pub const CHARGING: u8 = 1;
    /// Батарея вот-вот сядет.
    pub const LOW: u8 = 1 << 1;
    /// Датчик упёрся в предел: удар или падение.
    pub const CLIPPED: u8 = 1 << 2;
    /// Ноль гироскопа ещё не измерен: положить датчик на две секунды.
    pub const SETTLING: u8 = 1 << 3;
}

/// Отсчётов часов датчика в секунде.
pub const TICKS: u32 = 32_768;
/// Поворотов в пакете и сколько между ними отсчётов часов: 10 мс.
pub const TURNS: usize = 4;
pub const STEP: u32 = 328;
/// Столько места занимают поза и самый большой сырой пакет (MTU 247 без трёх служебных байт).
pub const POSE_LEN: usize = 10 + TURNS * 8;
pub const RAW_MOST: usize = 19;
const RAW_HEAD: usize = 8;
const RAW_ONE: usize = 12;
/// Сколько стоит единица сырого отсчёта: °/с и g. Так отдают все LSM6DS на пределах ±2000 °/с и ±16 g.
const GYRO_UNIT: f32 = 0.07;
const ACCEL_UNIT: f32 = 0.000_488;

/// Поза одного датчика за 40 мс.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub number: u8,
    pub state: u8,
    pub battery_mv: u16,
    pub at: u32,
    pub jolt_mg: u16,
    pub turns: [Quat; TURNS],
}

impl Pose {
    pub fn write(&self) -> [u8; POSE_LEN] {
        let mut out = [0; POSE_LEN];
        out[0] = self.number;
        out[1] = self.state;
        out[2..4].copy_from_slice(&self.battery_mv.to_le_bytes());
        out[4..8].copy_from_slice(&self.at.to_le_bytes());
        out[8..10].copy_from_slice(&self.jolt_mg.to_le_bytes());
        for (turn, place) in self.turns.iter().zip(out[10..].chunks_exact_mut(8)) {
            for (value, two) in [turn.w, turn.x, turn.y, turn.z].iter().zip(place.chunks_exact_mut(2)) {
                two.copy_from_slice(&(libm::roundf(value * 32767.0) as i16).to_le_bytes());
            }
        }
        out
    }

    /// Пакет — или `None`: он не той длины, или в нём не повороты.
    pub fn read(bytes: &[u8]) -> Option<Pose> {
        if bytes.len() != POSE_LEN {
            return None;
        }
        let mut turns = [Quat::NONE; TURNS];
        for (turn, place) in turns.iter_mut().zip(bytes[10..].chunks_exact(8)) {
            let part = |at: usize| f32::from(i16::from_le_bytes([place[at], place[at + 1]])) / 32767.0;
            *turn = Quat::new(part(0), part(2), part(4), part(6)).unit()?;
        }
        Some(Pose {
            number: bytes[0],
            state: bytes[1],
            battery_mv: u16::from_le_bytes([bytes[2], bytes[3]]),
            at: u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            jolt_mg: u16::from_le_bytes([bytes[8], bytes[9]]),
            turns,
        })
    }

    /// Повороты с их временем, старший первым.
    pub fn timed(&self) -> impl Iterator<Item = (u32, Quat)> + '_ {
        self.turns
            .iter()
            .enumerate()
            .map(|(place, turn)| (self.at.wrapping_sub((TURNS - 1 - place) as u32 * STEP), *turn))
    }
}

/// Отсчёт датчика: гироскоп в рад/с и акселерометр в g.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub gyro: Vec3,
    pub accel: Vec3,
}

impl Sample {
    /// Из того, что отдал датчик: гироскоп `x y z`, акселерометр `x y z`.
    pub fn from_raw(raw: [i16; 6]) -> Sample {
        let [a, b, c, d, e, f] = raw.map(f32::from);
        Sample { gyro: Vec3::new(a, b, c) * radians(GYRO_UNIT), accel: Vec3::new(d, e, f) * ACCEL_UNIT }
    }

    /// Обратно: что отдал бы датчик.
    pub fn to_raw(self) -> [i16; 6] {
        let (gyro, accel) = (self.gyro * (1.0 / radians(GYRO_UNIT)), self.accel * (1.0 / ACCEL_UNIT));
        [gyro.x, gyro.y, gyro.z, accel.x, accel.y, accel.z].map(|value| libm::roundf(value) as i16)
    }
}

/// Начало сырого пакета.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawHead {
    pub number: u8,
    pub state: u8,
    pub count: usize,
    pub rate_hz: u16,
    pub at: u32,
}

/// Разобрать сырой пакет: начало и отсчёты, старший первым.
pub fn read_raw(bytes: &[u8]) -> Option<(RawHead, impl Iterator<Item = Sample> + '_)> {
    let (head, rows) = bytes.split_at_checked(RAW_HEAD)?;
    let count = usize::from(head[2]);
    if head[3] == 0 || rows.len() != count * RAW_ONE {
        return None;
    }
    let head = RawHead {
        number: head[0],
        state: head[1],
        count,
        rate_hz: u16::from(head[3]) * 2,
        at: u32::from_le_bytes([head[4], head[5], head[6], head[7]]),
    };
    let samples = rows
        .chunks_exact(RAW_ONE)
        .map(|row| Sample::from_raw(core::array::from_fn(|at| i16::from_le_bytes([row[at * 2], row[at * 2 + 1]]))));
    Some((head, samples))
}

/// Собрать сырой пакет из отсчётов, какими их отдаёт датчик; сколько байт вышло.
pub fn write_raw(head: RawHead, rows: &[[i16; 6]], out: &mut [u8]) -> Option<usize> {
    let size = RAW_HEAD + rows.len() * RAW_ONE;
    if rows.len() > RAW_MOST || out.len() < size {
        return None;
    }
    out[0] = head.number;
    out[1] = head.state;
    out[2] = rows.len() as u8;
    out[3] = (head.rate_hz / 2) as u8;
    out[4..8].copy_from_slice(&head.at.to_le_bytes());
    for (row, place) in rows.iter().zip(out[RAW_HEAD..].chunks_exact_mut(RAW_ONE)) {
        for (value, two) in row.iter().zip(place.chunks_exact_mut(2)) {
            two.copy_from_slice(&value.to_le_bytes());
        }
    }
    Some(size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::degrees;

    fn pose() -> Pose {
        let turns = core::array::from_fn(|step| Quat::about(Vec3::new(0.6, 0.0, 0.8), step as f32 * 0.4 - 0.5));
        Pose {
            number: 200,
            state: state::LOW | state::CLIPPED,
            battery_mv: 3712,
            at: 4_000_000_000,
            jolt_mg: 16_200,
            turns,
        }
    }

    #[test]
    fn a_pose_survives_the_radio() {
        let sent = pose();
        let got = Pose::read(&sent.write()).unwrap();
        assert_eq!((got.number, got.state, got.battery_mv, got.at, got.jolt_mg), (200, 6, 3712, 4_000_000_000, 16_200));
        for (a, b) in sent.turns.iter().zip(got.turns) {
            let apart = (*a * b.back()).unit().unwrap();
            assert!(degrees(2.0 * libm::asinf(Vec3::new(apart.x, apart.y, apart.z).norm())) < 0.01);
        }
    }

    #[test]
    fn times_go_back_from_the_last_turn() {
        let mut early = pose();
        early.at = 100; // часы только что пошли по второму кругу
        let times: [u32; TURNS] = core::array::from_fn(|place| early.timed().nth(place).unwrap().0);
        assert_eq!(times, [100u32.wrapping_sub(984), 100u32.wrapping_sub(656), 100u32.wrapping_sub(328), 100]);
    }

    #[test]
    fn garbage_is_not_a_pose() {
        assert!(Pose::read(&[0; POSE_LEN]).is_none());
        assert!(Pose::read(&pose().write()[1..]).is_none());
        assert!(read_raw(&[1, 0, 2, 52, 0, 0, 0, 0, 5]).is_none());
        assert!(read_raw(&[]).is_none());
    }

    #[test]
    fn raw_samples_come_back_in_their_units() {
        let head = RawHead { number: 7, state: 0, count: 2, rate_hz: 104, at: 555 };
        let mut out = [0; 244];
        let size = write_raw(head, &[[1000, 0, 0, 0, 0, 2049], [0, -1000, 0, 0, 0, 2049]], &mut out).unwrap();
        let (got, samples) = read_raw(&out[..size]).unwrap();
        assert_eq!(got, head);
        let rows: [Sample; 2] = {
            let mut samples = samples;
            [samples.next().unwrap(), samples.next().unwrap()]
        };
        assert!((degrees(rows[0].gyro.x) - 70.0).abs() < 0.01 && (degrees(rows[1].gyro.y) + 70.0).abs() < 0.01);
        assert!((rows[0].accel.z - 1.0).abs() < 0.001);
        assert!(write_raw(head, &[[0; 6]; RAW_MOST + 1], &mut out).is_none());
    }
}
