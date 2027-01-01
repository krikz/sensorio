//! Едет ли человек вниз — по барометру телефона. Тело поворачивает и в кафе, и на подъёме, а спуск — это спуск.

use crate::math::Smooth;

/// Высоты помним раз в секунду, столько секунд. Спутники и сами говорят раз в секунду, но на волос чаще или реже.
const KEPT: usize = 10;
const EVERY_US: i64 = 900_000;
/// На самой пологой трассе и тихом ходу человек за это время теряет хотя бы столько, м; в помещении барометр гуляет меньше.
const LEAST_M: f32 = 0.8;
/// Сглаживаем на столько секунд: от двери и от ветра давление дёргается.
const EASE_S: f32 = 1.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Height {
    kept: [f32; KEPT],
    count: usize,
    kept_us: i64,
    heard_us: i64,
    smooth: Smooth,
    now: f32,
    first: Option<f32>,
    /// Показания хоть раз менялись: барометр, который твердит одно и то же, — не барометр.
    alive: bool,
}

impl Height {
    pub fn next(&mut self, at_us: i64, metres: f32) {
        let dt = if self.first.is_some() { (at_us - self.heard_us) as f32 / 1e6 } else { 0.0 };
        self.alive |= *self.first.get_or_insert(metres) != metres;
        self.now = self.smooth.next(metres, dt, EASE_S);
        self.heard_us = at_us;
        if self.count == 0 || at_us - self.kept_us >= EVERY_US {
            self.kept[self.count % KEPT] = self.now;
            (self.count, self.kept_us) = (self.count + 1, at_us);
        }
    }

    /// Высота сейчас, м: от чего считать — всё равно, важна разница. Барометра нет — `None`.
    pub fn now(&self) -> Option<f32> {
        self.alive.then_some(self.now)
    }

    /// Высота десять секунд назад или самая ранняя, какая есть.
    pub fn before(&self) -> Option<f32> {
        self.alive.then(|| self.kept[if self.count < KEPT { 0 } else { self.count % KEPT }])
    }

    /// На сколько спустился за эти десять секунд, м.
    pub fn fell(&self) -> Option<f32> {
        Some(self.before()? - self.now()?)
    }

    /// Едет вниз. Барометра нет — не знаем, `None`.
    pub fn sinks(&self) -> Option<bool> {
        Some(self.fell()? > LEAST_M)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Полминуты высот пять раз в секунду: сколько из них — спуск.
    fn sinking(metres: impl Fn(f32) -> f32) -> (u32, Option<bool>) {
        let (mut height, mut count) = (Height::default(), 0);
        for step in 0..150 {
            height.next(step * 200_000, metres(step as f32 / 5.0));
            count += u32::from(height.sinks() == Some(true));
        }
        (count, height.sinks())
    }

    #[test]
    fn a_slope_goes_down_and_a_cafe_does_not() {
        let breath = |second: f32| 0.25 * libm::sinf(second * 1.3); // сквозняк
        assert!(sinking(|second| 900.0 - 0.15 * second + breath(second)).0 > 90); // пологая трасса, полкилометра в час вниз
        assert!(sinking(|second| 900.0 - 2.0 * second).0 > 140);
        assert_eq!(sinking(breath).0, 0);
        assert_eq!(sinking(|second| 900.0 + 1.5 * second), (0, Some(false))); // подъёмник
    }

    #[test]
    fn a_barometer_that_never_changes_is_not_one() {
        assert_eq!(sinking(|_| 0.0), (0, None));
    }
}
