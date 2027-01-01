//! Целая проба: датчики полежали, человек постоял, трижды присел — и поехал.

use sensorio_motion::body::{Place, Pose, Side};
use sensorio_motion::coach::Sport;
use sensorio_motion::trainer::{Event, Trainer};

use crate::{Air, Angles, Dice, Flaws, Ride, Sensor};

/// Когда начинается сама езда, с: до неё — примерка.
pub const START_S: f64 = 20.0;
pub const FIT_S: f64 = 3.5;
const SQUATS_S: f64 = 10.5;
const SQUAT_S: f64 = 2.5;
pub const GO_S: f64 = 19.5;
/// Датчик меряет столько раз в секунду.
pub const RATE_HZ: f64 = 104.0;

/// Углы на примерке: лежим, стоим, приседаем.
fn fitting(second: f64) -> Angles {
    let mut now = Angles::default();
    if second > 3.0 {
        now.pelvis = 0.8 * (second * 1.9).sin(); // живой человек качается
        now.right = 0.6 * (second * 1.3).sin();
    }
    let into = second - SQUATS_S;
    if (0.0..3.0 * SQUAT_S).contains(&into) {
        let depth = 0.5 - 0.5 * (into / SQUAT_S * std::f64::consts::TAU).cos();
        now.shank = [24.0 * depth, 25.0 * depth];
        now.thigh = [-60.0 * depth, -58.0 * depth];
        now.pelvis += 28.0 * depth;
        now.chest = 33.0 * depth;
        now.arm = [70.0 * depth; 2];
    }
    now
}

/// Что вышло: события с их временем и позы рядом с тем, как было на самом деле.
pub struct Story {
    pub events: Vec<(f64, Event)>,
    pub poses: Vec<(Pose, Angles)>,
    pub trainer: Trainer,
}

impl Story {
    /// Ошибка числа за время езды: средняя квадратичная, медиана со знаком и та, больше которой только каждая двадцатая, °.
    pub fn error(&self, told: impl Fn(&Pose) -> Option<f32>, real: impl Fn(&Angles) -> f64) -> (f64, f64, f64) {
        let mut off: Vec<f64> =
            self.poses.iter().filter_map(|(pose, angles)| Some(f64::from(told(pose)?) - real(angles))).collect();
        assert!(off.len() * 10 > self.poses.len() * 9, "позы видны только {} раз из {}", off.len(), self.poses.len());
        let square = (off.iter().map(|value| value * value).sum::<f64>() / off.len() as f64).sqrt();
        off.sort_by(f64::total_cmp);
        let middle = off[off.len() / 2];
        off.sort_by(|a, b| a.abs().total_cmp(&b.abs()));
        (square, middle, off[off.len() * 19 / 20].abs())
    }

    pub fn said(&self) -> Vec<(f64, &'static str)> {
        self.events
            .iter()
            .filter(|(second, _)| *second > START_S)
            .filter_map(
                |(second, event)| if let Event::Say(words) = event { Some((*second - START_S, *words)) } else { None },
            )
            .collect()
    }
}

/// Кто едет и с чем.
#[derive(Clone, Copy)]
pub struct Setup<'a> {
    pub sport: Sport,
    /// Какая нога на доске впереди.
    pub front: Side,
    pub places: &'a [Place],
    pub flaws: Flaws,
    /// Доля пакетов, которые не дошли вовсе.
    pub lost: f64,
    /// За сколько секунд датчик верит акселерометру; пусто — как решило ядро.
    pub trust_s: Option<f64>,
    pub seed: u64,
}

/// Таз и обе ноги.
pub const LEGS: [Place; 5] = [Place::Pelvis, Place::LeftThigh, Place::LeftShank, Place::RightThigh, Place::RightShank];

impl Default for Setup<'_> {
    fn default() -> Self {
        Setup {
            sport: Sport::Board,
            front: Side::Left,
            places: &LEGS,
            flaws: Flaws::default(),
            lost: 0.01,
            trust_s: None,
            seed: 1,
        }
    }
}

impl Setup<'_> {
    /// Что услышал бы телефон: примерка и езда, `at` — углы от её начала. И как человек двигался на самом деле.
    pub fn air(&self, seconds: f64, at: impl Fn(f64) -> Angles) -> (Ride, Air) {
        // с места — плавно: рывок из стойки в стойку за один отсчёт упёрся бы в предел гироскопа
        let whole = Ride::new(START_S + seconds, |second| {
            let share = ((second - START_S + 1.5) / 1.5).clamp(0.0, 1.0);
            if share == 0.0 {
                fitting(second)
            } else if share < 1.0 {
                fitting(second).towards(at(0.0), share * share * (3.0 - 2.0 * share))
            } else {
                at(second - START_S)
            }
        });
        let mut dice = Dice::new(self.seed);
        let mut air = Air::default();
        for &place in self.places {
            let nose = if self.front == Side::Left { 90.0 } else { -90.0 };
            let samples = whole.felt(place, nose, RATE_HZ, self.flaws, &mut dice);
            let packets = Sensor::new(RATE_HZ, self.trust_s, &mut dice).packets(&samples);
            let drift = dice.upto(40.0);
            air.carry(place, &packets, drift, self.lost, &mut dice);
        }
        (whole, air)
    }

    /// Проехать с тренером.
    pub fn ride(&self, seconds: f64, at: impl Fn(f64) -> Angles) -> Story {
        let (whole, air) = self.air(seconds, at);
        let mut story = Story { events: Vec::new(), poses: Vec::new(), trainer: Trainer::new(self.sport, self.front) };
        let (mut fit, mut go, mut seen) = (false, false, 0);
        for (now_us, place, bytes) in &air.heard {
            let second = *now_us as f64 / 1e6;
            if !fit && second > FIT_S {
                fit = true;
                story.trainer.fit(self.places);
            }
            if !go && second > GO_S {
                go = true;
                story.trainer.go(self.places);
            }
            story.trainer.heard(*place, bytes, *now_us).expect("пакет цел");
            let events = &mut story.events;
            story.trainer.run(*now_us, &mut |event| events.push((second, event)));
            let pose = *story.trainer.pose();
            let when = pose.at_us as f64 / 1e6 - 0.0045;
            if when > START_S && pose.at_us != seen {
                seen = pose.at_us;
                story.poses.push((pose, *whole.at(when)));
            }
        }
        story
    }
}
