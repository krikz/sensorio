//! Первая живая запись со склона: человек с доской и телефоном в кармане штанов идёт в горку, стоит в очереди, едет на подъёмнике — и
//! спускается. Поворачивается он везде, а считать надо только спуск.
//!
//! `data/slope.csv` — куски этой записи, пятьдесят строк в секунду: гироскоп, 1/50 рад/с, и акселерометр, 1/10 м/с². «В ботинках по льду» —
//! из другой, того же дня: здесь тренер сказал пешеходу «На пятках трясёт».

use sensorio::Phone;
use sensorio_motion::body::{Place, Side};
use sensorio_motion::coach::Sport;

/// Что сказало ядро на этот кусок записи: секунда от его начала и событие. `calmer` — во столько раз слабее тряска: телефон в
/// другом кармане. `hole` — на столько секунд на двадцатой секунде телефон заглушил датчики.
fn told(piece: &str, calmer: f32, hole: i64) -> Vec<(f32, serde_json::Value)> {
    let rows = include_str!("data/slope.csv").split("# ").find(|part| part.starts_with(piece)).unwrap().lines().skip(1);
    let rows = rows.map(|row| row.split(',').map(|value| value.parse().unwrap()).collect::<Vec<f32>>());
    let (mut phone, mut told, mut calm) = (Phone::new(Sport::Board, Side::Left), Vec::new(), None);
    phone.go(0);
    for (step, row) in rows.enumerate() {
        let (gyro, pull) = ([0, 1, 2].map(|at| row[at] / 50.0), [3, 4, 5].map(|at| row[at] / 10.0));
        let was = calm.unwrap_or(pull);
        let now: [f32; 3] = std::array::from_fn(|at| was[at] + (pull[at] - was[at]) * 0.3);
        calm = Some(now);
        let past = if step < 1000 { 0 } else { hole };
        let at_us = 1_000_000 + step as i64 * 20_000 + past * 1_000_000;
        if step == 1000 {
            let silence = (0..hole * 10).rev().flat_map(|tick| phone.run(at_us - tick * 100_000)).collect::<Vec<_>>();
            told.extend(silence.iter().map(|line| (20.0, serde_json::from_str(line).unwrap())));
        }
        phone.moved(Place::Pelvis, at_us, gyro, std::array::from_fn(|at| now[at] + (pull[at] - now[at]) / calmer));
        if step % 5 == 0 {
            let second = step as f32 / 50.0;
            told.extend(phone.run(at_us).iter().map(|line| (second, serde_json::from_str(line).unwrap())));
        }
    }
    told
}

fn turns(told: &[(f32, serde_json::Value)]) -> Vec<(f32, bool)> {
    let turns = told.iter().filter(|(_, event)| event["is"] == "turn");
    turns.map(|(second, event)| (*second, event["left"].as_bool().unwrap())).collect()
}

#[test]
fn walking_waiting_and_the_chairlift_are_not_a_run() {
    for piece in ["пешком", "очередь", "подъёмник", "в ботинках"] {
        let told = told(piece, 1.0, 0);
        assert!(told.is_empty(), "{piece}: {told:?}");
    }
}

#[test]
fn a_phone_that_mutes_its_sensors_tells_nothing_about_it() {
    for piece in ["пешком", "в ботинках"] {
        let told = told(piece, 1.0, 27);
        assert!(told.is_empty(), "{piece}: {told:?}");
    }
}

#[test]
fn every_little_turn_of_the_run_is_counted() {
    let told = told("спуск", 1.0, 0);
    // курс ходит туда-сюда сорок раз; остановка — на 63-й секунде куска
    let found = turns(&told);
    assert!((38..=46).contains(&found.len()), "{found:?}");
    let both_ways = found.windows(2).filter(|pair| pair[0].1 != pair[1].1).count();
    assert!(both_ways >= found.len() - 4, "{found:?}");
    let (said_at, run) = told.iter().find(|(_, event)| event["is"] == "run").unwrap();
    println!("{said_at} с: {}", run["say"]);
    assert!((66.0..78.0).contains(said_at), "{said_at}");
    assert_eq!(told.iter().filter(|(_, event)| event["is"] == "run").count(), 1);
}

#[test]
fn the_body_leans_into_every_turn() {
    // размечено по самому наклону, без ядра: на пятках 25°, на носках 27°
    let told = told("спуск", 1.0, 0);
    let leans = |left: bool| {
        let turns = told.iter().filter(|(_, event)| event["is"] == "turn" && event["left"] == left);
        turns.filter_map(|(_, event)| event["marks"]["lean"].as_f64()).collect::<Vec<_>>()
    };
    for side in [leans(true), leans(false)] {
        let mean = side.iter().sum::<f64>() / side.len() as f64;
        assert!(side.len() >= 16 && (22.0..32.0).contains(&mean), "{mean}: {side:?}");
    }
}

#[test]
fn a_phone_on_the_chest_feels_less_and_still_sees_the_run() {
    let found = turns(&told("спуск", 2.0, 0)).len();
    assert!((36..=46).contains(&found), "{found}");
}
