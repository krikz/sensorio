//! Живая запись приседаний с телефоном в кармане штанов — от стойки до итога.

use sensorio_motion::body::{Place, Side};
use sensorio_motion::coach::Sport;
use sensorio_motion::math::{Quat, Vec3};
use sensorio_motion::trainer::{Event, Trainer};

/// Телефон, в осях которого верх смотрит туда.
fn held(up: Vec3) -> Quat {
    let axis = up.cross(Vec3::UP);
    axis.unit().map_or(Quat::NONE, |unit| Quat::about(unit, axis.norm().atan2(up.z)))
}

#[test]
fn a_half_squat_is_not_counted_and_a_step_is_not_a_squat() {
    let ups: Vec<Vec3> = include_str!("data/pocket.csv")
        .lines()
        .filter_map(|line| line.split_once(','))
        .filter_map(|(x, z)| Some((x.parse::<f32>().ok()? / 100.0, z.parse::<f32>().ok()? / 100.0)))
        .map(|(x, z)| Vec3::new(x, (1.0 - x * x - z * z).sqrt(), z))
        .collect();
    let mut trainer = Trainer::new(Sport::Squat, Side::Left);
    trainer.go(&[]);
    let (mut counts, mut said) = (Vec::new(), Vec::new());
    for step in 0..(ups.len() - 1) * 5 {
        let (at, share) = (step / 5, (step % 5) as f32 / 5.0);
        let up = (ups[at] * (1.0 - share) + ups[at + 1] * share).unit().unwrap();
        let now_us = 8_000_000 + step as i64 * 20_000;
        trainer.moved(Place::RightThigh, now_us, held(up));
        trainer.run(now_us, &mut |event| match event {
            Event::Rep(count, _) => counts.push(count),
            Event::Say(words) => said.push(words),
            _ => {}
        });
    }
    assert_eq!(counts, [1, 2, 3, 4, 5, 6, 7]);
    // схалтурил он на 27 и на 20 градусов: второе — на самой грани, и заметить его тренер не обязан
    assert_eq!(said[0], "Можно приседать.");
    assert!((2..=3).contains(&said.len()) && said[1..].iter().all(|words| *words == "Мелко, не считаю."), "{said:?}");
    let run = trainer.summary();
    assert!(run.by_phone && run.reps == 7, "{run:?}");
}
