//! Куда человек давит на доску — по одному датчику на теле, телефону в кармане. Грубо: см. ниже.
//!
//! Акселерометр на теле меряет не вес, а силу опоры: доска давит на ноги, и эта сила идёт от точки давления к центру тяжести. Стоит ровно
//! над стойкой — сила идёт вдоль тела; отходит от тела к носкам — давит он на пятки, и наоборот. Смещение точки давления — высота центра
//! тяжести, помноженная на тангенс этого угла, в обратную сторону.
//!
//! Наклон тела от отвеса (`sway.rs`) для этого не годится: в дуге тело ложится вместе с доской на кант, на ±30°, а давит человек всё равно
//! на кант, а не в шестидесяти сантиметрах сбоку.
//!
//! Где у датчика пятки, а где нос, заранее не знаем — телефон лежит в кармане как попало. Поперёк доски — куда тянет в повороте, то есть
//! горизонтальная сила относительно настоящего отвеса: у стоящего левой ногой вперёд поворот влево — на пятках, у гуфи — на носках. Нос —
//! поперёк этого и тела. Ось тела здесь — обычное положение датчика за несколько секунд.
//!
//! **Насколько верить.** Датчик в кармане — на тазе или бедре, а таз на пяточной и носочной дуге стоит по-разному: перемена позы видна
//! здесь как перемена давления. Точно — с датчиком на доске и на голени: там, где центр тяжести над доской, знает цепочка костей.

use crate::body::Side;
use crate::math::Vec3;

/// Высота центра тяжести над доской по умолчанию, м: человек ростом 180 см в стойке.
pub const HEIGHT_M: f32 = 0.95;
/// Сила опоры сглажена на столько секунд: быстрее — дребезг доски, а не человек.
const QUICK_S: f32 = 0.35;
/// Обычное положение тела — среднее за столько секунд.
const USUAL_S: f32 = 6.0;
/// Куда тянет вместе с поворотом, помним столько секунд.
const TOGETHER_S: f32 = 15.0;
/// Так мало поворачивал, что сторону пяток ещё не узнать.
const TURNED: f32 = 1e-4;

/// Куда давит, от центра стойки, м: к пяткам и к носу — плюс.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    pub across: f32,
    pub along: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Balance {
    height_m: f32,
    /// Левая нога впереди: поворот влево — на пятках.
    regular: bool,
    force: Option<Vec3>,
    usual: Option<Vec3>,
    together: Vec3,
}

fn towards(from: Vec3, to: Vec3, dt: f32, tau: f32) -> Vec3 {
    from + (to - from) * (dt / (tau + dt))
}

/// Часть `v`, поперечная `axis` (единичной).
fn across(v: Vec3, axis: Vec3) -> Vec3 {
    v - axis * v.dot(axis)
}

impl Balance {
    pub fn new(front: Side, height_m: f32) -> Self {
        Balance { height_m, regular: front == Side::Left, force: None, usual: None, together: Vec3::default() }
    }

    /// Отсчёт датчика в его осях: где настоящий верх (из слияния датчиков), гироскоп, рад/с, и акселерометр, любые единицы. Куда давит —
    /// как только известно, где пятки.
    pub fn next(&mut self, up: Vec3, gyro: Vec3, accel: Vec3, dt: f32) -> Option<Spot> {
        let force = self
            .force
            .map_or(accel.unit()?, |force| towards(force, accel.unit().unwrap_or(force), dt, QUICK_S))
            .unit()?;
        self.force = Some(force);
        let usual = self.usual.map_or(force, |usual| towards(usual, force, dt, USUAL_S)).unit()?;
        self.usual = Some(usual);
        let pulled = across(force, up) * gyro.dot(up);
        self.together = towards(self.together, pulled, dt, TOGETHER_S);
        let side = across(self.together, usual);
        let turned = side.unit().filter(|_| side.norm() > TURNED)?;
        let heels = if self.regular { turned } else { -turned };
        let off = across(force, usual);
        let metres = |sine: f32| -self.height_m * sine / libm::sqrtf((1.0 - sine * sine).max(1e-6));
        Some(Spot { across: metres(off.dot(heels)), along: metres(off.dot(turned.cross(usual))) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{radians, Quat};

    /// Змейка, дуга в две секунды. Доска вдоль X, пятки у стоящего левой ногой вперёд — по +Y, влево от пути. В повороте тело ложится
    /// внутрь на 25°, сила опоры — на `lean`° дальше него; тело наклонено к хвосту от силы на `tail`°, в такт с поворотом. Куда давит
    /// в такт с дугой влево, м: к пяткам и к носу (проекция на саму дугу — сглаживание сдвигает пик на треть секунды).
    fn ride(front: Side, lean: f32, tail: f32) -> (f32, f32) {
        let mut balance = Balance::new(front, 1.0);
        let (mut heels, mut nose, mut size) = (0.0_f32, 0.0_f32, 0.0_f32);
        for step in 0..4000 {
            let left = libm::sinf(step as f32 * 0.01 * core::f32::consts::PI);
            let inside = |degrees: f32| Quat::about(Vec3::new(1.0, 0.0, 0.0), -radians(degrees) * left);
            let body = inside(25.0) * Quat::about(Vec3::new(0.0, 1.0, 0.0), -radians(tail) * left);
            let force = inside(25.0 + lean).turn(Vec3::UP) * 9.8;
            let back = body.back();
            let spot = balance.next(back.turn(Vec3::UP), back.turn(Vec3::UP * (1.5 * left)), back.turn(force), 0.01);
            if let Some(spot) = spot.filter(|_| step >= 3000) {
                let toward_heels = if front == Side::Left { 1.0 } else { -1.0 };
                (heels, nose, size) =
                    (heels + spot.across * toward_heels * left, nose + spot.along * left, size + left * left);
            }
        }
        (heels / size, nose / size)
    }

    #[test]
    fn a_rider_in_balance_presses_the_middle() {
        let (heels, nose) = ride(Side::Left, 0.0, 0.0);
        assert!(heels.abs() < 0.01 && nose.abs() < 0.01, "{heels} {nose}");
    }

    #[test]
    fn leaning_in_too_little_is_pressing_the_outer_edge_for_both_stances() {
        for front in [Side::Left, Side::Right] {
            let (heels, nose) = ride(front, 8.0, 0.0);
            assert!(heels < -0.05, "{front:?}: к пяткам {heels}");
            assert!(nose.abs() < 0.02, "{front:?}: к носу {nose}");
        }
    }

    #[test]
    fn sitting_back_in_every_turn_is_not_taken_for_the_edge() {
        let (heels, nose) = ride(Side::Left, 0.0, 6.0);
        assert!(heels.abs() < 0.02 && nose < -0.03, "{heels} {nose}");
    }

    #[test]
    fn standing_still_knows_nothing() {
        let mut balance = Balance::new(Side::Left, HEIGHT_M);
        assert!((0..500).all(|_| balance.next(Vec3::UP, Vec3::default(), Vec3::new(0.0, 0.0, 9.8), 0.01).is_none()));
    }
}
