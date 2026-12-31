//! Настоящие спуски на доске, профи и опытного любителя: повороты найдены все, а тренер не придирается.
//!
//! Углы и повороты измерены (`data/README.md`), датчики, радио и тряска — в модели.

use sensorio_motion::body::Side;
use sensorio_motion::coach::BOARD;
use sensorio_motion::trainer::Event;
use sensorio_sim::session::{Setup, Story, START_S};
use sensorio_sim::Angles;

struct Slalom {
    front: Side,
    /// Секунда и углы; повороты: сторона, начало и конец.
    rows: Vec<(f64, Angles)>,
    turns: Vec<(Side, f64, f64)>,
}

impl Slalom {
    fn read(text: &str, front: Side) -> Self {
        let mut slalom = Slalom { front, rows: Vec::new(), turns: Vec::new() };
        let numbers = |row: &str| row.split(',').filter_map(|value| value.parse().ok()).collect::<Vec<f64>>();
        for line in text.lines() {
            // на доске передняя нога и сторона поворота на пятках — одно
            let side = if line.starts_with("# пятки") { Some(front) } else { None };
            let side = side.or(line.starts_with("# носки").then(|| front.other()));
            match (side, &numbers(line)[..]) {
                (Some(side), &[from, to]) => slalom.turns.push((side, from, to)),
                (None, &[second, shin, knee, pelvis, chest, yaw, speed]) => {
                    // человек едет боком: к той ноге, что впереди
                    let aside = if front == Side::Left { speed } else { -speed };
                    let now = Angles {
                        shank: [shin; 2],
                        thigh: [shin - knee; 2],
                        pelvis,
                        chest,
                        arm: [30.0; 2],
                        yaw,
                        speed: [0.0, aside],
                        shake: 0.7,
                        ..Angles::default()
                    };
                    slalom.rows.push((second, now));
                }
                _ => {}
            }
        }
        slalom
    }

    fn at(&self, second: f64) -> Angles {
        let after = self.rows.partition_point(|(time, _)| *time <= second).clamp(1, self.rows.len() - 1);
        let ((from, before), (to, next)) = (self.rows[after - 1], self.rows[after]);
        before.towards(next, ((second - from) / (to - from)).clamp(0.0, 1.0))
    }

    fn ride(&self, seed: u64) -> Story {
        let seconds = self.rows[self.rows.len() - 1].0;
        Setup { front: self.front, seed, ..Setup::default() }.ride(seconds, |second| self.at(second))
    }
}

fn check(slalom: &Slalom) {
    for seed in 1..=4 {
        let story = slalom.ride(seed);
        let found: Vec<(Side, f64, f64)> = story
            .events
            .iter()
            .filter_map(|(_, event)| if let Event::Turn(turn, _) = event { Some(turn) } else { None })
            .map(|turn| (turn.side, turn.from_us as f64 / 1e6 - START_S, turn.to_us as f64 / 1e6 - START_S))
            .collect();
        let ends = slalom.rows[slalom.rows.len() - 1].0;
        let missed: Vec<_> = slalom
            .turns
            .iter()
            .filter(|(_, _, to)| *to < ends - 1.0) // на последнем запись обрывается
            .filter(|(side, from, to)| {
                !found.iter().any(|(told, since, till)| {
                    told == side && till.min(*to) - since.max(*from) > 0.6 * (to - from).min(till - since)
                })
            })
            .collect();
        let knee = story.error(|pose| pose.knee(Side::Left), |real| real.knee(0)).0;
        let edge = story.error(|pose| Some(pose.shank(Side::Left)?.forward), |real| real.shank[0]).0;
        let said = story.said();
        println!(
            "{seed}: нашёл {}, пропустил {missed:?}, колено {knee:.1}°, кант {edge:.1}°, сказал {said:?}",
            found.len()
        );
        assert!(missed.is_empty(), "пропустил {missed:?} из {found:?}");
        assert!(found.len() <= slalom.turns.len() + 2, "лишние: {found:?}");
        assert!(knee < 5.0 && edge < 6.0, "колено {knee:.1}°, кант {edge:.1}°");
        let nagging = [BOARD[0].ask, BOARD[2].ask, BOARD[3].ask]; // колени и таз у них в порядке
        assert!(said.iter().all(|(_, words)| !nagging.contains(words)), "{said:?}");
    }
}

#[test]
fn a_world_cup_run_is_all_found_and_not_corrected() {
    check(&Slalom::read(include_str!("data/slalom-pro.csv"), Side::Left));
}

#[test]
fn a_skilled_amateur_is_not_corrected_either() {
    check(&Slalom::read(include_str!("data/slalom-amateur.csv"), Side::Right));
}
