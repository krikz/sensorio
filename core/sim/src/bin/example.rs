//! Пример для приложения: человек с шестью датчиками примеряет их и едет. Печатает запись в том виде, в каком её пишет сам
//! телефон (`app`, `Recorder.kt`); первая строка — о чём она.
//!
//! `cargo run --release -p sensorio-sim --bin example | gzip -9n > ../app/src/main/assets/example.rec`
//!
//! Сначала ноги на пятках прямые — тренер просит сесть; сел — хвалит; потом взлетает задняя рука.

use std::fmt::Write;

use sensorio_motion::body::Place;
use sensorio_sim::session::{Setup, FIT_S, GO_S, LEGS, START_S};
use sensorio_sim::Angles;

const RIDE_S: f64 = 46.0;

/// Плавно от 0 до 1 между двумя секундами.
fn rise(second: f64, from: f64, to: f64) -> f64 {
    let share = ((second - from) / (to - from)).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

fn ride(second: f64) -> Angles {
    let going = 1.0 - rise(second, RIDE_S - 4.0, RIDE_S - 2.0);
    let way = (second * std::f64::consts::PI / 2.0).sin() * going; // 2 с на пятках, 2 с на носках
    let lean = -42.0 * way;
    let chair = 24.0 + 34.0 * rise(second, 9.0, 13.0); // научился садиться
    let hand = 25.0 + 60.0 * (rise(second, 15.0, 18.0) - rise(second, 27.0, 30.0)); // забыл про руку и вспомнил
    let knee = 24.0 + way.max(0.0) * (chair - 24.0) + (-way).max(0.0) * 24.0;
    Angles {
        shank: [lean + 6.0, lean + 5.0],
        thigh: [lean + 6.0 - knee, lean + 2.0 - knee],
        pelvis: 12.0 + 0.4 * lean,
        chest: 16.0 + 0.4 * lean,
        arm: [25.0, 20.0 + (hand - 20.0) * way.abs()],
        right: 4.0 * (second * 1.1).sin() * going,
        yaw: -(9.81 * (0.8 * lean).to_radians().tan() / 9.0).to_degrees(),
        speed: [0.0, 9.0 * going],
        shake: 0.6 * going,
        ..Angles::default()
    }
}

/// Путь со спутников, раз в секунду: едет боком, куда смотрит левое плечо, под гору в двенадцать градусов, то быстрее, то тише. Место —
/// посреди океана, где сходятся нулевые меридиан и экватор: ничьё.
fn way() -> Vec<(i64, String)> {
    const STEPS: usize = 100;
    let (mut course, mut way, mut east, mut north, mut rows) = (0.0_f64, 0.0_f64, 0.0, 0.0, Vec::new());
    for step in 0..(START_S + RIDE_S) as usize * STEPS {
        let (second, dt) = (step as f64 / STEPS as f64, 1.0 / STEPS as f64);
        let rides = second > START_S;
        let now = ride((second - START_S).max(0.0));
        let speed = if rides { now.speed[1] * (1.0 + 0.5 * ((second - START_S) * 0.25).sin()) } else { 0.0 };
        course += if rides { now.yaw * dt } else { 0.0 };
        let (aside, along) = course.to_radians().sin_cos();
        (east, north, way) = (east - aside * speed * dt, north + along * speed * dt, way + along * speed * dt);
        if step % STEPS == 0 {
            let (at_us, metre) = ((second * 1e6) as i64, 1.0 / 111_194.9);
            let high = 2000.0 - way * 12.0_f64.to_radians().tan();
            rows.push((
                at_us,
                format!("L,{at_us},{:.7},{:.7},{high:.1},{speed:.1},0.0,3.0,5.0", north * metre, east * metre),
            ));
        }
    }
    rows
}

const PLACES: [Place; 6] = [LEGS[0], LEGS[1], LEGS[2], LEGS[3], LEGS[4], Place::RightArm];

fn main() {
    let (_, air) = Setup { places: &PLACES, seed: 2027, ..Setup::default() }.air(RIDE_S, ride);
    let mut rows: Vec<(i64, String)> = air
        .heard
        .iter()
        .map(|(at_us, place, bytes)| {
            let hex = bytes.iter().fold(String::new(), |mut hex, byte| {
                write!(hex, "{byte:02x}").expect("строка");
                hex
            });
            (*at_us, format!("P,{at_us},{},{hex}", *place as u8))
        })
        .collect();
    let worn = PLACES.iter().fold(0, |bits, &place| bits | 1 << place as u32);
    let pressed =
        [(FIT_S, format!("fit {worn}")), (GO_S, format!("go {worn}")), (START_S + RIDE_S - 0.5, "stop".into())];
    for (second, what) in pressed {
        let at_us = (second * 1e6) as i64;
        rows.push((at_us, format!("C,{at_us},{what}")));
    }
    rows.extend(way());
    rows.sort_by_key(|(at_us, _)| *at_us);
    // запись начинается с примерки: первые секунды датчики просто лежат
    let begin = ((FIT_S - 1.0) * 1e6) as i64;
    println!("# sensorio 1, пример: доска, левая впереди; датчики — в модели, core/sim");
    for (at_us, row) in rows.iter().filter(|(at_us, _)| *at_us >= begin) {
        let (kind, rest) = (&row[..2], row[2..].split_once(',').expect("запятая").1);
        println!("{kind}{},{rest}", at_us - begin);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sensorio_motion::coach::BOARD;

    #[test]
    fn the_example_goes_downhill() {
        let rows = way();
        let high = |row: &(i64, String)| row.1.split(',').nth(4).unwrap().parse::<f64>().unwrap();
        println!("{:?}\n{:?}", rows[20], rows.last());
        assert_eq!(rows.len(), 66);
        assert!(rows.windows(2).all(|pair| high(&pair[1]) <= high(&pair[0])));
        assert!((60.0..100.0).contains(&(2000.0 - high(rows.last().unwrap()))));
    }

    #[test]
    fn the_example_tells_its_story() {
        let story = Setup { places: &PLACES, seed: 2027, ..Setup::default() }.ride(RIDE_S, ride);
        let said: Vec<_> = story.said().into_iter().map(|(_, words)| words).collect();
        println!("{:?}", story.said());
        assert_eq!(said, [BOARD[0].ask, BOARD[0].praise, BOARD[1].ask, BOARD[1].praise]);
    }
}
