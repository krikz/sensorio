//! «Оттачиваем»: ездок, про которого известно всё, — встаёт ли он на смене канта и какой ширины его дуги. Телефон лежит в кармане на переднем
//! бедре, что он чувствует — в модели.

use sensorio::Phone;
use sensorio_motion::body::{Place, Side};
use sensorio_motion::coach::{Drill, Sport, CARVE, DOWN, EIGHT, LAY, UP};
use sensorio_sim::{Angles, Dice, Flaws, Ride};

/// До спуска стоит столько секунд, дуга длится столько, и едет он столько метров в секунду; телефон меряет столько раз в секунду.
const CALM_S: f64 = 12.0;
const ARC_S: f64 = 1.6;
const SPEED: f64 = 7.0;
const RATE_HZ: f64 = 104.0;
const G: f32 = 9.80665;

#[derive(Clone, Copy)]
struct Rider {
    /// Насколько колено на смене канта согнуто больше, чем в дуге, °; разогнуто — минус.
    work: f64,
    /// На сколько градусов бедро ходит вдоль доски на пятках и на носках: в начале дуги к носу, к концу к хвосту; наоборот — минус.
    eight: [f64; 2],
    /// Ширина дуги, м.
    radius: f64,
    /// Насколько заваливается, °.
    lean: f64,
    /// Где телефон.
    place: Place,
}

const PLAIN: Rider = Rider { work: 0.0, eight: [0.0; 2], radius: 11.5, lean: 28.0, place: Place::Pelvis };

impl Rider {
    /// События спуска в сорок пять дуг.
    fn rides(self, drill: Option<Drill>) -> Vec<(f64, serde_json::Value)> {
        // за дугу путь поворачивает на столько, °; доска едет, куда смотрит
        let turned = (SPEED * ARC_S / self.radius).to_degrees();
        let ride = Ride::new(CALM_S + 45.0 * ARC_S + 15.0, |second| {
            let since = second - CALM_S;
            if !(0.0..45.0 * ARC_S).contains(&since) {
                return Angles { shank: [10.0; 2], thigh: [-25.0; 2], ..Angles::default() };
            }
            let phase = std::f64::consts::PI * since / ARC_S;
            let knee = 45.0 + self.work / 2.0 * (2.0 * phase).cos();
            let shank = 10.0 + self.lean * phase.sin() + (knee - 45.0) / 3.0;
            Angles {
                shank: [shank; 2],
                thigh: [shank - knee; 2],
                pelvis: 20.0,
                chest: 25.0,
                // впереди левая: к носкам — вправо
                yaw: -turned * std::f64::consts::PI / 2.0 / ARC_S * (phase - 0.3).sin(),
                speed: [0.0, SPEED],
                // нос слева, и крен вправо — это к хвосту
                legs: [-self.eight[usize::from(phase.sin() > 0.0)] * (2.0 * phase).sin(); 2],
                shake: 0.7,
                ..Angles::default()
            }
        });
        // ноль гироскопа вычитает система, а чехла с ремешком нет
        let flaws = Flaws { zero: 0.2, creep: 0.0, ..Flaws::default() };
        let worn = if self.place == Place::Chest { Place::Chest } else { Place::LeftThigh };
        let samples = ride.felt(worn, 0.0, RATE_HZ, flaws, &mut Dice::new(7));
        let mut phone = Phone::new(Sport::Board, Side::Left);
        phone.drill(drill);
        phone.go(0);
        let mut told = Vec::new();
        for (number, sample) in samples.iter().enumerate() {
            let second = number as f64 / RATE_HZ;
            let at_us = 1_000_000 + (second * 1e6) as i64;
            let (gyro, pull) = (sample.gyro, sample.accel * G);
            if number % RATE_HZ as usize == 0 {
                phone.placed(at_us, 2000.0 - 2.0 * second as f32, 3.0, ride.at(second).speed[1] as f32);
            }
            phone.moved(self.place, at_us, [gyro.x, gyro.y, gyro.z], [pull.x, pull.y, pull.z]);
            if number % 10 == 0 {
                told.extend(phone.run(at_us).iter().map(|line| (second, serde_json::from_str(line).unwrap())));
            }
        }
        told
    }
}

/// Сколько дуг вышло и не вышло, что сказано по дороге и что — в конце.
fn heard(told: &[(f64, serde_json::Value)]) -> (usize, usize, Vec<String>, String) {
    let only = |is: &'static str| told.iter().map(|(_, event)| event).filter(move |event| event["is"] == is);
    let good = |well: bool| only("turn").filter(|turn| turn["good"] == well).count();
    let words = |event: &serde_json::Value| event["say"].as_str().unwrap().to_owned();
    let found = (good(true), good(false), only("say").map(words).collect(), words(only("run").next_back().unwrap()));
    println!("вышло {}, нет {}; {:?}; {}", found.0, found.1, found.2, found.3);
    found
}

/// Встаёт на каждой смене канта: звон почти на каждой дуге и ни одной просьбы, а в итоге — сколько вышло.
#[test]
fn every_arc_he_gets_up_in_is_good() {
    let told = Rider { work: -40.0, ..PLAIN }.rides(Some(Drill::Up));
    let (good, bad, said, summary) = heard(&told);
    assert!(good >= 30 && bad <= 2, "{good} {bad}");
    assert!(said.is_empty(), "{said:?}");
    assert!(summary.contains(&format!(" Разгрузка вверх — {good} из {}.", good + bad)), "{summary}");
    // а узнаёт об этом, пока помнит: меньше чем через секунду после смены канта
    let turns = told.iter().filter(|(_, event)| event["good"] == true);
    let late = turns.map(|(second, _)| (second - CALM_S).rem_euclid(ARC_S)).fold(0.0, f64::max);
    assert!(late < 1.0, "{late}");
}

/// Оттачивает «вниз», а сам встаёт: просит об этом трижды — и ни о чём другом.
#[test]
fn the_coach_asks_only_for_what_he_chose() {
    let (good, bad, said, summary) = heard(&Rider { work: -40.0, ..PLAIN }.rides(Some(Drill::Down)));
    assert!(good == 0 && bad >= 30, "{good} {bad}");
    assert!(said.len() == 3 && said.iter().all(|words| words == DOWN[0].ask), "{said:?}");
    assert!(summary.contains(" Разгрузка вниз — 0 из "), "{summary}");
}

/// Присел — вышло «вниз», а «вверх» — нет. Ноги не работают — не вышло ни то ни другое.
#[test]
fn sitting_down_is_the_other_drill() {
    let sits = Rider { work: 40.0, ..PLAIN };
    let (good, bad, ..) = heard(&sits.rides(Some(Drill::Down)));
    assert!(good >= 30 && bad <= 2, "{good} {bad}");
    let (good, _, said, _) = heard(&sits.rides(Some(Drill::Up)));
    assert!(good <= 1 && said.iter().all(|words| words == UP[0].ask), "{good} {said:?}"); // под конец он встаёт
    for drill in [Drill::Up, Drill::Down] {
        assert!(heard(&PLAIN.rides(Some(drill))).0 <= 1);
    }
}

/// Таз ходит восьмёркой размашистее, чем выходит само, — вышло; наоборот или никак — просит.
#[test]
fn the_hips_draw_a_figure_of_eight() {
    let (good, bad, said, summary) = heard(&Rider { eight: [9.0; 2], ..PLAIN }.rides(Some(Drill::Eight)));
    assert!(good >= 30 && bad <= 2 && said.is_empty(), "{good} {bad} {said:?}");
    assert!(summary.contains(" Таз восьмёркой — "), "{summary}");
    for eight in [0.0, -9.0] {
        let (good, bad, said, _) = heard(&Rider { eight: [eight; 2], ..PLAIN }.rides(Some(Drill::Eight)));
        assert!(good <= 1 && bad >= 30 && !said.is_empty(), "{eight}: {good} {bad} {said:?}");
        assert!(said.iter().all(|words| words == EIGHT[0].ask), "{said:?}");
    }
}

/// Телефон сел в карман криво, и завал протёк в наклон вдоль доски: на пятках восьмёрки будто нет, на носках — вдвое. Судим по двум дугам вместе: то
/// же, что у ездока, у которого она одинаковая.
#[test]
fn a_crooked_phone_does_not_bend_the_eight() {
    let (good, bad, said, summary) = heard(&Rider { eight: [1.0, 17.0], ..PLAIN }.rides(Some(Drill::Eight)));
    assert!(good >= 30 && bad <= 2 && said.is_empty(), "{good} {bad} {said:?}");
    assert!(!summary.contains(" реже."), "{summary}");
    let (good, bad, ..) = heard(&Rider { eight: [-8.0, 8.0], ..PLAIN }.rides(Some(Drill::Eight)));
    assert!(good <= 1 && bad >= 30, "{good} {bad}");
}

/// Доска ведёт дугу по своему вырезу — вышло; дуга втрое шире — просит лечь глубже, а втрое туже — не крутить: сама бы доска так не повернула.
#[test]
fn an_arc_as_wide_as_the_sidecut_is_a_carve() {
    let (good, bad, said, summary) = heard(&Rider { radius: 8.5, ..PLAIN }.rides(Some(Drill::Carve)));
    assert!(good >= 30 && bad <= 4 && said.is_empty(), "{good} {bad} {said:?}");
    assert!(summary.contains(&format!(" Карвинг — {good} из {}.", good + bad)), "{summary}"); // дзыней — столько же
    for (radius, rule) in [(25.0, CARVE[1]), (4.0, CARVE[0])] {
        let (good, bad, said, _) = heard(&Rider { radius, ..PLAIN }.rides(Some(Drill::Carve)));
        assert!(good <= 2 && bad >= 30 && said[0] == rule.ask, "{radius}: {good} {bad} {said:?}");
    }
}

/// Карвинг с разгрузкой — и то и другое сразу: только режет или только встаёт — просит о том, чего не хватает.
#[test]
fn a_carve_with_an_unloading_is_both_at_once() {
    let carves = Rider { radius: 8.5, ..PLAIN };
    let (good, bad, said, summary) = heard(&Rider { work: -40.0, ..carves }.rides(Some(Drill::CarveUp)));
    assert!(good >= 30 && bad <= 4 && said.is_empty(), "{good} {bad} {said:?}");
    assert!(summary.contains(&format!(" Карвинг с разгрузкой вверх — {good} из {}.", good + bad)), "{summary}");
    let (good, bad, ..) = heard(&Rider { work: 40.0, ..carves }.rides(Some(Drill::CarveDown)));
    assert!(good >= 30 && bad <= 4, "{good} {bad}");
    for (rider, ask) in [(carves, UP[0].ask), (Rider { radius: 25.0, work: -40.0, ..PLAIN }, CARVE[1].ask)] {
        let (good, bad, said, _) = heard(&rider.rides(Some(Drill::CarveUp)));
        assert!(good <= 2 && bad >= 30, "{good} {bad}");
        assert!(!said.is_empty() && said.iter().all(|words| words == ask), "{said:?}");
    }
}

/// Лёг почти на снег — вышла укладка; катается, как всегда, — просит глубже.
#[test]
fn lying_down_is_deeper_than_usual() {
    let (good, bad, said, summary) = heard(&Rider { lean: 55.0, radius: 4.0, ..PLAIN }.rides(Some(Drill::Lay)));
    assert!(good >= 30 && bad <= 4 && said.is_empty(), "{good} {bad} {said:?}");
    assert!(summary.contains(" Укладка — "), "{summary}");
    let (good, bad, said, _) = heard(&PLAIN.rides(Some(Drill::Lay)));
    assert!(good == 0 && bad >= 30 && said.iter().all(|words| words == LAY[0].ask), "{good} {bad} {said:?}");
}

/// Ничего не выбрал — о видах ни слова. С груди колена не видно — так и скажет.
#[test]
fn without_a_choice_or_a_view_of_the_knee_nothing_is_judged() {
    let gets_up = Rider { work: -40.0, ..PLAIN };
    let told = gets_up.rides(None);
    assert!(told.iter().all(|(_, event)| event["is"] != "turn" || event["good"].is_null()));
    let (good, bad, said, summary) = heard(&Rider { place: Place::Chest, ..gets_up }.rides(Some(Drill::Up)));
    assert!((good, bad) == (0, 0) && said.is_empty(), "{good} {bad} {said:?}");
    assert!(summary.ends_with(" Ног не вижу: телефон — в карман штанов."), "{summary}");
}
