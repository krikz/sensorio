//! Повороты на склоне и приседания в зале: из одного числа, которое ходит туда-сюда, — отдельные движения.

use crate::body::Side;
use crate::kind::Kind;
use crate::math::{Smooth, Vec3};

/// Поворот.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub side: Side,
    pub from_us: i64,
    pub to_us: i64,
    /// Когда наклон был наибольшим и каким.
    pub apex_us: i64,
    pub most: f32,
    /// Насколько трясло посреди поворота и на входе в него, g: [`crate::rough`].
    pub rough: Option<f32>,
    pub entry: Option<f32>,
    /// Куда и насколько телефон клонился, пока тело поворачивало, °, в его осях: [`crate::sway`].
    pub tilt: Vec3,
    /// Каким он вышел: вела доска или скользила, вставал человек на смене канта или приседал.
    pub kind: Kind,
    /// Вышло ли то, что человек оттачивает. Не выбирал или судить не по чему — пусто.
    pub good: Option<bool>,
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
    /// Ослаб и за столько секунд вернулся в ту же сторону — это тот же поворот.
    pub again_s: f32,
    /// Короче — не поворот, а рывок или шаг, с.
    pub least_s: f32,
}

/// По наклону голеней, °: доска или лыжа стоит на канте.
pub const BY_EDGE: Sight = Sight { enter: 15.0, leave: 7.0, smooth_s: 0.12, whole: 0.0, again_s: 0.0, least_s: 0.45 };
/// По всему телу: датчик один, например телефон в кармане, и точно известно, что человек едет ([`crate::snow`]). Число — поворот, °/с,
/// и наклон в него, °, взятый [`LEAN`] раза: короткими дугами на пологом таз поворачивает градусов на пятнадцать в секунду, а заваливается
/// на все тридцать. Числа — по двум живым спускам на доске, 115 и 300 дуг, и записям 105 чужих, `phone/tools/slopes.py`.
pub const BY_BODY: Sight = Sight { enter: 10.0, leave: 4.0, smooth_s: 0.5, whole: 8.0, again_s: 1.0, least_s: 0.6 };
/// То же, когда едет он или идёт — неизвестно: плечи на ходу качаются и быстрее, но далеко не уходят. Поворот — от
/// пятнадцати градусов.
pub const BY_BODY_BLIND: Sight =
    Sight { enter: 14.0, leave: 6.0, smooth_s: 0.45, whole: 15.0, again_s: 1.0, least_s: 0.45 };
/// Сколько стоит наклон против поворота, 1/с.
pub const LEAN: f32 = 1.5;

/// Находит повороты; число влево — с плюсом.
#[derive(Clone, Copy, Debug)]
pub struct Turns {
    sight: Sight,
    smooth: Smooth,
    /// Когда число поднялось над нижним порогом: отсюда и длится поворот, если он состоится.
    rise: Option<(Side, i64)>,
    /// Сколько набралось с тех пор.
    whole: f32,
    /// Нынешний поворот и сколько набралось за него.
    going: Option<(Turn, f32)>,
}

impl Turns {
    pub fn new(sight: Sight) -> Self {
        Turns { sight, smooth: Smooth::default(), rise: None, whole: 0.0, going: None }
    }

    pub fn next(&mut self, at_us: i64, swing: f32, dt: f32) -> Now {
        let swing = self.smooth.next(swing, dt, self.sight.smooth_s);
        let (side, size) = if swing > 0.0 { (Side::Left, swing) } else { (Side::Right, -swing) };
        let (entered, lasts) = (size > self.sight.enter, size >= self.sight.leave);
        let rise = self.rise.filter(|(rising, _)| *rising == side && lasts);
        self.whole = if rise.is_some() { self.whole + size * dt } else { 0.0 };
        self.rise = rise.or(lasts.then_some((side, at_us)));
        let from_us = self.rise.map_or(at_us, |(_, since)| since);
        let begun = (
            Turn {
                side,
                from_us,
                to_us: at_us,
                apex_us: at_us,
                most: size,
                rough: None,
                entry: None,
                tilt: Vec3::default(),
                kind: Kind::default(),
                good: None,
            },
            self.whole,
        );
        let Some((turn, whole)) = &mut self.going else {
            if entered {
                self.going = Some(begun);
                return Now::Turning { deeper: true };
            }
            return Now::Straight;
        };
        if turn.side == side && lasts {
            turn.to_us = at_us;
            *whole += size * dt;
            let deeper = size > turn.most;
            if deeper {
                (turn.most, turn.apex_us) = (size, at_us);
            }
            return Now::Turning { deeper };
        }
        // ослаб; потянет ли дальше в ту же сторону, видно не сразу
        let other = turn.side != side && lasts;
        if !other && ((at_us - turn.to_us) as f32) < self.sight.again_s * 1e6 {
            return Now::Turning { deeper: false };
        }
        let (done, gathered) = (*turn, *whole);
        self.going = entered.then_some(begun);
        if done.seconds() >= self.sight.least_s && gathered >= self.sight.whole {
            Now::Done(done)
        } else if entered {
            Now::Turning { deeper: true }
        } else {
            Now::Straight
        }
    }
}

/// По чему видно приседание.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dip {
    /// Присел — больше этого, °.
    pub down: f32,
    /// Начал приседать и раздумал — больше этого. Мельче нарочно не приседают: человек просто переступил.
    pub half: f32,
    /// Встал — меньше этого.
    pub risen: f32,
    /// Быстрее не приседают, мкс.
    pub least_us: i64,
}

/// Короче этого — шаг, мкс: бедро и колено ходят в нём так же далеко.
const STEP_US: i64 = 650_000;

/// По сгибу колена.
pub const BY_KNEE: Dip = Dip { down: 45.0, half: 31.5, risen: 20.0, least_us: STEP_US };
/// По наклону бедра. Телефон в кармане штанов повторяет бедро не целиком: в первой живой записи присед — это 38–47°.
pub const BY_THIGH: Dip = Dip { down: 25.0, half: 17.5, risen: 12.0, least_us: STEP_US };
/// По бедру, которое видит камера, — целиком, а не через карман. На ходу оно наклоняется до 35°, не дальше, и частым приседаниям, раз
/// в секунду, можно верить. Короче — это один кадр, на котором камера ошиблась.
pub const BY_EYE: Dip = Dip { down: 45.0, half: 35.0, risen: 20.0, least_us: 450_000 };
/// Встал — это и когда от глубины осталась такая доля: телефон в кармане за подход съезжает.
const RISEN_SHARE: f32 = 0.4;

/// Приседания: ушёл вниз и вернулся.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reps {
    /// С какого времени человек не стоит и как низко уже был.
    since_us: Option<i64>,
    deepest: f32,
}

/// Человек опустился и встал.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rep {
    /// Присел; самое большее, °.
    Full(f32),
    /// Начал приседать и раздумал.
    Half(f32),
}

impl Reps {
    /// `bend` — сгиб колена или наклон бедра. Кончилось приседание — какое; `deeper` — ниже, чем до сих пор в этом.
    pub fn next(&mut self, at_us: i64, bend: f32, dip: Dip) -> (Option<Rep>, bool) {
        if bend < dip.risen.max(self.deepest * RISEN_SHARE) {
            let Reps { since_us, deepest } = core::mem::take(self);
            let slow = since_us.is_some_and(|since_us| at_us - since_us >= dip.least_us);
            let rep = if deepest > dip.down { Rep::Full(deepest) } else { Rep::Half(deepest) };
            return ((slow && deepest > dip.half).then_some(rep), false);
        }
        self.since_us.get_or_insert(at_us);
        let deeper = bend > self.deepest;
        self.deepest = self.deepest.max(bend);
        (None, deeper && bend > dip.down)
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
        assert_eq!(ride(BY_BODY, |t| 60.0 * libm::sinf(t * 40.0), 20.0).1, 0); // тряска
        let shoulders = |t: f32, wide: f32| wide * (t / 4.0).min(1.0) * libm::sinf(t * 5.0);
        assert_eq!(ride(BY_BODY, |t| shoulders(t, 30.0), 20.0).1, 0); // плечи качаются по 12°
        assert_eq!(ride(BY_BODY_BLIND, |t| shoulders(t, 60.0), 20.0).1, 0); // и по 24°, если идёт
    }

    #[test]
    fn a_gentle_arc_is_still_a_turn() {
        for sight in [BY_BODY, BY_BODY_BLIND] {
            assert_eq!(ride(sight, |t| 18.0 * libm::sinf(t * core::f32::consts::PI / 3.0), 19.2).1, 6);
        }
    }

    #[test]
    fn quick_little_turns_are_turns_too() {
        // курс ходит на 16° туда-сюда, дуга 1,25 с
        let yaw = |t: f32| 20.0 * libm::sinf(t * core::f32::consts::PI / 1.25);
        assert!(ride(BY_BODY, yaw, 25.2).1 >= 19);
        assert_eq!(ride(BY_BODY_BLIND, yaw, 25.2).1, 0);
    }

    #[test]
    fn a_turn_that_faded_and_went_on_is_one() {
        // плугом: дуга в четыре с половиной секунды, посередине отпустил на полсекунды
        let arc = |t: f32| match t {
            _ if t > 4.5 => -30.0,
            _ if (2.0..2.5).contains(&t) => 0.0,
            _ => 30.0,
        };
        let (found, count) = ride(BY_BODY, arc, 6.0);
        assert_eq!(count, 1);
        assert!((found[0].unwrap().seconds() - 4.6).abs() < 0.3, "{found:?}");
    }

    #[test]
    fn a_jerk_is_not_a_turn() {
        assert_eq!(ride(BY_EDGE, |t| if (1.0..1.2).contains(&t) { 40.0 } else { 0.0 }, 4.0).1, 0);
    }

    /// Приседания и их глубина; `bend` — сгиб в каждую секунду.
    fn squat(dip: Dip, bend: impl Fn(f32) -> f32, seconds: f32) -> ([f32; 64], usize) {
        let (mut reps, mut depths, mut count) = (Reps::default(), [0.0; 64], 0);
        for step in 0..(seconds / DT) as i64 {
            if let (Some(Rep::Full(depth)), _) = reps.next(step * 20_000, bend(step as f32 * DT), dip) {
                depths[count] = depth;
                count += 1;
            }
        }
        (depths, count)
    }

    #[test]
    fn squats_are_counted_when_the_person_stands_up() {
        let (depths, count) = squat(BY_KNEE, |t| 50.0 - 50.0 * libm::cosf(t * core::f32::consts::TAU / 4.0), 20.0);
        assert_eq!(count, 5);
        assert!(depths[..5].iter().all(|depth| (depth - 100.0).abs() < 1.0));
    }

    /// Живая запись: телефон в кармане штанов, шесть приседаний; наклон от стойки десять раз в секунду, °.
    const POCKET: [u8; 183] = [
        0, 0, 0, 1, 5, 8, 11, 14, 16, 18, 21, 25, 30, 35, 37, 36, 32, 27, 22, 17, 12, 7, 3, 2, 3, 3, 3, 2, 2, 3, 7, 8,
        9, 11, 13, 18, 22, 28, 37, 43, 45, 42, 36, 31, 26, 20, 15, 10, 7, 6, 8, 8, 8, 8, 8, 8, 8, 7, 6, 5, 3, 2, 8, 12,
        17, 21, 26, 31, 36, 40, 43, 43, 38, 33, 26, 22, 16, 12, 8, 4, 2, 2, 2, 2, 2, 3, 4, 6, 7, 10, 13, 16, 19, 23,
        27, 32, 38, 43, 45, 44, 38, 32, 26, 21, 16, 12, 7, 3, 1, 2, 2, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 15, 17, 19,
        22, 26, 31, 36, 41, 45, 45, 41, 36, 30, 25, 21, 16, 12, 8, 5, 4, 4, 4, 5, 5, 5, 6, 6, 7, 8, 9, 11, 13, 16, 20,
        24, 30, 35, 41, 45, 46, 42, 36, 30, 25, 18, 13, 8, 4, 3, 3, 3, 4, 4, 5, 5, 5, 4, 3, 3, 3, 5,
    ];

    #[test]
    fn six_real_squats_with_a_phone_in_the_pocket() {
        let curve = |t: f32| {
            let (at, share) = ((t * 10.0) as usize, (t * 10.0).fract());
            f32::from(POCKET[at]) * (1.0 - share) + f32::from(POCKET[at + 1]) * share
        };
        let (depths, count) = squat(BY_THIGH, curve, 18.0);
        assert_eq!(count, 6, "{:?}", &depths[..count]);
        assert!(depths[..6].iter().all(|depth| (36.0..48.0).contains(depth)), "{:?}", &depths[..6]);
    }

    #[test]
    fn walking_is_not_squatting() {
        // шаг в секунду: бедро ходит от -10 до 30°, а колено в переносе сгибается до 60
        let thigh = |t: f32| (10.0 + 20.0 * libm::sinf(t * core::f32::consts::TAU)).abs();
        assert_eq!(squat(BY_THIGH, thigh, 30.0).1, 0);
        let knee = |t: f32| 5.0 + 55.0 * libm::expf(-((t % 1.1 - 0.7) / 0.13) * ((t % 1.1 - 0.7) / 0.13));
        assert_eq!(squat(BY_KNEE, knee, 30.0).1, 0);
    }

    #[test]
    fn a_phone_that_slipped_in_the_pocket_still_counts() {
        // телефон съехал: стоя он уже показывает 15°, и до двенадцати не возвращается
        let (_, count) = squat(BY_THIGH, |t| 32.5 - 17.5 * libm::cosf(t * core::f32::consts::TAU / 3.0), 18.1);
        assert_eq!(count, 6);
    }
}
