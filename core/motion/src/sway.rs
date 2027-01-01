//! Насколько человек завалился в поворот — по одному датчику, который лежит в кармане как попало.
//!
//! В короткой дуге плечи и таз смотрят вниз по склону и почти не поворачивают, зато тело ходит с канта на кант градусов на тридцать. Куда
//! при этом наклоняется телефон, не узнать заранее, — но это та сторона, чей наклон ходит вместе с поворотом.

use crate::math::{degrees, Smooth, Vec3};

/// Обычное положение — среднее за столько секунд: от него и наклон.
const USUAL_S: f32 = 6.0;
/// Что ходит вместе с поворотом, помним столько секунд.
const TOGETHER_S: f32 = 15.0;
/// За первые секунды вместе ходит что угодно: верим до конца только после стольких.
const SURE_S: f32 = 8.0;
/// Доска плоская, когда поворот переходит из одной стороны в другую: поворот и наклон сглажены на столько секунд, и каждый раз новому
/// нулю верим на такую долю.
const SLOW_S: f32 = 0.1;
const FLAT_SHARE: f32 = 0.1;

#[derive(Clone, Copy, Debug, Default)]
pub struct Sway {
    /// Куда в осях датчика обычно смотрит верх.
    usual: Option<Vec3>,
    /// Наклон, помноженный на поворот, и размах того и другого; за сколько последних секунд.
    together: Vec3,
    leans: f32,
    turns: f32,
    lately_s: f32,
    /// Наклон на плоской доске, °: человек заваливается в две стороны неодинаково, и обычное положение — не посередине.
    flat: f32,
    left: bool,
    slow: [Smooth; 2],
    /// Нынешний поворот, влево и вправо: наклон, помноженный на поворот, и сколько повернул.
    arcs: [(Vec3, f32); 2],
}

/// Как тело качается.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wobble {
    /// Наклон в ту сторону, куда поворачивают, °: влево — плюс. От обычного положения.
    pub into: f32,
    /// То же от плоской доски.
    pub over: f32,
    /// Насколько ровно он ходит вместе с поворотом: 1 — в точности, 0 — сам по себе.
    pub sure: f32,
    /// Размах качания вообще, в любую сторону, °.
    pub wide: f32,
    /// Наклон вдоль пути, поперёк завала, °: к носу — плюс. От обычного положения.
    pub along: f32,
}

impl Sway {
    /// Верх в осях датчика и поворот вокруг отвеса, °/с.
    pub fn next(&mut self, up: Vec3, yaw: f32, dt: f32) -> Wobble {
        let usual = self.usual.map_or(up, |usual| usual + (up - usual) * (dt / (USUAL_S + dt)));
        self.usual = Some(usual);
        let Some(usual) = usual.unit() else { return Wobble::default() };
        let lean = (up - usual * up.dot(usual)) * degrees(1.0);
        let arc = &mut self.arcs[usize::from(yaw < 0.0)];
        *arc = (arc.0 + lean * (yaw * dt), arc.1 + yaw.abs() * dt);
        let share = dt / (self.lately_s + dt);
        self.lately_s = (self.lately_s + dt).min(TOGETHER_S);
        self.together = self.together + (lean * yaw - self.together) * share;
        self.leans += (lean.dot(lean) - self.leans) * share;
        self.turns += (yaw * yaw - self.turns) * share;
        let (size, most) = (self.together.norm(), libm::sqrtf(self.leans * self.turns));
        let wide = libm::sqrtf(self.leans);
        if most < 1e-3 || size < 1e-6 {
            return Wobble { wide, ..Wobble::default() };
        }
        let sure = size / most * (self.lately_s / SURE_S).min(1.0);
        let into = lean.dot(self.together) / size;
        let along = lean.dot(self.together.cross(usual)) / size;
        let [slow_lean, slow_yaw] = &mut self.slow;
        let (flat, left) = (slow_lean.next(into, dt, SLOW_S), slow_yaw.next(yaw, dt, SLOW_S) > 0.0);
        if left != self.left {
            self.flat += FLAT_SHARE * (flat - self.flat);
        }
        self.left = left;
        Wobble { into, over: into - self.flat, sure, wide, along }
    }

    /// Поворот кончился или его не было: куда и насколько телефон клонился, пока тело поворачивало, °, — влево и вправо. Дальше — с нуля.
    pub fn arcs(&mut self) -> [Vec3; 2] {
        core::mem::take(&mut self.arcs).map(|(lean, turned)| lean * (1.0 / turned.max(1e-3)))
    }

    /// Куда клонится телефон, когда тело заваливается в поворот.
    pub fn axis(&self) -> Option<Vec3> {
        self.together.unit()
    }

    /// Человек не едет: как он наклоняется сейчас, на ходу не пригодится.
    pub fn forget(&mut self) {
        *self = Sway { usual: self.usual, ..Sway::default() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{radians, Quat};

    /// Наибольший завал влево и вправо за последние 20 с из 60 и насколько ему верить: тело ложится на `lean.0`° влево и на `lean.1`° вправо, а
    /// курс ходит со скоростью `yaw`, отстав на `late` секунд.
    fn swayed(lean: (f32, f32), yaw: f32, late: f32, pocket: Quat) -> (f32, f32, f32) {
        let (mut sway, mut most, mut least, mut trust) = (Sway::default(), 0.0_f32, 0.0_f32, 0.0);
        for step in 0..3000 {
            let phase = |second: f32| libm::sinf(second * core::f32::consts::TAU / 2.6);
            let second = step as f32 * 0.02;
            let now = phase(second);
            let body = Quat::about(Vec3::new(1.0, 0.0, 0.0), radians(if now > 0.0 { lean.0 } else { lean.1 } * now));
            let seen = sway.next((body * pocket).up(), yaw * phase(second - late), 0.02);
            if step > 2000 {
                (most, least, trust) = (most.max(seen.over), least.min(seen.over), seen.sure);
            }
        }
        (most, least, trust)
    }

    #[test]
    fn the_lean_is_seen_however_the_phone_lies() {
        for pocket in [
            Quat::NONE,
            Quat::about(Vec3::new(0.0, 1.0, 0.0), radians(80.0)),
            Quat::about(Vec3::new(0.6, 0.0, 0.8), radians(130.0)),
        ] {
            let (left, right, sure) = swayed((25.0, 25.0), 15.0, 0.0, pocket);
            assert!((left - 25.0).abs() < 3.0 && (right + 25.0).abs() < 3.0, "{left} {right}");
            assert!(sure > 0.9, "{sure}");
        }
    }

    #[test]
    fn a_shy_side_is_told_from_a_bold_one() {
        // на пятках лежит, на носках только присматривается: обычное положение уезжает к пяткам, и без плоской доски вышло бы 30 и 20
        let (left, right, _) = swayed((40.0, 10.0), 25.0, 0.1, Quat::NONE);
        assert!(left > 32.0 && right > -15.0, "{left} {right}");
    }

    #[test]
    fn a_tip_to_the_nose_is_told_from_the_lean() {
        // едет вперёд, по x: заваливается влево и вправо на 25° и за каждую дугу раз подаётся к носу и к хвосту на 6°
        for pocket in [Quat::NONE, Quat::about(Vec3::new(0.6, 0.0, 0.8), radians(130.0))] {
            let (mut sway, mut off) = (Sway::default(), 0.0_f32);
            for step in 0..3000 {
                let phase = step as f32 * 0.02 * core::f32::consts::TAU / 2.6;
                let lean = Quat::about(Vec3::new(-1.0, 0.0, 0.0), radians(25.0 * libm::sinf(phase)));
                let tip = 6.0 * libm::sinf(2.0 * phase);
                let body = lean * Quat::about(Vec3::new(0.0, 1.0, 0.0), radians(tip));
                let seen = sway.next((body * pocket).up(), 40.0 * libm::sinf(phase), 0.02);
                if step > 2000 {
                    off = off.max((seen.along - tip).abs());
                }
            }
            assert!(off < 2.0, "{off}");
        }
    }

    #[test]
    fn a_body_that_only_turns_does_not_lean() {
        let (left, right, _) = swayed((0.0, 0.0), 60.0, 0.0, Quat::NONE);
        assert!(left < 0.5 && right > -0.5, "{left} {right}");
    }

    #[test]
    fn a_lean_that_goes_its_own_way_is_not_believed() {
        // качается вперёд-назад на четверть периода позже поворота: шаг, а не дуга
        assert!(swayed((20.0, 20.0), 30.0, 0.65, Quat::NONE).2 < 0.2);
    }
}
