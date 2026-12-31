//! Примерка с человеком, который делает, что велено, — и датчиками, которые откликаются не сразу, пропадают, молчат и лежат
//! на столе. Чем бы ни кончилось, она кончается.

use std::f32::consts::PI;

use sensorio_motion::body::{Misfit, Place, Side, PLACES};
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

    fn times(&self, wanted: Event) -> usize {
        self.0.iter().filter(|(_, event)| *event == wanted).count()
    }

    fn misfits(&self) -> usize {
        self.0.iter().filter(|(_, event)| matches!(event, Event::Misfit(..))).count()
    }

    /// Чем кончилось: когда — и кого не примерили.
    fn end(&self) -> (f32, Vec<Place>) {
        let end = self.0.iter().find_map(|(second, event)| match event {
            Event::Fitted { without } => Some((*second, without)),
            _ => None,
        });
        let (second, without) = end.unwrap_or_else(|| panic!("не кончилась: {:?}", self.0));
        (second, Place::ALL.into_iter().filter(|&place| without[place as usize]).collect())
    }
}

/// Примерка: через секунду после каждой просьбы присесть человек приседает трижды. `hears` — слышен ли сейчас этот датчик,
/// `leans` — на сколько градусов он наклоняется внизу, когда просят в который раз; человек, который не стоит на месте, —
/// `restless`.
fn fit_with(
    trainer: &mut Trainer,
    worn: &[Place],
    hears: impl Fn(Place, f32) -> bool,
    leans: impl Fn(Place, u8) -> f32,
    restless: bool,
) -> Told {
    trainer.fit(worn);
    let (mut told, mut asked, mut times) = (Vec::new(), None, 0);
    for step in 0..100 * 25_u32 {
        let second = step as f32 * PACKET_US as f32 / 1e6;
        let now_us = 9_000_000 + i64::from(step) * PACKET_US;
        let into = asked.map_or(0.0, |asked: f32| (second - asked - 1.0).clamp(0.0, 6.0));
        let depth = if restless { (second * 9.0).sin() } else { 0.5 - 0.5 * (into * PI).cos() };
        for &place in worn.iter().filter(|&&place| hears(place, second)) {
            let turn = Quat::about(LEFT, radians(depth * leans(place, times)));
            // часы голени пошли с нуля: первый поворот её первого пакета был «раньше начала»
            let at = step * 4 * STEP + if place == Place::LeftShank { 0 } else { 7_000_000 };
            let packet =
                Pose { number: step as u8, state: 0, battery_mv: 3900, at, jolt_mg: 1000, turns: [turn; TURNS] };
            trainer.heard(place, &packet.write(), now_us).expect("пакет цел");
        }
        trainer.run(now_us, &mut |event| {
            if matches!(event, Event::Say(words) if words.contains("присядь") || words.contains("Присядь"))
            {
                (asked, times) = (Some(second), times + 1);
            }
            told.push((second, event));
        });
    }
    Told(told)
}

fn bends(place: Place, _: u8) -> f32 {
    if place == Place::LeftThigh {
        -60.0
    } else {
        30.0
    }
}

fn fit(trainer: &mut Trainer, hears: impl Fn(Place, f32) -> bool) -> Told {
    fit_with(trainer, &WORN, hears, bends, false)
}

fn trainer() -> Trainer {
    Trainer::new(Sport::Board, Side::Left)
}

#[test]
fn everybody_here_takes_a_quarter_of_a_minute() {
    let told = fit(&mut trainer(), |_, _| true);
    let (second, without) = told.end();
    assert!(without.is_empty() && second < 15.0 && told.misfits() == 0, "{:?}", told.0);
    // просьбу дают дослушать, и только потом две секунды покоя
    let (stand, squat) = (told.when("Встань прямо"), told.when("присядь"));
    assert!(squat[0] - stand[0] > 4.4, "{stand:?} {squat:?}");
}

#[test]
fn a_late_sensor_is_waited_for() {
    let told = fit(&mut trainer(), |place, second| place != Place::LeftShank || second > 6.0);
    let stand = told.when("Встань прямо");
    assert!(stand.len() == 1 && stand[0] > 6.0, "{:?}", told.0);
    assert!(told.end().1.is_empty() && told.misfits() == 0, "{:?}", told.0);
}

#[test]
fn a_silent_sensor_is_named_and_not_waited_for_any_longer() {
    let mut trainer = trainer();
    let told = fit(&mut trainer, |place, _| place != Place::LeftShank);
    let gone = told.0.iter().find(|(_, event)| *event == Event::Gone(Place::LeftShank)).expect("не назвал");
    assert!((19.0..21.0).contains(&gone.0), "{:?}", told.0);
    assert!(told.when("Встань прямо")[0] >= gone.0, "{:?}", told.0);
    assert_eq!(told.end().1, [Place::LeftShank]);
    assert!(trainer.mounts()[Place::LeftThigh as usize].is_some());
    assert_eq!(told.when("Не все датчики понял").len(), 1);
}

#[test]
fn nobody_answers_and_it_ends_all_the_same() {
    let told = fit(&mut trainer(), |_, _| false);
    let (second, without) = told.end();
    assert!(without == WORN && second < 21.0 && told.when("Встань прямо").is_empty(), "{:?}", told.0);
}

#[test]
fn a_sensor_lost_among_the_squats_starts_them_over() {
    let told = fit(&mut trainer(), |place, second| place != Place::Pelvis || !(7.0..13.0).contains(&second));
    assert_eq!(told.when("Встань прямо").len(), 2, "{:?}", told.0);
    assert_eq!((told.times(Event::Gone(Place::Pelvis)), told.times(Event::Back(Place::Pelvis))), (1, 1));
    assert!(told.end().1.is_empty() && told.misfits() == 0, "{:?}", told.0);
}

#[test]
fn a_sensor_that_slept_through_the_stand_is_asked_to_stand_again() {
    // связь замерла на две с лишним секунды: пропажей это ещё не зовётся, а стойки у датчика нет
    let told = fit(&mut trainer(), |place, second| place != Place::Pelvis || !(2.0..4.8).contains(&second));
    assert_eq!(told.times(Event::Misfit(Place::Pelvis, Misfit::Restless)), 1, "{:?}", told.0);
    assert_eq!(told.when("Встань прямо").len(), 2, "{:?}", told.0);
    assert!(told.end().1.is_empty(), "{:?}", told.0);
}

#[test]
fn a_sensor_left_on_the_table_does_not_keep_the_person_squatting() {
    let mut trainer = trainer();
    let on_table = |place, times| if place == Place::Pelvis { 0.0 } else { bends(place, times) };
    let told = fit_with(&mut trainer, &WORN, |_, _| true, on_table, false);
    assert_eq!(told.times(Event::Misfit(Place::Pelvis, Misfit::Shallow)), 2, "{:?}", told.0);
    assert_eq!(told.when("Присядь ещё").len(), 1, "{:?}", told.0);
    assert_eq!(told.end().1, [Place::Pelvis]);
    assert!(trainer.mounts()[Place::LeftThigh as usize].is_some());
}

#[test]
fn a_person_who_does_not_squat_or_stand_is_let_go() {
    let told = fit_with(&mut trainer(), &WORN, |_, _| true, |_, _| 0.0, false);
    let (second, without) = told.end();
    assert!(without == WORN && second < 45.0, "{:?}", told.0);
    let told = fit_with(&mut trainer(), &WORN, |_, _| true, |_, _| 20.0, true);
    let (second, without) = told.end();
    assert!(without == WORN && second < 65.0 && told.when("присядь").is_empty(), "{:?}", told.0);
}

#[test]
fn a_shin_in_a_stiff_boot_is_seen_when_the_heels_come_up() {
    let mut trainer = trainer();
    // ботинок даёт голени семь градусов; попросили ещё раз — человек оторвал пятки
    let boot = |place, times| if place == Place::LeftShank && times < 2 { 7.0 } else { bends(place, times) };
    let told = fit_with(&mut trainer, &WORN, |_, _| true, boot, false);
    assert_eq!(told.misfits(), told.times(Event::Misfit(Place::LeftShank, Misfit::Shallow)), "{:?}", told.0);
    assert_eq!(told.when("Пятки можно оторвать").len(), 1, "{:?}", told.0);
    assert!(told.end().1.is_empty(), "{:?}", told.0);
    let lean = trainer.mounts()[Place::LeftShank as usize].expect("не примерен").lean(Quat::about(LEFT, radians(40.0)));
    assert!((lean.forward - 40.0).abs() < 0.5 && lean.right.abs() < 0.5, "{lean:?}");
}

#[test]
fn a_lone_shin_needs_no_thigh_to_count_the_squats() {
    // голень наклоняется меньше, чем нужно счёту приседаний, — примерка кончается по времени
    let told = fit_with(&mut trainer(), &[Place::LeftShank], |_, _| true, |_, _| 18.0, false);
    let (second, without) = told.end();
    assert!(without.is_empty() && second < 22.0 && told.misfits() == 0, "{:?}", told.0);
}

#[test]
fn the_phone_in_the_hand_is_not_fitted() {
    let mut trainer = trainer();
    for step in 0..100 {
        let turn = Quat::about(Vec3::new(1.0, 0.0, 0.0), step as f32 * 0.7);
        trainer.moved(Place::Chest, 9_000_000 + step * 20_000, turn);
    }
    let told = fit(&mut trainer, |_, _| true);
    assert_eq!(told.times(Event::Fitted { without: [false; PLACES] }), 1, "{:?}", told.0);
    assert!(trainer.mounts()[Place::Chest as usize].is_none());
    assert!(WORN.iter().all(|&place| trainer.mounts()[place as usize].is_some()));
}
