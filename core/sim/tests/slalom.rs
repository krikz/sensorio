//! Настоящие спуски на доске, профи и опытного любителя: повороты найдены все, а тренер не придирается.
//!
//! Углы и повороты измерены (`data/README.md`), датчики, радио и тряска — в модели.

use sensorio_motion::body::Side;
use sensorio_motion::coach::BOARD;
use sensorio_motion::trainer::Event;
use sensorio_sim::session::START_S;
use sensorio_sim::slalom::Slalom;

fn check(slalom: &Slalom) {
    for seed in 1..=4 {
        let story = slalom.ride(seed);
        let found: Vec<(Side, f64, f64)> = story
            .events
            .iter()
            .filter_map(|(_, event)| if let Event::Turn(turn, _) = event { Some(turn) } else { None })
            .map(|turn| (turn.side, turn.from_us as f64 / 1e6 - START_S, turn.to_us as f64 / 1e6 - START_S))
            .collect();
        let ends = slalom.seconds();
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
    check(&Slalom::pro());
}

#[test]
fn a_skilled_amateur_is_not_corrected_either() {
    check(&Slalom::amateur());
}
