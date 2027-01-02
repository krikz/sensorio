//! Прослушать запись приложения ещё раз — уже нынешним ядром: что оно сказало бы сейчас.
//!
//! `zcat запись.csv.gz | cargo run --release -p sensorio-phone --bin listen [--curve]`
//!
//! Печатает события с секундами от начала; `--curve` — ещё и кривую: десять раз в секунду наклоны, поворот тела и едет ли
//! человек, чтобы нарисовать и увидеть, где порог неправ. Вид записи — `app`, `Recorder.kt`.

use std::io::BufRead;

use sensorio::Phone;
use sensorio_motion::body::{Place, Side};
use sensorio_motion::coach::{Drill, Sport};

fn bytes(hex: &str) -> Option<Vec<u8>> {
    (0..hex.len() / 2).map(|at| u8::from_str_radix(hex.get(at * 2..at * 2 + 2)?, 16).ok()).collect()
}

fn place(number: &str) -> Option<Place> {
    Place::ALL.get(number.parse::<usize>().ok()?).copied()
}

/// Строка — в ядро; что в ней не так — `None`: запись, оборванная на полуслове, — не беда.
fn take(phone: &mut Phone, kind: &str, at_us: i64, rest: &str) -> Option<()> {
    match kind {
        "S" => {
            let (number, values) = rest.split_once(',')?;
            let values: Vec<f32> = values.split(',').map(|value| value.parse().ok()).collect::<Option<_>>()?;
            let [gx, gy, gz, ax, ay, az] = values[..] else { return None };
            phone.moved(place(number)?, at_us, [gx, gy, gz], [ax, ay, az]);
        }
        "B" => phone.pressed(at_us, rest.parse().ok()?),
        "L" => {
            let values: Vec<f32> = rest.split(',').map(|value| value.parse().unwrap_or(f32::NAN)).collect();
            let [_, _, metres, speed, _, _, close_m] = values[..] else { return None };
            phone.placed(at_us, metres, close_m, speed);
        }
        "P" => {
            let (number, hex) = rest.split_once(',')?;
            phone.packet(place(number)?, &bytes(hex)?, at_us)?;
        }
        "D" => phone.drill(Drill::ALL.into_iter().find(|drill| format!("{drill:?}") == rest)),
        "C" => {
            let (what, worn) = rest.split_once(' ').unwrap_or((rest, "0"));
            match what {
                "fit" => phone.fit(worn.parse().ok()?),
                "go" | "Going" => phone.go(worn.parse().ok()?), // первые записи — с большой буквы и без датчиков
                _ => {}
            }
        }
        _ => {}
    }
    Some(())
}

fn main() {
    let curve = std::env::args().any(|word| word == "--curve");
    let mut lines = std::io::stdin().lock().lines().map_while(Result::ok);
    let head = lines.next().expect("пустая запись");
    let sport = [("Ski", Sport::Ski), ("Squat", Sport::Squat)]
        .iter()
        .find(|(name, _)| head.contains(name))
        .map_or(Sport::Board, |(_, sport)| *sport);
    let front = if head.contains("правая впереди") { Side::Right } else { Side::Left };
    println!("{head}");
    let mut phone = Phone::new(sport, front);
    let (mut began, mut ran_us, mut drawn_us, mut broken) = (None, 0, 0, 0);
    for line in lines {
        let mut parts = line.splitn(3, ',');
        let (Some(kind), Some(time), Some(rest)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let Ok(at_us) = time.parse::<i64>() else { continue };
        let first_us = *began.get_or_insert(at_us);
        let second = |us: i64| (us - first_us) as f64 / 1e6;
        broken += u32::from(take(&mut phone, kind, at_us, rest).is_none());
        if at_us - ran_us < 100_000 {
            continue;
        }
        ran_us = at_us;
        for event in phone.run(at_us) {
            println!("{:8.2}  {event}", second(at_us));
        }
        if curve && at_us - drawn_us >= 100_000 {
            drawn_us = at_us;
            let row = phone.drawn().map(|value| if value.is_nan() { String::new() } else { format!("{value:.1}") });
            let sway = phone.swayed().map(|value| format!("{value:.2}"));
            let spot =
                phone
                    .balance()
                    .map(|value| if value.is_nan() { String::new() } else { format!("{:.1}", value * 100.0) });
            println!(
                "#{:.2},{},{},{},{:?}",
                second(at_us),
                row.join(","),
                sway.join(","),
                spot.join(","),
                phone.rides(at_us)
            );
        }
    }
    for told in phone.sum_up() {
        println!("     итог  {told}");
    }
    if broken > 0 {
        println!("не разобрал строк: {broken}");
    }
}
