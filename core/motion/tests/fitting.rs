//! Примерка с человеком, который делает, что велено, — и датчиками, которые откликаются не сразу, пропадают и молчат.

use std::f32::consts::PI;

use sensorio_motion::body::{Misfit, Place, Side};
use sensorio_motion::coach::Sport;
use sensorio_motion::math::{radians, Quat, Vec3};
use sensorio_motion::packet::{Pose, STEP, TURNS};
use sensorio_motion::trainer::{Event, Trainer};

const LEFT: Vec3 = Vec3::new(0.0, 1.0, 0.0);
const WORN: [Place; 3] = [Place::Pelvis, Place::LeftThigh, Place::LeftShank];
/// Пакет — четыре поворота; шаг у датчика — 328 тиков по 1/32768 с.
const PACKET_US: i64 = 40_039;

struct Told(Vec<(f32, Event)>);

impl Told {
    /// Когда это было сказано: каждый раз.
    fn when(&self, words: &str) -> Vec<f32> {
        let said = |event: &Event| matches!(event, Event::Say(said) if said.contains(words));
        self.0.iter().filter(|(_, event)| said(event)).map(|(second, _)| *second).collect()
    }

    fn has(&self, wanted: Event) -> bool {
        self.0.iter().any(|(_, event)| *event == wanted)
    }

    fn misfits(&self) -> usize {
        self.0.iter().filter(|(_, event)| matches!(event, Event::Misfit(..))).count()
    }
}

/// Примерка: человек трижды приседает через секунду после каждой просьбы. `hears` — слышен ли сейчас этот датчик.
fn fit(trainer: &mut Trainer, seconds: f32, hears: impl Fn(Place, f32) -> bool) -> Told {
    trainer.fit(&WORN);
    let (mut told, mut asked) = (Vec::new(), None);
    for step in 0..(seconds * 25.0) as u32 {
        let second = step as f32 * PACKET_US as f32 / 1e6;
        let now_us = 9_000_000 + i64::from(step) * PACKET_US;
        let into = asked.map_or(0.0, |asked: f32| (second - asked - 1.0).clamp(0.0, 6.0));
        let depth = (1.0 - (into * PI).cos()) * 30.0;
        for place in WORN.into_iter().filter(|&place| hears(place, second)) {
            let turn = Quat::about(LEFT, radians(depth * if place == Place::LeftThigh { -1.0 } else { 0.6 }));
            // часы голени пошли с нуля: первый поворот её первого пакета был «раньше начала»
            let at = step * 4 * STEP + if place == Place::LeftShank { 0 } else { 7_000_000 };
            let packet =
                Pose { number: step as u8, state: 0, battery_mv: 3900, at, jolt_mg: 1000, turns: [turn; TURNS] };
            trainer.heard(place, &packet.write(), now_us).expect("пакет цел");
        }
        trainer.run(now_us, &mut |event| {
            if matches!(event, Event::Say(words) if words.contains("присядь")) {
                asked = Some(second);
            }
            told.push((second, event));
        });
    }
    Told(told)
}

fn trainer() -> Trainer {
    Trainer::new(Sport::Board, Side::Left)
}

#[test]
fn everybody_here_takes_a_quarter_of_a_minute() {
    let told = fit(&mut trainer(), 20.0, |_, _| true);
    assert!(told.has(Event::Fitted), "{:?}", told.0);
    assert_eq!(told.misfits(), 0, "{:?}", told.0);
    // просьбу дают дослушать, и только потом две секунды покоя
    let (stand, squat) = (told.when("Встань прямо"), told.when("присядь"));
    assert!(squat[0] - stand[0] > 4.4, "{stand:?} {squat:?}");
}

#[test]
fn a_late_sensor_is_waited_for() {
    let told = fit(&mut trainer(), 30.0, |place, second| place != Place::LeftShank || second > 6.0);
    let stand = told.when("Встань прямо");
    assert!(stand.len() == 1 && stand[0] > 6.0, "{:?}", told.0);
    assert!(told.has(Event::Fitted) && told.misfits() == 0, "{:?}", told.0);
}

#[test]
fn a_silent_sensor_is_named_and_waited_for() {
    let told = fit(&mut trainer(), 50.0, |place, second| place != Place::LeftShank || second > 25.0);
    let gone = told.0.iter().find(|(_, event)| *event == Event::Gone(Place::LeftShank)).expect("не назвал");
    assert!((19.0..22.0).contains(&gone.0), "{:?}", told.0);
    assert!(told.when("Встань прямо")[0] > 25.0, "{:?}", told.0);
    assert!(told.has(Event::Back(Place::LeftShank)) && told.has(Event::Fitted), "{:?}", told.0);
}

#[test]
fn a_sensor_lost_among_the_squats_starts_them_over() {
    let told = fit(&mut trainer(), 45.0, |place, second| place != Place::Pelvis || !(7.0..13.0).contains(&second));
    assert_eq!(told.when("Встань прямо").len(), 2, "{:?}", told.0);
    assert!(told.has(Event::Gone(Place::Pelvis)) && told.has(Event::Back(Place::Pelvis)), "{:?}", told.0);
    assert!(told.has(Event::Fitted) && told.misfits() == 0, "{:?}", told.0);
}

#[test]
fn a_sensor_that_slept_through_the_stand_is_asked_to_stand_again() {
    // связь замерла на две с лишним секунды: пропажей это ещё не зовётся, а стойки у датчика нет
    let told = fit(&mut trainer(), 45.0, |place, second| place != Place::Pelvis || !(2.0..4.8).contains(&second));
    assert!(told.has(Event::Misfit(Place::Pelvis, Misfit::Restless)), "{:?}", told.0);
    assert_eq!(told.when("Встань прямо").len(), 2, "{:?}", told.0);
    assert!(told.has(Event::Fitted), "{:?}", told.0);
}

#[test]
fn the_phone_in_the_hand_is_not_fitted() {
    let mut trainer = trainer();
    for step in 0..100 {
        let turn = Quat::about(Vec3::new(1.0, 0.0, 0.0), step as f32 * 0.7);
        trainer.moved(Place::Chest, 9_000_000 + step * 20_000, turn);
    }
    let told = fit(&mut trainer, 20.0, |_, _| true);
    assert!(told.has(Event::Fitted), "{:?}", told.0);
    assert!(trainer.mounts()[Place::Chest as usize].is_none());
    assert!(WORN.iter().all(|&place| trainer.mounts()[place as usize].is_some()));
}
