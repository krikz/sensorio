//! Едем с датчиками, которых ещё нет: сходятся ли углы и вовремя ли подсказки.

use sensorio_motion::body::{Place, Side, PLACES};
use sensorio_motion::coach::BOARD;
use sensorio_motion::trainer::Event;
use sensorio_sim::session::{Setup, Story, LEGS};
use sensorio_sim::{Angles, Flaws};

/// Связанные повороты на доске, левая нога впереди: 2 с на пятках, 2 с на носках. `heel` — сгиб колена на пятках.
fn carving(heel: impl Fn(f64) -> f64) -> impl Fn(f64) -> Angles {
    move |second| {
        let way = (second * std::f64::consts::PI / 2.0).sin(); // на пятках — плюс
        let lean = -45.0 * way;
        let knee = if way > 0.0 { 25.0 + (heel(second) - 25.0) * way } else { 25.0 - 25.0 * way };
        let speed = 9.0;
        let pull = 9.81 * (0.8 * lean).to_radians().tan();
        Angles {
            shank: [lean + 6.0, lean + 4.0],
            board: if way > 0.0 { lean } else { 1.25 * lean }, // на носках голени давят в язычки: доска стоит круче
            thigh: [lean + 6.0 - knee, lean + 4.0 - knee - 3.0],
            pelvis: 12.0 + 0.45 * lean,
            chest: 20.0 + 0.4 * lean,
            arm: [30.0, 35.0 + 50.0 * way.max(0.0)],
            right: 6.0 * (second * 1.1).sin(),
            yaw: -(pull / speed).to_degrees(),
            speed: [0.0, speed],
            shake: 0.7,
            ..Angles::default()
        }
    }
}

fn sides(story: &Story) -> Vec<Side> {
    story
        .events
        .iter()
        .filter_map(|(_, event)| if let Event::Turn(turn, _) = event { Some(turn.side) } else { None })
        .collect()
}

#[test]
fn angles_are_right_within_a_few_degrees() {
    let mut worst: f64 = 0.0;
    for seed in 1..=8 {
        let story = Setup { seed, ..Setup::default() }.ride(60.0, carving(|_| 60.0));
        let fitted = Event::Fitted { without: [false; PLACES] };
        assert!(story.events.iter().any(|(_, event)| *event == fitted), "примерка не вышла: {:?}", story.events);
        let knee = story.error(|pose| pose.knee(Side::Left), |real| real.knee(0));
        let edge = story.error(|pose| Some(pose.shank(Side::Right)?.forward), |real| real.shank[1]);
        let back = story.error(|pose| pose.back(), |real| real.pelvis);
        println!("{seed}: колено {knee:.1?}, кант {edge:.1?}, спина {back:.1?}");
        worst = worst.max(knee.0).max(edge.0).max(back.0);
    }
    assert!(worst < 6.0, "{worst}");
}

#[test]
fn a_long_arc_does_not_tip_the_horizon() {
    // 5 с на пятках, 1,5 с на носках: акселерометр почти всё время показывает не вниз
    let arcs = |second: f64| {
        let into = second % 6.5;
        let way = if into < 5.0 {
            (into / 5.0 * std::f64::consts::PI).sin()
        } else {
            -((into - 5.0) / 1.5 * std::f64::consts::PI).sin()
        };
        let lean = -45.0 * way;
        Angles {
            shank: [lean; 2],
            thigh: [lean - 50.0; 2],
            pelvis: 0.4 * lean,
            yaw: -(9.81 * (0.85 * lean).to_radians().tan() / 9.0).to_degrees(),
            speed: [0.0, 9.0],
            shake: 0.7,
            ..Angles::default()
        }
    };
    let mut worst = [0.0_f64; 2];
    let mut sum = [0.0_f64; 2];
    let people = 10;
    for seed in 21..21 + people {
        let story = Setup { seed, ..Setup::default() }.ride(60.0, arcs);
        let knee = story.error(|pose| pose.knee(Side::Left), |real| real.knee(0)).0;
        let edge = story.error(|pose| Some(pose.shank(Side::Left)?.forward), |real| real.shank[0]).0;
        for (place, error) in [knee, edge].into_iter().enumerate() {
            worst[place] = worst[place].max(error);
            sum[place] += error * error / people as f64;
        }
    }
    let usual = sum.map(f64::sqrt);
    println!("длинные дуги, колено и кант: обычно {usual:.1?}, хуже всего {worst:.1?}");
    assert!(usual[0] < 4.5 && usual[1] < 4.5 && worst[0] < 9.0 && worst[1] < 8.0);
}

#[test]
fn every_turn_is_found_with_its_side() {
    let story = Setup { lost: 0.05, seed: 3, ..Setup::default() }.ride(40.5, carving(|_| 60.0));
    let sides = sides(&story);
    assert_eq!(sides.len(), 20, "{sides:?}");
    // едет, подогнув колени, голени вперёд на 5°, — а дуги всё равно ровные
    let arcs = |side: Side| -> f32 {
        story
            .events
            .iter()
            .filter_map(|(_, event)| if let Event::Turn(turn, _) = event { Some(turn) } else { None })
            .skip(6)
            .filter(|turn| turn.side == side)
            .map(|turn| turn.seconds())
            .sum()
    };
    let even = arcs(Side::Left) / arcs(Side::Right);
    assert!((0.9..1.1).contains(&even), "пятки к носкам {even}");
    assert!(sides
        .iter()
        .enumerate()
        .all(|(number, side)| *side == if number % 2 == 0 { Side::Left } else { Side::Right }));
}

#[test]
fn the_coach_asks_for_the_chair_and_praises_it() {
    // первые 24 с ноги на пятках прямые, как утром; потом человек сел
    let story =
        Setup { seed: 5, ..Setup::default() }.ride(60.0, carving(|second| if second < 24.0 { 28.0 } else { 58.0 }));
    let said = story.said();
    println!("{said:?}");
    assert_eq!(said[0].1, BOARD[0].ask);
    assert!(said[0].0 < 12.0);
    let praise = said.iter().find(|(_, words)| *words == BOARD[0].praise).expect("не похвалил");
    assert!((28.0..45.0).contains(&praise.0));
}

#[test]
fn a_goofy_rider_has_heels_on_the_other_side() {
    let regular = carving(|_| 60.0);
    let mirrored = move |second| {
        let mut now = regular(second);
        now.yaw = -now.yaw;
        now.speed = [0.0, -9.0];
        now
    };
    let story = Setup { front: Side::Right, seed: 7, ..Setup::default() }.ride(20.5, mirrored);
    assert_eq!(sides(&story)[..4], [Side::Right, Side::Left, Side::Right, Side::Left]);
}

#[test]
fn one_sensor_on_the_belt_still_counts_turns() {
    let story = Setup { places: &[Place::Pelvis], seed: 11, ..Setup::default() }.ride(40.5, carving(|_| 60.0));
    let sides = sides(&story);
    assert!((19..=20).contains(&sides.len()), "{sides:?}");
    assert!(sides.windows(2).all(|pair| pair[0] != pair[1]));
}

/// Один датчик — на доске, между креплениями: приседать незачем, хватит постоять.
#[test]
fn one_sensor_on_the_board_knows_the_edge() {
    for (front, seed) in [(Side::Left, 31), (Side::Right, 32)] {
        let way = if front == Side::Left { 1.0 } else { -1.0 };
        let regular = carving(|_| 60.0);
        let ride = move |second| {
            let mut now = regular(second);
            (now.yaw, now.speed) = (way * now.yaw, [0.0, way * 9.0]);
            now
        };
        let story = Setup { front, places: &[Place::Board], seed, ..Setup::default() }.ride(40.5, ride);
        assert!(story.events.iter().any(|(_, event)| *event == Event::Fitted { without: [false; PLACES] }));
        assert!(story
            .events
            .iter()
            .all(|(_, event)| *event != Event::Say("Хорошо. Теперь три раза присядь, руки вперёд.")));
        let edge = story.error(|pose| Some(pose.lean(Place::Board)?.forward), |real| real.board);
        let run = story.trainer.summary();
        let [heel, toe] = [front, front.other()].map(|side| if side == Side::Left { run.left } else { run.right });
        let most = [heel, toe].map(|arcs| arcs.edge.get().unwrap());
        println!("{front:?}: кант {edge:.1?}, в глубине дуг {most:.0?}, дуг {} и {}", heel.count, toe.count);
        assert!(edge.0 < 5.0 && run.turns() == 20, "{edge:?}, {run:?}");
        assert!((38.0..52.0).contains(&most[0]) && (48.0..64.0).contains(&most[1]), "{most:?}");
    }
}

/// Склон в двадцать градусов, а датчик приклеен мимо носа на двенадцать: наклон доски вниз не должен попасть в кант.
#[test]
fn a_crooked_sensor_on_a_steep_slope_finds_the_nose_itself() {
    let mut worst = 0.0_f64;
    for (front, seed) in [(Side::Left, 41), (Side::Right, 42), (Side::Left, 43), (Side::Left, 44)] {
        let way = if front == Side::Left { 1.0 } else { -1.0 };
        let regular = carving(|_| 60.0);
        let ride = move |second: f64| {
            let mut now = regular(second);
            let down = (second * std::f64::consts::PI / 2.0).sin().abs(); // носом вниз — посреди дуги, поперёк склона — между ними
            (now.yaw, now.speed, now.tip) = (way * now.yaw, [0.0, way * 9.0], -way * 20.0 * down);
            now
        };
        let flaws = Flaws { askew: 12.0, ..Flaws::default() };
        let story = Setup { front, flaws, places: &[Place::Board], seed, ..Setup::default() }.ride(60.0, ride);
        // на сколько кант на носках завышен против канта на пятках, в глубине дуг
        let skew = |from: usize, to: usize| {
            let poses = &story.poses[story.poses.len() * from / 60..story.poses.len() * to / 60];
            let [toe, heel] = [1.0, -1.0].map(|side| {
                let deep = poses.iter().filter(|(_, real)| side * real.board > 30.0);
                let off: Vec<f64> = deep
                    .filter_map(|(pose, real)| Some(f64::from(pose.lean(Place::Board)?.forward) - real.board))
                    .collect();
                off.iter().sum::<f64>() / off.len() as f64
            });
            (toe + heel).abs()
        };
        println!("{front:?}: {:.1}°", skew(20, 60));
        worst = worst.max(skew(20, 60));
    }
    assert!(worst < 4.0, "{worst}"); // без поправки — до шести
}

#[test]
fn the_board_and_the_shins_together_show_angulation() {
    let places = [&LEGS[..], &[Place::Board]].concat();
    let story = Setup { places: &places, seed: 33, ..Setup::default() }.ride(40.0, carving(|_| 60.0));
    let real = |now: &Angles| now.board - (now.shank[0] + now.shank[1]) / 2.0;
    let error = story.error(|pose| pose.angulation(), real);
    let run = story.trainer.summary();
    let told = [run.left, run.right].map(|arcs| arcs.angle.get().unwrap()); // на самом деле — 5 и 6
    println!("ангуляция {error:.1?}, в глубине дуг {told:.1?}");
    assert!(error.0 < 6.0 && (told[0] - 5.0).abs() < 3.0 && (told[1] - 6.0).abs() < 3.0, "{error:?}, {told:?}");
}

#[test]
fn a_run_is_summed_up_when_the_turns_are_over() {
    // десять поворотов: на пятках по 3 с, на носках по 1,2 с — и дальше прямо
    let arcs = |second: f64| {
        let into = second % 4.2;
        let (way, seconds) = if into < 3.0 { (1.0, 3.0) } else { (-1.0, 1.2) };
        let into = if way > 0.0 { into } else { into - 3.0 };
        let lean = if second < 21.0 { -40.0 * way * (into / seconds * std::f64::consts::PI).sin() } else { 0.0 };
        Angles {
            shank: [lean; 2],
            thigh: [lean - 45.0; 2],
            yaw: -(9.81 * (0.85 * lean).to_radians().tan() / 9.0).to_degrees(),
            speed: [0.0, 9.0],
            shake: 0.5,
            ..Angles::default()
        }
    };
    for places in [&LEGS[..], &[Place::Chest]] {
        let story = Setup { places, seed: 17, ..Setup::default() }.ride(36.0, arcs);
        let runs: Vec<_> = story
            .events
            .iter()
            .filter_map(|(_, event)| if let Event::Run(run) = event { Some(*run) } else { None })
            .collect();
        assert_eq!(runs.len(), 1, "{places:?}: {:?}", story.events);
        let (heel, toe) = (runs[0].left, runs[0].right);
        println!("{heel:?} {toe:?} {:?}", story.said());
        assert_eq!((heel.count, toe.count), (5, 5));
        assert!(heel.seconds / 5.0 > 2.0 && toe.seconds / 5.0 < 1.3);
        assert!(story.said().iter().any(|(_, words)| *words == "На носках держи дольше."), "{:?}", story.said());
    }
}

#[test]
fn one_leg_is_enough() {
    let everything = carving(|_| 60.0);
    let story =
        Setup { places: &[Place::LeftThigh, Place::LeftShank], seed: 13, ..Setup::default() }.ride(20.0, everything);
    assert!(story.events.iter().all(|(_, event)| !matches!(event, Event::Gone(_))));
    assert!(sides(&story).len() >= 9);
}
