//! Три человека приседают перед камерой: один — как надо, второй — мелко, третий валит спину.

use std::io::Write;
use std::process::{Command, Stdio};

/// Шесть приседаний по три секунды, десять кадров в секунду: бедро внизу наклонено на `thigh`, спина — на `back`. Что сказал
/// тренер, по порядку; последнее — итог.
fn told(thigh: f32, back: f32) -> Vec<String> {
    answers((0..190).map(|frame| {
        let second = frame as f32 / 10.0;
        let low = 0.5 - 0.5 * (second / 3.0 * std::f32::consts::TAU).cos();
        let (shin, thigh, back) = (25.0 * low, -thigh * low, back * low);
        // каждый седьмой кадр правой ноги не видно
        let right = if frame % 7 == 3 { String::new() } else { format!("{thigh:.1}") };
        format!("{second:.2},{shin:.1},{shin:.1},{thigh:.1},{right},{back:.1}")
    }))
}

/// Кадры — строками, слова тренера — по порядку.
fn answers(rows: impl Iterator<Item = String>) -> Vec<String> {
    let mut program = Command::new(env!("CARGO_BIN_EXE_watch"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("не запустился");
    let mut frames = program.stdin.take().unwrap();
    for row in rows {
        writeln!(frames, "{row}").unwrap();
    }
    drop(frames);
    let answer = String::from_utf8(program.wait_with_output().unwrap().stdout).unwrap();
    answer
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap()["say"].as_str().unwrap().to_owned())
        .collect()
}

/// Что сказал тренер: кадры — пять раз в секунду, как у камеры робота, видно только бедро и спину.
fn seen(seconds: f32, thigh: impl Fn(f32) -> f32) -> Vec<String> {
    let frames = (0..(seconds * 5.0) as usize).map(|frame| frame as f32 / 5.0);
    answers(frames.map(|second| format!("{second:.2},,,{:.1},,{:.1}", -thigh(second), thigh(second) / 3.0)))
}

#[test]
fn a_squat_a_second_is_counted_too() {
    let said = seen(12.5, |second| 45.0 - 45.0 * (second / 1.2 * std::f32::consts::TAU).cos());
    assert_eq!(said.last().unwrap(), "Десять приседаний. Все до низа.", "{said:?}");
}

#[test]
fn a_walk_past_the_camera_is_not() {
    // шаг в секунду, бедро уходит на 33°; а до того — два настоящих приседания
    let walk = |second: f32| 33.0 * (second * std::f32::consts::PI).sin().abs();
    let squat = |second: f32| 45.0 - 45.0 * (second / 3.0 * std::f32::consts::TAU).cos();
    let said = seen(26.0, |second| if second < 6.0 { squat(second) } else { walk(second) });
    assert_eq!(said, ["Раз", "Два", "Два приседания. Все до низа."]);
}

#[test]
fn one_wrong_frame_is_not_a_squat() {
    let said = seen(6.0, |second| if (2.9..3.1).contains(&second) { 90.0 } else { 3.0 });
    assert_eq!(said, ["Ноль приседаний."]);
}

#[test]
fn a_half_squat_is_called_out() {
    let depths = [90.0, 90.0, 43.0, 90.0];
    let said = seen(12.5, |second| {
        let depth = depths[((second / 3.0) as usize).min(3)];
        depth * (0.5 - 0.5 * (second / 3.0 * std::f32::consts::TAU).cos())
    });
    assert_eq!(said, ["Раз", "Два", "Мелко, не считаю.", "Три", "Три приседания. Все до низа."]);
}

#[test]
fn who_never_gets_low_is_not_met_with_silence() {
    let said = seen(15.5, |second| 21.0 - 21.0 * (second / 3.0 * std::f32::consts::TAU).cos());
    assert_eq!(said[..2], ["Мелко, не считаю.", "Мелко, не считаю."], "{said:?}");
    assert_eq!(said.last().unwrap(), "Ноль приседаний.");
}

#[test]
fn a_good_one_is_only_counted() {
    assert_eq!(told(92.0, 30.0), ["Раз", "Два", "Три", "Четыре", "Пять", "Шесть", "Шесть приседаний. Все до низа."]);
}

#[test]
fn a_shallow_one_is_asked_to_go_deeper() {
    let said = told(62.0, 30.0);
    assert!(said.contains(&"Глубже.".into()), "{said:?}");
    assert_eq!(said.last().unwrap(), "Шесть приседаний. До низа — 0 из 6.");
}

#[test]
fn a_bent_back_is_noticed_first() {
    let said = told(92.0, 65.0);
    assert_eq!(said[..3], ["Раз", "Два", "Спину ровнее."], "{said:?}");
}
