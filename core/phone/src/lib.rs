//! Половина ядра для телефона.
//!
//! Внутрь — пакеты датчиков по BLE и отсчёты собственного датчика телефона: в кармане он видит повороты и без остальных.
//! Наружу — события строками JSON и поза для рисунка. Для Андроида — [`android`].

pub mod check;
pub mod told;

#[cfg(target_os = "android")]
mod android;

use sensorio_motion::body::{Mount, Place, Side, PLACES};
use sensorio_motion::coach::Sport;
use sensorio_motion::fusion::Fusion;
use sensorio_motion::math::{Quat, Vec3};
use sensorio_motion::packet::{self, Sample};
use sensorio_motion::snow::Slides;
use sensorio_motion::trainer::{Event, Trainer};

/// Ускорение свободного падения: Андроид отдаёт м/с², ядро считает в g.
const G: f32 = 9.80665;
/// За столько секунд телефон верит акселерометру: быстрее, чем датчики на ногах. Ему нужен не кант до градуса, а отвес,
/// который не теряется; на записях настоящих спусков с 8 с он терялся, и треть поворотов вместе с ним.
const TRUST_S: f32 = 3.0;
/// По стольким микросекундам отсчётов меряем, как часто телефон их на самом деле отдаёт.
const MEASURE_US: i64 = 1_000_000;
/// Молчал дольше — ориентация потеряна, начинаем заново.
const SILENT_US: i64 = 300_000;

/// Собственный датчик телефона: частоту система обещает одну, а отдаёт другую.
#[derive(Default)]
struct Own {
    fusion: Option<Fusion>,
    /// Какой частота оказалась.
    rate: Option<f32>,
    waiting: Vec<(i64, Sample)>,
    last_us: i64,
}

impl Own {
    /// Отсчёт — и повороты, которые стали известны: сразу после замера частоты — вся первая секунда разом.
    fn next(&mut self, at_us: i64, sample: Sample) -> Vec<(i64, Quat)> {
        if at_us <= self.last_us {
            return Vec::new();
        }
        if at_us - self.last_us > SILENT_US {
            (self.fusion, self.waiting) = (self.rate.map(Self::fusion), Vec::new());
        }
        self.last_us = at_us;
        if let Some(fusion) = &mut self.fusion {
            return vec![(at_us, fusion.next(sample))];
        }
        self.waiting.push((at_us, sample));
        let span = at_us - self.waiting[0].0;
        if span < MEASURE_US {
            return Vec::new();
        }
        let rate = (self.waiting.len() - 1) as f32 * 1e6 / span as f32;
        let mut fusion = Self::fusion(rate);
        let known = self.waiting.drain(..).map(|(time, sample)| (time, fusion.next(sample))).collect();
        (self.fusion, self.rate) = (Some(fusion), Some(rate));
        known
    }

    fn fusion(rate: f32) -> Fusion {
        let mut fusion = Fusion::trusting(rate, TRUST_S);
        fusion.set_zero(Vec3::default()); // ноль гироскопа Андроид вычитает сам
        fusion
    }
}

pub struct Phone {
    trainer: Trainer,
    sport: Sport,
    front: Side,
    own: [Own; PLACES],
}

impl Phone {
    pub fn new(sport: Sport, front: Side) -> Self {
        Phone { trainer: Trainer::new(sport, front), sport, front, own: Default::default() }
    }

    /// Примерить датчики, которые человек надел: они — битами по порядку мест.
    pub fn fit(&mut self, worn: u32) {
        self.trainer.fit(&places(worn));
    }

    /// Поехали с этими датчиками; ноль — с одним телефоном.
    pub fn go(&mut self, worn: u32) {
        self.trainer.go(&places(worn));
    }

    /// Пакет датчика; в нём ещё заряд и состояние.
    pub fn packet(&mut self, place: Place, bytes: &[u8], arrived_us: i64) -> Option<packet::Pose> {
        self.trainer.heard(place, bytes, arrived_us)
    }

    /// Отсчёт телефона: гироскоп, рад/с, и акселерометр, м/с².
    pub fn moved(&mut self, place: Place, at_us: i64, gyro: [f32; 3], accel: [f32; 3]) {
        let vec = |v: [f32; 3]| Vec3::new(v[0], v[1], v[2]);
        let sample = Sample { gyro: vec(gyro), accel: vec(accel) * (1.0 / G) };
        self.trainer.shook(at_us, sample.accel.norm());
        for (time, turn) in self.own[place as usize].next(at_us, sample) {
            self.trainer.moved(place, time, turn);
        }
    }

    /// Давление воздуха по барометру телефона, гПа.
    pub fn pressed(&mut self, at_us: i64, hpa: f32) {
        self.trainer.rose(at_us, 44_330.0 * (1.0 - (hpa / 1013.25).powf(0.1903)));
    }

    /// Дойти до нынешнего времени: события, по строке JSON на каждое.
    pub fn run(&mut self, now_us: i64) -> Vec<String> {
        let (sport, front) = (self.sport, self.front);
        let mut lines = Vec::new();
        self.trainer.run(now_us, &mut |event: Event| lines.push(told::json(&event, sport, front)));
        lines
    }

    /// Едет ли человек сейчас.
    pub fn rides(&self, now_us: i64) -> Slides {
        self.trainer.rides(now_us)
    }

    /// Итог спуска, который ещё не кончился: нажали «стоп».
    pub fn sum_up(&self) -> Option<String> {
        let run = self.trainer.summary();
        (run.turns() + run.reps > 0).then(|| told::json(&Event::Run(run), self.sport, self.front))
    }

    /// Поза для рисунка, °: голень, бедро — левые и правые, таз, грудь, поворот тела в секунду; не видно — NaN.
    pub fn drawn(&self) -> [f32; 7] {
        let pose = self.trainer.pose();
        let lean = |place| pose.lean(place).map_or(f32::NAN, |lean| lean.forward);
        [
            lean(Place::LeftShank),
            lean(Place::RightShank),
            lean(Place::LeftThigh),
            lean(Place::RightThigh),
            lean(Place::Pelvis),
            lean(Place::Chest),
            pose.yaw.unwrap_or(f32::NAN),
        ]
    }

    /// Как сидят датчики: по девять чисел на место, не примерен — NaN. Сохранить — и завтра не примерять заново.
    pub fn mounts(&self) -> Vec<f32> {
        self.trainer.mounts().iter().flat_map(|mount| mount.map_or([f32::NAN; 9], Mount::to_array)).collect()
    }

    pub fn wear(&mut self, saved: &[f32]) {
        for (place, row) in Place::ALL.into_iter().zip(saved.chunks_exact(9)) {
            if let Some(mount) = row.try_into().ok().and_then(Mount::from_array) {
                self.trainer.wear(place, mount);
            }
        }
    }
}

fn places(bits: u32) -> Vec<Place> {
    Place::ALL.into_iter().filter(|&place| bits >> place as u32 & 1 == 1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Сколько тянет телефон на ходу, м/с²: снег трясёт его на 0,15 g.
    fn rough(step: i32) -> f32 {
        let mixed = (step as u32 + 1).wrapping_mul(2_654_435_761);
        let hiss = ((mixed ^ mixed >> 15).wrapping_mul(2_246_822_519) >> 16) as f32 / 65_535.0 * 0.52 - 0.26;
        G * (1.0 + hiss)
    }

    /// Гироскоп телефона в нагрудном кармане, верх — его ось y: дуги по две секунды, тело поворачивает до `yaw` °/с и заваливается на 15°.
    fn swerve(second: f32, yaw: f32) -> [f32; 3] {
        let (sin, cos) = (second * std::f32::consts::FRAC_PI_2).sin_cos();
        [15.0 * std::f32::consts::FRAC_PI_2 * cos, yaw * sin, 0.0].map(f32::to_radians)
    }

    /// Телефон в нагрудном кармане: человек поехал, с шестой секунды крутит связанные повороты, 2 с влево и 2 с вправо, и стоит.
    #[test]
    fn a_phone_in_the_pocket_counts_turns() {
        let mut phone = Phone::new(Sport::Board, Side::Left);
        phone.go(0);
        let (mut turns, mut runs) = (Vec::new(), Vec::new());
        for step in 0..119 * 46 {
            // телефон обещал 100 отсчётов в секунду, а отдаёт 119
            let second = step as f32 / 119.0;
            let gyro = if (6.0..30.0).contains(&second) { swerve(second - 6.0, 50.0) } else { [0.0; 3] };
            let at_us = 7_000_000 + (f64::from(step) * 1e6 / 119.0) as i64;
            let pull = if second < 30.0 { rough(step) } else { G };
            phone.moved(Place::Chest, at_us, gyro, [0.0, pull, 0.0]);
            if step % 12 == 0 {
                for line in phone.run(at_us) {
                    let event: serde_json::Value = serde_json::from_str(&line).unwrap();
                    match event["is"].as_str().unwrap() {
                        "turn" => turns.push(event["side"].as_str().unwrap().to_owned()),
                        "run" => runs.push(event),
                        _ => {}
                    }
                }
            }
        }
        assert_eq!(turns.len(), 12, "{turns:?}");
        assert!(turns.chunks(2).all(|pair| pair == ["пятки", "носки"]), "{turns:?}");
        assert_eq!(runs.len(), 1);
        let said = runs[0]["say"].as_str().unwrap();
        println!("{said}");
        assert!(said.starts_with("Двенадцать поворотов."), "{said}");
    }

    /// На пятках ложится на тридцать градусов, на носках — на восемь: об этом и надо сказать.
    #[test]
    fn a_side_that_hardly_leans_is_told_about() {
        let mut phone = Phone::new(Sport::Board, Side::Left);
        phone.go(0);
        let (mut said, mut before) = (Vec::new(), 0.0);
        for step in 0..100 * 90 {
            let phase = (step as f32 / 100.0 * std::f32::consts::PI / 1.5).sin(); // дуги по полторы секунды
            let lean = phase * if phase > 0.0 { 30.0 } else { 8.0 };
            let gyro = [(lean - before) * 100.0, 40.0 * phase, 0.0].map(f32::to_radians);
            before = lean;
            let at_us = 5_000_000 + i64::from(step) * 10_000;
            phone.moved(Place::Chest, at_us, gyro, [0.0, rough(step), 0.0]);
            if step % 10 == 0 {
                let told =
                    phone.run(at_us).into_iter().map(|line| serde_json::from_str::<serde_json::Value>(&line).unwrap());
                said.extend(told.filter(|event| event["is"] == "say"));
            }
        }
        assert!(!said.is_empty() && said.iter().all(|event| event["say"] == "На носках ложись смелее."), "{said:?}");
        let total = phone.sum_up().unwrap();
        println!("{total}");
        assert!(total.contains("Над чем работать: завал на носках"), "{total}");
    }

    /// Телефон в нагрудном кармане: сперва человека тянет в гору бугель, и он виляет по той же лыжне, потом едет вниз.
    #[test]
    fn swerving_behind_a_drag_lift_is_not_a_run() {
        let mut phone = Phone::new(Sport::Board, Side::Left);
        phone.go(0);
        let mut told = Vec::new();
        for step in 0..100 * 100 {
            let second = step as f32 / 100.0;
            let at_us = 5_000_000 + i64::from(step) * 10_000;
            // повороты по 2 с: с пятой по сороковую секунду — за бугелем, с пятидесятой по восьмидесятую — на склоне
            let turns = (5.0..41.0).contains(&second) || (50.0..82.0).contains(&second);
            let gyro = if turns { swerve(second, 60.0) } else { [0.0; 3] };
            phone.moved(Place::Chest, at_us, gyro, [0.0, rough(step), 0.0]);
            if step % 20 == 0 {
                let climbed = 1.5 * second.min(44.0);
                let metres = 1900.0 + climbed - 1.5 * (second - 48.0).clamp(0.0, 36.0) + 0.2 * (second * 1.7).sin();
                phone.pressed(at_us, 1013.25 * (1.0 - metres / 44_330.0).powf(1.0 / 0.1903));
                told.extend(phone.run(at_us).into_iter().map(|line| (second, line)));
            }
        }
        assert!(told.iter().all(|(second, _)| *second > 50.0), "{told:?}");
        let last: serde_json::Value = serde_json::from_str(&told.last().unwrap().1).unwrap();
        let said = last["say"].as_str().unwrap();
        println!("{said}");
        assert!(
            said.starts_with("Шестнадцать поворотов, вниз на ") || said.starts_with("Пятнадцать поворотов, вниз на ")
        );
    }

    /// Телефон в кармане штанов: минуту лежал на столе, лёг в карман, человек присел шесть раз — два из них мелко.
    #[test]
    fn a_phone_in_the_trousers_counts_squats() {
        let mut phone = Phone::new(Sport::Squat, Side::Left);
        phone.go(0);
        // угол бедра от стойки в каждую секунду; до двадцатой телефон на столе и в руках
        let thigh = |second: f32| -> f32 {
            if second < 20.0 {
                return -90.0 * ((20.0 - second) / 1.5).clamp(0.0, 1.0); // лежит плашмя, потом его кладут в карман
            }
            let into = second - 26.0;
            if !(0.0..18.0).contains(&into) {
                return 0.0;
            }
            let depth = if (into / 3.0) as u32 % 3 == 2 { 62.0 } else { 95.0 };
            depth * (0.5 - 0.5 * (into / 3.0 * std::f32::consts::TAU).cos())
        };
        let (mut said, mut counts) = (Vec::new(), Vec::new());
        for step in 0..50 * 50 {
            let second = step as f32 / 50.0;
            let at_us = 3_000_000 + i64::from(step) * 20_000;
            // в кармане телефон торчком, верх — его ось y, а бедро качает его вокруг оси x
            let (now, soon) = (thigh(second).to_radians(), thigh(second + 0.02).to_radians());
            let gyro = [(soon - now) / 0.02, 0.0, 0.0];
            let accel = [0.0, G * now.cos(), -G * now.sin()];
            phone.moved(Place::RightThigh, at_us, gyro, accel);
            if step % 5 == 0 {
                for line in phone.run(at_us) {
                    let event: serde_json::Value = serde_json::from_str(&line).unwrap();
                    if event["is"] == "rep" {
                        counts.push(event["count"].as_u64().unwrap());
                    }
                    said.push((second, event["say"].as_str().unwrap_or("").to_owned()));
                }
            }
        }
        println!("{said:?}");
        assert_eq!(counts, [1, 2, 3, 4, 5, 6]);
        assert_eq!(said[0].1, "Можно приседать.");
        assert!((21.0..26.0).contains(&said[0].0), "{said:?}");
        let summary: serde_json::Value = serde_json::from_str(&phone.sum_up().unwrap()).unwrap();
        assert_eq!(summary["say"], "Шесть приседаний. Мельче остальных — 2 из 6.");
    }

    #[test]
    fn saved_mounts_come_back() {
        let mut phone = Phone::new(Sport::Ski, Side::Left);
        phone.trainer.wear(Place::LeftShank, Mount::STRAIGHT);
        let saved = phone.mounts();
        assert_eq!(saved.len(), 9 * PLACES);
        let mut other = Phone::new(Sport::Ski, Side::Left);
        other.wear(&saved);
        assert_eq!(other.trainer.mounts(), phone.trainer.mounts());
        other.wear(&[0.5; 9 * PLACES]); // мусор из памяти — не посадка
        assert_eq!(other.trainer.mounts(), phone.trainer.mounts());
    }
}
