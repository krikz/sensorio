//! Три человека приседают перед камерой: один — как надо, второй — мелко, третий валит спину.

use std::io::Write;
use std::process::{Command, Stdio};

/// Шесть приседаний по три секунды, десять кадров в секунду: бедро внизу наклонено на `thigh`, спина — на `back`. Что сказал
/// тренер, по порядку; последнее — итог.
fn told(thigh: f32, back: f32) -> Vec<String> {
    let mut program = Command::new(env!("CARGO_BIN_EXE_watch"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("не запустился");
    let mut frames = program.stdin.take().unwrap();
    for frame in 0..190 {
        let second = frame as f32 / 10.0;
        let low = 0.5 - 0.5 * (second / 3.0 * std::f32::consts::TAU).cos();
        let (shin, thigh, back) = (25.0 * low, -thigh * low, back * low);
        // каждый седьмой кадр правой ноги не видно
        let right = if frame % 7 == 3 { String::new() } else { format!("{thigh:.1}") };
        writeln!(frames, "{second:.2},{shin:.1},{shin:.1},{thigh:.1},{right},{back:.1}").unwrap();
    }
    drop(frames);
    let answer = String::from_utf8(program.wait_with_output().unwrap().stdout).unwrap();
    answer
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap()["say"].as_str().unwrap().to_owned())
        .collect()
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
