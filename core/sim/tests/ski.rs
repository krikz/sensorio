//! Инструкторы на лыжах: восемь видов поворотов австрийской школы, от плуга до резаной дуги. Тренер их не одёргивает, а того,
//! кто ошибся, слышит.
//!
//! Углы измерены на склоне (`data/README.md`); датчики, радио и тряска — в модели.

use sensorio_motion::body::{Place, Side};
use sensorio_motion::coach::{Sport, SKI};
use sensorio_motion::trainer::Event;
use sensorio_sim::session::{Setup, Story, LEGS, START_S};
use sensorio_sim::Angles;

/// Как человек стоит в ботинках на примерке, ° от отвеса: голень и бедро. Вес тогда над серединой стопы.
const STANDS: [f64; 2] = [15.0, -7.0];
/// Поза от самой лыжи, °: голени, бёдра и крен ног (левая, правая), наклон спины и её крен.
type Stance = [f64; 8];

/// Число, которое повторяется каждые два поворота: пять гармоник по двадцати замерам. Нога ходит гладко, без рывков.
struct Wave {
    mean: f64,
    parts: [(f64, f64); 5],
}

impl Wave {
    fn new(samples: [f64; 20]) -> Self {
        let part = |number: usize, of: fn(f64) -> f64| -> f64 {
            let angle = |at: usize| std::f64::consts::PI * (number * at) as f64 / 10.0;
            let rough = samples.iter().enumerate().map(|(at, value)| value * of(angle(at))).sum::<f64>() / 10.0;
            // высокие — слабее: без этого у излома кривая дрожит
            let edge = std::f64::consts::PI * number as f64 / 6.0;
            rough * edge.sin() / edge
        };
        Wave {
            mean: samples.iter().sum::<f64>() / 20.0,
            parts: std::array::from_fn(|at| (part(at + 1, f64::cos), part(at + 1, f64::sin))),
        }
    }

    fn at(&self, turns: f64) -> f64 {
        let part = |(at, (cos, sin)): (usize, &(f64, f64))| {
            let (s, c) = (std::f64::consts::PI * turns * (at + 1) as f64).sin_cos();
            cos * c + sin * s
        };
        self.mean + self.parts.iter().enumerate().map(part).sum::<f64>()
    }
}

struct Lesson {
    kind: String,
    /// Поворот длится столько секунд, скорость, м/с, радиус, м, и уклон, °.
    seconds: f64,
    speed: f64,
    radius: f64,
    slope: f64,
    /// Левая нога: в первом повороте, влево, она внутренняя, во втором — внешняя. Голень и бедро от лыжи, крен вправо.
    leg: [Wave; 3],
    back: Wave,
    /// Где вес на самом деле: вперёд от середины стоп, см, раз в десятую долю поворота.
    weight: Vec<f64>,
}

impl Lesson {
    fn all() -> Vec<Lesson> {
        let lines: Vec<&str> = include_str!("data/ski-instructors.csv").lines().skip(1).collect();
        lines.chunks(12).map(Lesson::read).collect()
    }

    fn read(lines: &[&str]) -> Lesson {
        let head: Vec<&str> = lines[0].trim_start_matches("# ").split(',').collect();
        let [seconds, speed, radius, slope] = [1, 2, 3, 4].map(|at| head[at].parse().unwrap());
        let row = |line: &&str| line.split(',').skip(2).map(|word| word.parse().unwrap()).collect::<Vec<f64>>();
        let rows: Vec<Vec<f64>> = lines[1..].iter().map(row).collect();
        let kind = head[0].to_owned();
        let leg = |of: &dyn Fn(f64, f64, f64) -> f64| {
            Wave::new(std::array::from_fn(|at| {
                let [ankle_in, ankle_out, knee_in, knee_out, _, edge_in, edge_out, _] = rows[at % 10][..] else {
                    panic!("не восемь чисел")
                };
                // в плуге внутренняя лыжа стоит на другом канте; кто из плуга выходит — выходит к середине поворота
                let wedge = kind == "SP" || kind == "SPP" && at < 5;
                match (at < 10, wedge) {
                    (true, true) => of(ankle_in, knee_in, edge_in),
                    (true, false) => of(ankle_in, knee_in, -edge_in),
                    (false, _) => of(ankle_out, knee_out, edge_out),
                }
            }))
        };
        Lesson {
            seconds,
            speed,
            radius,
            slope,
            leg: [
                leg(&|ankle, _, _| 90.0 - ankle - STANDS[0]),
                leg(&|ankle, knee, _| 90.0 - ankle - (180.0 - knee) - STANDS[1]),
                leg(&|_, _, edge| edge),
            ],
            back: Wave::new(std::array::from_fn(|at| 180.0 - rows[at % 10][4])),
            weight: rows.iter().map(|row| row[7]).collect(),
            kind,
        }
    }

    /// Куда смотрят лыжи: от линии склона, влево — плюс, °.
    fn heading(&self, second: f64) -> f64 {
        let most = (1.15 * self.speed / self.radius * self.seconds / std::f64::consts::PI).to_degrees();
        -most * (second / self.seconds * std::f64::consts::PI).cos()
    }

    fn stance(&self, second: f64) -> Stance {
        let turns = second / self.seconds;
        let [shank, thigh, roll] = &self.leg;
        // правая нога делает то же поворотом позже, и крен у неё в другую сторону
        let rolls = [roll.at(turns), -roll.at(turns + 1.0)];
        [
            shank.at(turns),
            shank.at(turns + 1.0),
            thigh.at(turns),
            thigh.at(turns + 1.0),
            rolls[0],
            rolls[1],
            self.back.at(turns),
            0.15 * (rolls[0] + rolls[1]), // плечи ложатся в поворот втрое меньше ног
        ]
    }

    /// Углы от отвеса: поза от лыжи, а лыжа — на склоне. `change` — в чём человек ошибается.
    fn at(&self, second: f64, arm: f64, change: &dyn Fn(f64, &mut Stance)) -> Angles {
        let mut stance = self.stance(second);
        change(second, &mut stance);
        let [left_shank, right_shank, left_thigh, right_thigh, left_roll, right_roll, back, roll] = stance;
        let (sin, cos) = self.slope.to_radians().sin_cos();
        let (aside, ahead) = self.heading(second).to_radians().sin_cos();
        // насколько кость с таким креном от лыжи наклонена от отвеса: вправо и вперёд
        let tilt = |roll: f64| {
            let (s, c) = roll.to_radians().sin_cos();
            let right = (sin * aside * c + cos * s).asin().to_degrees();
            (right, (sin * ahead).atan2(cos * c - sin * aside * s).to_degrees())
        };
        let course = |second: f64| {
            let (aside, ahead) = self.heading(second).to_radians().sin_cos();
            aside.atan2(cos * ahead).to_degrees()
        };
        let (left, right, trunk) = (tilt(left_roll), tilt(right_roll), tilt(roll));
        Angles {
            shank: [left_shank + left.1, right_shank + right.1],
            thigh: [left_thigh + left.1, right_thigh + right.1],
            pelvis: back - 6.0 + trunk.1, // спина согнута и сама: таз наклонён меньше плеч
            chest: back + trunk.1,
            arm: [arm; 2],
            right: trunk.0,
            legs: [left.0 - trunk.0, right.0 - trunk.0],
            yaw: (course(second + 0.001) - course(second - 0.001)) / 0.002,
            speed: [self.speed, 0.0],
            shake: 0.5,
            ..Angles::default()
        }
    }

    fn ride(&self, seed: u64, change: &dyn Fn(f64, &mut Stance)) -> Story {
        Setup { sport: Sport::Ski, seed, ..Setup::default() }.ride(60.0, |second| self.at(second, 85.0, change))
    }
}

fn sides(story: &Story) -> Vec<Side> {
    let turn = |event: &Event| if let Event::Turn(turn, _) = event { Some(turn.side) } else { None };
    story.events.iter().filter_map(|(_, event)| turn(event)).collect()
}

/// Вес, ноги, колени — и руки, если их датчик надет: столько раз из скольких вышло.
fn kept(story: &Story) -> Vec<(&'static str, u16, u16)> {
    SKI.iter().zip(story.trainer.summary().kept).map(|(rule, (seen, good))| (rule.name, good, seen)).collect()
}

fn asked(story: &Story) -> Vec<&'static str> {
    story.said().iter().map(|(_, words)| *words).filter(|words| SKI.iter().any(|rule| rule.ask == *words)).collect()
}

#[test]
fn an_instructor_is_counted_and_not_corrected() {
    for lesson in Lesson::all() {
        let turns = (60.0 / lesson.seconds) as usize;
        for seed in 1..=4 {
            let story = lesson.ride(seed, &|_, _| ());
            let (sides, asked) = (sides(&story), asked(&story));
            println!("{:4} {seed}: поворотов {} из {turns}; {:?}; {asked:?}", lesson.kind, sides.len(), kept(&story));
            assert!(
                (turns - 2..=turns + 1).contains(&sides.len()),
                "{} {seed}: {} из {turns}",
                lesson.kind,
                sides.len()
            );
            assert!(sides.windows(2).all(|pair| pair[0] != pair[1]), "{} {seed}: {sides:?}", lesson.kind);
            assert!(asked.is_empty(), "{} {seed}: {asked:?}", lesson.kind);
        }
    }
}

/// Вес по углам — против того, что на том же склоне измерили камерами: обычно расходятся на 4 см, хуже всего на 9. Гнётся
/// голеностоп, а датчик его не видит, — отсюда и запас у порога.
#[test]
fn the_weight_agrees_with_the_cameras() {
    let mut off: Vec<f64> = Vec::new();
    for lesson in Lesson::all() {
        let story = Setup { sport: Sport::Ski, seed: 3, ..Setup::default() }
            .ride(60.0, |second| lesson.at(second, 85.0, &|_, _| ()));
        let (mut told, mut real, mut count) = (0.0, 0.0, 0.0);
        for (pose, _) in &story.poses {
            let turns = (pose.at_us as f64 / 1e6 - START_S) / lesson.seconds;
            let place = turns.fract() * 10.0;
            let (before, after) = (lesson.weight[place as usize], lesson.weight[place as usize + 1]);
            real += before + (after - before) * place.fract();
            told += f64::from(pose.weight().expect("все датчики видны"));
            count += 1.0;
        }
        println!("{:4}: по датчикам {:.1} см, камеры {:.1} см", lesson.kind, told / count, real / count);
        off.push((told - real) / count);
    }
    let usual = (off.iter().map(|off| off * off).sum::<f64>() / off.len() as f64).sqrt();
    assert!(usual < 5.0 && off.iter().all(|off| off.abs() < 10.0), "{off:.1?}");
}

/// Ошибка, просьба о ней — и похвала, когда человек исправился на тридцатой секунде.
fn corrected(name: &str, wrong: &dyn Fn(&mut Stance)) {
    let rule = SKI.iter().find(|rule| rule.name == name).unwrap();
    for lesson in Lesson::all().iter().filter(|lesson| lesson.kind != "SP" && lesson.kind != "SPP") {
        for seed in 1..=2 {
            let story = lesson.ride(seed, &|second, stance| {
                if second < 30.0 {
                    wrong(stance);
                }
            });
            let said = story.said();
            println!("{:4} {seed}: {said:?}", lesson.kind);
            assert!(said[0].1 == rule.ask && said[0].0 < 15.0, "{} {seed}: {said:?}", lesson.kind);
            let praise = said.iter().find(|(_, words)| *words == rule.praise);
            assert!(
                praise.is_some_and(|(second, _)| (30.0..50.0).contains(second)),
                "{} {seed}: {said:?}",
                lesson.kind
            );
        }
    }
}

#[test]
fn who_sits_back_is_told_so() {
    // колени согнуты на 80°, спина прямая: сел, как на стул
    corrected("вес впереди", &|stance| {
        let [left, right, left_thigh, right_thigh, _, _, back, _] = stance;
        (*left, *right, *back) = (0.0, 0.0, 8.0);
        (*left_thigh, *right_thigh) = (-58.0, -58.0);
    });
}

#[test]
fn stiff_legs_are_asked_to_work() {
    corrected("колени", &|stance| {
        let [left, right, left_thigh, right_thigh, _, _, back, _] = stance;
        (*left_thigh, *right_thigh, *back) = (*left + 4.0, *right + 4.0, 6.0);
    });
}

#[test]
fn a_hand_that_hangs_is_asked_forward() {
    let places = [&LEGS[..], &[Place::LeftArm, Place::RightArm]].concat();
    for lesson in Lesson::all().iter().filter(|lesson| ["BPL", "BPS", "APL"].contains(&lesson.kind.as_str())) {
        let hang = |second: f64| {
            let now = lesson.at(second, 85.0, &|_, _| ());
            // одна впереди, другая висит вдоль тела, а тело лежит в повороте
            let right = if second < 30.0 { (now.right + now.legs[0]).abs().max(15.0) } else { 85.0 };
            Angles { arm: [85.0, right], ..now }
        };
        let story = Setup { sport: Sport::Ski, places: &places, seed: 2, ..Setup::default() }.ride(60.0, hang);
        println!("{:4}: {:?} {:?}", lesson.kind, kept(&story), story.said());
        let rule = SKI.iter().find(|rule| rule.name == "руки").unwrap();
        assert!(story.said().iter().any(|(second, words)| *words == rule.ask && *second < 20.0), "{}", lesson.kind);
        assert!(story.said().iter().any(|(second, words)| *words == rule.praise && *second > 30.0), "{}", lesson.kind);
    }
}
