//! Настоящие прыжки. Строка — когда оторвался, когда приземлился, с, и нагрузка, сотые g, сто раз в секунду.
//!
//! Тридцать — из «Two Wearable Sensor Datasets recording the Countermovement Jump» (White, De Lazzari, Zenodo 10975077, CC BY 4.0): датчик на
//! пояснице, отрыв видела силовая платформа, приземление — по удару. Последний — наш: сноуборд, телефон в кармане штанов, 1 января 2027.

use sensorio_motion::air::{Air, Flight};

fn flight(pulls: &str) -> Option<Flight> {
    let mut air = Air::default();
    let pulls = pulls.split(' ').map(|pull| pull.parse::<f32>().unwrap() / 100.0);
    pulls.enumerate().filter_map(|(step, pull)| air.next(step as i64 * 10_000, pull)).last()
}

#[test]
fn a_real_jump_is_found_and_measured() {
    let rows: Vec<&str> = include_str!("data/jumps.csv").lines().collect();
    let mut errors = Vec::new();
    for row in &rows {
        let mut parts = row.splitn(3, ',');
        let mut second = || parts.next().unwrap().parse::<f32>().unwrap();
        let (from, to) = (second(), second());
        if let Some(flight) = flight(parts.next().unwrap()) {
            assert!((flight.landed_us as f32 / 1e6 - to).abs() < 0.14, "{from} {to} {flight:?}");
            errors.push((flight.seconds - (to - from)).abs());
        }
    }
    errors.sort_by(f32::total_cmp);
    println!(
        "нашёл {} из {}, ошибка в середине {:.2} с, самая большая {:.2} с",
        errors.len(),
        rows.len(),
        errors[errors.len() / 2],
        errors[errors.len() - 1]
    );
    assert!(errors.len() * 10 >= rows.len() * 7, "{} из {}", errors.len(), rows.len()); // из всех 803 — восемь из десяти
    assert!(errors[errors.len() * 9 / 10] < 0.12, "{errors:?}");
    assert!(flight(rows[rows.len() - 1].splitn(3, ',').nth(2).unwrap()).is_some());
    // и на склоне
}
