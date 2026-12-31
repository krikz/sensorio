//! Прогнать через датчики и тренера движение, снятое чем угодно, — например, углы с ролика.
//!
//! `replay углы.csv [board|ski|squat] [left|right]` — строки `секунда,голень Л,голень П,бедро Л,бедро П,таз,грудь,рука Л,рука П,
//! крен,поворот,скорость вперёд,скорость влево,тряска` (градусы, °/с, м/с). Печатает, что услышал бы человек и какие были повороты.

use sensorio_motion::body::{Place, Side};
use sensorio_motion::coach::{Mark, Sport};
use sensorio_motion::trainer::Event;
use sensorio_sim::session::{Setup, START_S};
use sensorio_sim::Angles;

fn read(path: &str) -> Vec<(f64, Angles)> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|why| panic!("{path}: {why}"));
    text.lines()
        .filter(|line| line.starts_with(|first: char| first.is_ascii_digit()))
        .map(|line| {
            let row: Vec<f64> = line.split(',').map(|value| value.trim().parse().expect("число")).collect();
            let [second, sl, sr, tl, tr, pelvis, chest, al, ar, right, yaw, ahead, aside, shake] = row[..] else {
                panic!("в строке {} чисел вместо 14", row.len())
            };
            (
                second,
                Angles {
                    shank: [sl, sr],
                    thigh: [tl, tr],
                    pelvis,
                    chest,
                    arm: [al, ar],
                    right,
                    yaw,
                    speed: [ahead, aside],
                    shake,
                    ..Angles::default()
                },
            )
        })
        .collect()
}

fn main() {
    let words: Vec<String> = std::env::args().collect();
    let rows = read(words.get(1).expect("какой файл"));
    let sport = match words.get(2).map(String::as_str) {
        Some("ski") => Sport::Ski,
        Some("squat") => Sport::Squat,
        _ => Sport::Board,
    };
    let front = if words.get(3).map(String::as_str) == Some("right") { Side::Right } else { Side::Left };
    let (first, last) = (rows[0].0, rows[rows.len() - 1].0);
    let at = |second: f64| {
        let after = rows.partition_point(|(time, _)| *time <= second + first).clamp(1, rows.len() - 1);
        let ((before_s, before), (after_s, next)) = (rows[after - 1], rows[after]);
        before.towards(next, ((second + first - before_s) / (after_s - before_s)).clamp(0.0, 1.0))
    };
    let story = Setup { sport, front, places: &Place::ALL, ..Setup::default() }.ride(last - first, at);
    for (second, event) in story.events.iter().filter(|(second, _)| *second > START_S) {
        let second = second - START_S + first;
        match event {
            Event::Say(words) => println!("{second:.2}\tсказал\t{words}"),
            Event::Turn(turn, marks) => {
                let mark = |mark: Mark| marks[mark as usize].map_or("—".into(), |value| format!("{value:.0}"));
                let apex = turn.apex_us as f64 / 1e6 - START_S + first;
                let side = if sport != Sport::Board {
                    if turn.side == Side::Left {
                        "влево"
                    } else {
                        "вправо"
                    }
                } else if turn.side == front {
                    "пятки"
                } else {
                    "носки"
                };
                println!(
                    "{second:.2}\tповорот\t{side}\tглубже всего в {apex:.2}: наклон {:.0}, колено {}, пояс {}, спина {}, рука {}",
                    turn.most,
                    mark(Mark::Knee),
                    mark(Mark::Waist),
                    mark(Mark::Back),
                    mark(Mark::Arm)
                );
            }
            Event::Rep(depth, _) => println!("{second:.2}\tприсел\t{depth:.0}"),
            other => println!("{second:.2}\t{other:?}"),
        }
    }
    let knee = story.error(|pose| pose.knee(Side::Left), |real| real.knee(0)).0;
    println!("ошибка колена {knee:.1}°");
}
