//! Каким вышел поворот — на двух настоящих спусках, где углы тела измерены (`sim/tests/data`): телефон лежит в кармане на переднем бедре, что
//! он чувствует — в модели, скорость — со спутников.

use sensorio::Phone;
use sensorio_motion::body::{Place, Side};
use sensorio_motion::coach::Sport;
use sensorio_sim::slalom::Slalom;
use sensorio_sim::{Dice, Flaws, Ride};

/// До спуска стоит столько секунд; телефон меряет столько раз в секунду.
const CALM_S: f64 = 12.0;
const RATE_HZ: f64 = 104.0;
const G: f32 = 9.80665;

/// Что вышло по дуге: когда началась, на сколько повернулись тело и путь, колено на смене канта по телефону и на самом деле, °.
struct Arc {
    body: f64,
    path: Option<f64>,
    bend: Option<(f64, f64)>,
}

fn rode(slalom: &Slalom, seed: u64) -> Vec<Arc> {
    let ride = Ride::new(CALM_S + slalom.seconds(), |second| {
        // с места — плавно
        let share = ((second - CALM_S + 2.0) / 2.0).clamp(0.0, 1.0);
        let mut still = slalom.at(0.0);
        (still.yaw, still.speed, still.shake) = (0.0, [0.0; 2], 0.0);
        still.towards(slalom.at(second - CALM_S), share)
    });
    // ноль гироскопа вычитает система, а чехла с ремешком нет
    let flaws = Flaws { zero: 0.2, creep: 0.0, ..Flaws::default() };
    let samples = ride.felt(Place::LeftThigh, 0.0, RATE_HZ, flaws, &mut Dice::new(seed));
    let mut phone = Phone::new(Sport::Board, slalom.front);
    phone.go(0);
    let mut told: Vec<serde_json::Value> = Vec::new();
    for (number, sample) in samples.iter().enumerate() {
        let second = number as f64 / RATE_HZ;
        let at_us = 1_000_000 + (second * 1e6) as i64;
        let (gyro, pull) = (sample.gyro, sample.accel * G);
        if number % RATE_HZ as usize == 0 {
            let speed = ride.at(second).speed[1].abs() as f32;
            phone.placed(at_us, 2000.0 - 2.0 * second as f32, 3.0, speed);
        }
        phone.moved(Place::Pelvis, at_us, [gyro.x, gyro.y, gyro.z], [pull.x, pull.y, pull.z]);
        if number % 10 == 0 {
            told.extend(phone.run(at_us).iter().map(|line| serde_json::from_str(line).unwrap()));
        }
    }
    let knee = |second: f64| slalom.at(second).knee(0);
    let arcs = told.iter().filter(|event| event["is"] == "turn").map(|event| {
        let (kind, left) = (&event["kind"], event["left"].as_bool().unwrap());
        let since = event["to_us"].as_i64().unwrap() as f64 / 1e6 - 1.0 - CALM_S - event["seconds"].as_f64().unwrap();
        let near = |(side, from, _): &(Side, f64, f64)| (*side == Side::Left) == left && (from - since).abs() < 1.0;
        let number = slalom.turns.iter().position(near).filter(|number| *number > 0);
        let real = number.zip(kind["late"].as_f64()).map(|(number, late)| {
            let (one, other) = (slalom.turns[number - 1].1, slalom.turns[number].1);
            let half = ((other - one) / 2.0).clamp(0.5, 1.3);
            let bent = |flat: f64| knee(flat) - (knee(flat - half) + knee(flat + half)) / 2.0;
            (bent(one + late) + bent(other + late)) / 2.0
        });
        Arc {
            body: kind["body"].as_f64().unwrap_or(f64::NAN),
            path: kind["path"].as_f64(),
            bend: kind["bend"].as_f64().zip(real),
        }
    });
    arcs.collect()
}

#[test]
fn a_phone_on_the_thigh_sees_the_knee_and_the_path() {
    let (mut bends, mut paths) = (Vec::new(), Vec::new());
    for slalom in [Slalom::pro(), Slalom::amateur()] {
        for seed in 1..=3 {
            for arc in rode(&slalom, seed) {
                bends.extend(arc.bend.map(|(seen, real)| seen - real));
                paths.extend(arc.path.map(|path| path - arc.body)); // доска в модели идёт, куда смотрит
            }
        }
    }
    let mean = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
    let wide = |values: &[f64]| (values.iter().map(|value| value * value).sum::<f64>() / values.len() as f64).sqrt();
    println!("колено: {} дуг, ошибка {:.1}°, в среднем {:+.1}°", bends.len(), wide(&bends), mean(&bends));
    // дуги у гонщиков — по 80–130°, и путь такой длинной дуги по одному толчку завышен; скользящей не выходит ни одна
    println!("путь против тела: {} дуг, в среднем {:+.1}°", paths.len(), mean(&paths));
    assert!(bends.len() >= 40 && wide(&bends) < 9.0 && mean(&bends).abs() < 5.0, "{bends:?}");
    assert!(paths.len() >= 40 && paths.iter().all(|more| *more > -15.0), "{paths:?}");
}
