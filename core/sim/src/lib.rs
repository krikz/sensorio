//! Человек с датчиками, которых ещё нет.
//!
//! Движение задано углами: голени, бёдра, таз, грудь, руки. Отсюда — где датчик и как повёрнут, отсюда — что показали бы его
//! гироскоп и акселерометр: с ошибками по паспорту LSM6DS3, тряской от снега, ремешком, сидящим вкривь, и мышцей, которая
//! его шевелит. Дальше всё настоящее: ядро датчика считает ориентацию, пакет едет по радио с потерями, ядро телефона его
//! разбирает. Углы на выходе сравниваются с теми, что были на входе.

mod body;
mod radio;
pub mod session;
pub mod slalom;

pub use body::{Angles, Flaws, Ride, FINE_HZ};
pub use radio::Air;

use sensorio_device::Device;
use sensorio_motion::fusion::Fusion;
use sensorio_motion::math::Vec3;
use sensorio_motion::packet::{Sample, POSE_LEN, TICKS};

/// Простой датчик случайностей: одни и те же при каждом прогоне.
#[derive(Clone, Debug)]
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Self {
        Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// Равномерно от 0 до 1.
    pub fn even(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// От `-most` до `most`.
    pub fn upto(&mut self, most: f64) -> f64 {
        (self.even() * 2.0 - 1.0) * most
    }

    /// Нормально, с разбросом 1.
    pub fn bell(&mut self) -> f64 {
        (-2.0 * self.even().max(1e-12).ln()).sqrt() * (std::f64::consts::TAU * self.even()).cos()
    }
}

/// Датчик: то же ядро, что в прошивке, и пакеты, которые оно собирает.
pub struct Sensor {
    device: Device,
    rate_hz: f64,
    began: u32,
}

impl Sensor {
    pub fn new(rate_hz: f64, trust_s: Option<f64>, dice: &mut Dice) -> Self {
        let rate = rate_hz as f32;
        let fusion = trust_s.map_or(Fusion::new(rate), |trust_s| Fusion::trusting(rate, trust_s as f32));
        Sensor { device: Device::with(fusion, rate), rate_hz, began: (dice.even() * 4e9) as u32 }
    }

    /// Показания за всю поездку — в пакеты: когда готов и что в нём.
    pub fn packets(&mut self, samples: &[Sample]) -> Vec<(f64, [u8; POSE_LEN])> {
        let mut out = Vec::new();
        for (number, sample) in samples.iter().enumerate() {
            let second = (number + 1) as f64 / self.rate_hz; // отсчёт — среднее за промежуток, а готов в его конце
            self.device.feed(sample.to_raw(), self.began.wrapping_add((second * f64::from(TICKS)) as u32));
            if let Some(packet) = self.device.pose(0, 3900) {
                out.push((second, packet));
            }
        }
        out
    }
}

/// Три числа в вектор ядра.
pub(crate) fn vec3(v: [f64; 3]) -> Vec3 {
    Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32)
}
