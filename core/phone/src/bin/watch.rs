//! Тренер, который смотрит: позу видит камера, а не датчики. Правила и слова — те же, что в телефоне.
//!
//! `cargo run --release -p sensorio-phone --bin watch`
//!
//! В stdin — по строке на кадр: `секунда,голень Л,голень П,бедро Л,бедро П,спина` — наклоны от отвеса, °: вперёд — плюс,
//! назад — минус, не видно — пусто. Хватит одного бедра; спина нужна, чтобы о ней говорить. В stdout сразу — события строками JSON:
//! приседание, что сказать, а когда кадры кончатся — итог подхода. Кадры могут идти редко: между ними поза достраивается.

use std::io::{BufRead, Write};

use sensorio::told;
use sensorio_motion::body::{Lean, Place, Pose, Side, PLACES};
use sensorio_motion::coach::Sport;
use sensorio_motion::trainer::{Event, Trainer};

const SEEN: [Place; 5] = [Place::LeftShank, Place::RightShank, Place::LeftThigh, Place::RightThigh, Place::Chest];
/// Шаг, с которым поза достраивается, мкс, и разрыв, через который уже не достроить.
const STEP_US: i64 = 20_000;
const GAP_US: i64 = 1_000_000;

/// Кадр: когда и какие наклоны видно.
fn frame(line: &str) -> Option<(i64, [Option<f32>; SEEN.len()])> {
    let mut row = line.split(',').map(str::trim);
    let at_us = (row.next()?.parse::<f64>().ok()? * 1e6) as i64;
    let mut leans = [None; SEEN.len()];
    for lean in &mut leans {
        *lean = row.next()?.parse().ok();
    }
    Some((at_us, leans))
}

fn pose(at_us: i64, forward: impl Fn(usize) -> Option<f32>) -> Pose {
    let mut leans = [None; PLACES];
    for (at, place) in SEEN.into_iter().enumerate() {
        leans[place as usize] = forward(at).map(|forward| Lean { forward, right: 0.0, total: forward.abs() });
    }
    Pose { at_us, leans, yaw: None }
}

fn main() {
    let mut trainer = Trainer::watching();
    let mut out = std::io::stdout().lock();
    let mut tell = |event: Event| {
        writeln!(out, "{}", told::json(&event, Sport::Squat, Side::Left))
            .and_then(|()| out.flush())
            .expect("некуда писать");
    };
    let mut last: Option<(i64, [Option<f32>; SEEN.len()])> = None;
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Some((at_us, leans)) = frame(&line) else { continue };
        if let Some((from_us, before)) = last.filter(|(from_us, _)| (1..=GAP_US).contains(&(at_us - from_us))) {
            for now_us in (from_us + STEP_US..at_us).step_by(STEP_US as usize) {
                let share = (now_us - from_us) as f32 / (at_us - from_us) as f32;
                let between = |at: usize| Some(before[at]? + (leans[at]? - before[at]?) * share);
                trainer.seen(pose(now_us, between), &mut tell);
            }
        }
        trainer.seen(pose(at_us, |at| leans[at]), &mut tell);
        last = Some((at_us, leans));
    }
    tell(Event::Run(trainer.summary()));
}
