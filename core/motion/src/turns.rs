//! Повороты на склоне и приседания в зале: из одного числа, которое ходит туда-сюда, — отдельные движения.

use crate::body::Side;
use crate::math::Smooth;

/// Поворот.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub side: Side,
    pub from_us: i64,
    pub to_us: i64,
    /// Когда наклон был наибольшим и каким.
    pub apex_us: i64,
    pub most: f32,
}

impl Turn {
    pub fn seconds(&self) -> f32 {
        (self.to_us - self.from_us) as f32 / 1e6
    }
}

/// Что с поворотом сейчас.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Now {
    /// Едет прямо.
    Straight,
    /// В повороте; `deeper` — глубже, чем до сих пор.
    Turning { deeper: bool },
    /// Поворот кончился.
    Done(Turn),
}

/// По чему видно поворот: порог, с которого он начат, и порог, ниже которого кончен; сколько сглаживать и сколько всего
/// должно набраться за поворот (число на секунды): меньше — человек просто качнулся.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    pub enter: f32,
    pub leave: f32,
    pub smooth_s: f32,
    pub whole: f32,
}

/// По наклону голеней, °: доска или лыжа стоит на канте.
pub const BY_EDGE: Sight = Sight { enter: 15.0, leave: 7.0, smooth_s: 0.12, whole: 0.0 };
/// По тому, как поворачивает всё тело, °/с: датчик один, например телефон в кармане. Пологая дуга на тихом ходу — это
/// градусов пятнадцать в секунду, а плечи качаются и быстрее, но далеко не уходят: поворот — от двадцати градусов.
pub const BY_YAW: Sight = Sight { enter: 14.0, leave: 6.0, smooth_s: 0.35, whole: 20.0 };
/// Короче — не поворот, а рывок, с.
const SHORTEST_S: f32 = 0.45;

/// Находит повороты; число влево — с плюсом.
#[derive(Clone, Copy, Debug)]
pub struct Turns {
    sight: Sight,
    smooth: Smooth,
    /// Когда число поднялось над нижним порогом: отсюда и длится поворот, если он состоится.
    rise: Option<(Side, i64)>,
    /// Сколько набралось с тех пор.
    whole: f32,
    going: Option<Turn>,
}

impl Turns {
    pub fn new(sight: Sight) -> Self {
        Turns { sight, smooth: Smooth::default(), rise: None, whole: 0.0, going: None }
    }

    pub fn next(&mut self, at_us: i64, swing: f32, dt: f32) -> Now {
        let swing = self.smooth.next(swing, dt, self.sight.smooth_s);
        let (side, size) = if swing > 0.0 { (Side::Left, swing) } else { (Side::Right, -swing) };
        let entered = size > self.sight.enter;
        let gathered = self.whole;
        let rise = self.rise.filter(|(rising, _)| *rising == side && size >= self.sight.leave);
        self.whole = if rise.is_some() { gathered + size * dt } else { 0.0 };
        self.rise = rise.or((size >= self.sight.leave).then_some((side, at_us)));
        let from_us = self.rise.map_or(at_us, |(_, since)| since);
        let begun = Turn { side, from_us, to_us: at_us, apex_us: at_us, most: size };
        match &mut self.going {
            None if entered => {
                self.going = Some(begun);
                Now::Turning { deeper: true }
            }
            None => Now::Straight,
            Some(turn) if turn.side != side || size < self.sight.leave => {
                let done = Turn { to_us: at_us, ..*turn };
                self.going = entered.then_some(begun);
                if done.seconds() >= SHORTEST_S && gathered >= self.sight.whole {
                    Now::Done(done)
                } else if entered {
                    Now::Turning { deeper: true }
                } else {
                    Now::Straight
                }
            }
            Some(turn) => {
                let deeper = turn.side == side && size > turn.most;
                if deeper {
                    (turn.most, turn.apex_us) = (size, at_us);
                }
                Now::Turning { deeper }
            }
        }
    }
}

/// Приседания: сгиб дошёл до низа и вернулся.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reps {
    deepest: f32,
    down: bool,
}

/// Присел — и встал, °.
const DOWN: f32 = 45.0;
const RISEN: f32 = 20.0;

impl Reps {
    /// `bend` — сгиб колена. Кончилось приседание — его глубина; `deeper` — ниже, чем до сих пор в этом.
    pub fn next(&mut self, bend: f32) -> (Option<f32>, bool) {
        if self.down && bend < RISEN {
            let depth = self.deepest;
            *self = Reps::default();
            return (Some(depth), false);
        }
        self.down |= bend > DOWN;
        let deeper = bend > self.deepest;
        self.deepest = self.deepest.max(bend);
        (None, deeper && self.down)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.02;

    fn ride(sight: Sight, swing: impl Fn(f32) -> f32, seconds: f32) -> ([Option<Turn>; 32], usize) {
        let (mut turns, mut found, mut count) = (Turns::new(sight), [None; 32], 0);
        for step in 0..(seconds / DT) as i64 {
            if let Now::Done(turn) = turns.next(step * 20_000, swing(step as f32 * DT), DT) {
                found[count] = Some(turn);
                count += 1;
            }
        }
        (found, count)
    }

    #[test]
    fn linked_turns_go_left_and_right() {
        // дуга 2 с, наклон 45°, дрожь доски 4° с частотой 9 Гц
        let (found, count) =
            ride(BY_EDGE, |t| 45.0 * libm::sinf(t * core::f32::consts::PI / 2.0) + 4.0 * libm::sinf(t * 56.5), 16.5);
        assert_eq!(count, 8);
        for (number, turn) in found.iter().flatten().enumerate() {
            assert_eq!(turn.side, if number % 2 == 0 { Side::Left } else { Side::Right });
            assert!((turn.seconds() - 1.8).abs() < 0.25, "{turn:?}");
            assert!((turn.apex_us as f32 / 1e6 - (number as f32 * 2.0 + 1.0)).abs() < 0.3, "{turn:?}");
        }
    }

    #[test]
    fn a_straight_run_has_no_turns() {
        assert_eq!(ride(BY_EDGE, |t| 9.0 * libm::sinf(t * 3.0), 20.0).1, 0);
        assert_eq!(ride(BY_YAW, |t| 60.0 * libm::sinf(t * 40.0), 20.0).1, 0); // тряска
        assert_eq!(ride(BY_YAW, |t| 30.0 * libm::sinf(t * 5.0), 20.0).1, 0); // плечи качаются по 12°
    }

    #[test]
    fn a_gentle_arc_is_still_a_turn() {
        assert_eq!(ride(BY_YAW, |t| 18.0 * libm::sinf(t * core::f32::consts::PI / 3.0), 18.5).1, 6);
    }

    #[test]
    fn a_jerk_is_not_a_turn() {
        assert_eq!(ride(BY_EDGE, |t| if (1.0..1.2).contains(&t) { 40.0 } else { 0.0 }, 4.0).1, 0);
    }

    #[test]
    fn squats_are_counted_when_the_person_stands_up() {
        let (mut reps, mut depths, mut count) = (Reps::default(), [0.0; 8], 0);
        for step in 0..1000 {
            let bend = 50.0 - 50.0 * libm::cosf(step as f32 * DT * core::f32::consts::TAU / 4.0);
            if let (Some(depth), _) = reps.next(bend) {
                depths[count] = depth;
                count += 1;
            }
        }
        assert_eq!(count, 5);
        assert!(depths[..5].iter().all(|depth| (depth - 100.0).abs() < 1.0));
    }
}
