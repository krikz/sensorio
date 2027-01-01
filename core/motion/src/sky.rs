//! Едет ли человек вниз — со спутников: быстро и всё ниже. Слышно их не всегда, зато видно то, чего не чувствует телефон: мягкий снег
//! почти не трясёт, и по одной тряске верх спуска терялся — в первой же записи с картой это треть времени на ходу.

use crate::height::Height;
use crate::snow::Slides;

/// Пешком так быстро не ходят, а от подъёмника до склона, толкаясь ногой, не ездят, м/с. А поехал — едет и медленнее, пока не встанет.
const RIDES: f32 = 3.0;
const CRAWLS: f32 = 1.0;
/// Спутники говорят раз в секунду и иногда пропадают: прошлому верим столько, мкс. И стоять, чтобы спуск кончился, — столько же.
const HELD_US: i64 = 6_000_000;
/// За десять секунд стал на столько ниже — едет, выше — его везут в гору, м: высота со спутников и на месте гуляет на метр-полтора.
const CHANGED_M: f32 = 2.0;
const LONG_AGO: i64 = i64::MIN / 2;

#[derive(Clone, Copy, Debug)]
pub struct Sky {
    height: Height,
    heard_us: i64,
    /// Когда он последний раз ехал вниз, мчался неизвестно куда и поднимался.
    rode_us: i64,
    raced_us: i64,
    hoisted_us: i64,
}

impl Default for Sky {
    fn default() -> Self {
        Sky {
            height: Height::default(),
            heard_us: LONG_AGO,
            rode_us: LONG_AGO,
            raced_us: LONG_AGO,
            hoisted_us: LONG_AGO,
        }
    }
}

impl Sky {
    /// Место раз в секунду: высота, м, и скорость, м/с.
    pub fn next(&mut self, at_us: i64, metres: f32, speed: f32) {
        if at_us - core::mem::replace(&mut self.heard_us, at_us) > HELD_US {
            *self = Sky { heard_us: at_us, ..Sky::default() }; // где он был, пока спутников не слышали, не знаем
        }
        self.height.next(at_us, metres);
        let fell = self.height.fell().unwrap_or_default();
        if fell < -CHANGED_M {
            self.rode_us = LONG_AGO;
            if speed >= CRAWLS {
                self.hoisted_us = at_us;
            }
            return;
        }
        if speed >= RIDES {
            self.raced_us = at_us;
        }
        let rides = speed >= RIDES && fell > CHANGED_M;
        if rides || speed >= CRAWLS && at_us - self.rode_us < HELD_US {
            self.rode_us = at_us;
        }
    }

    /// Слышно ли их сейчас: тогда им и верим.
    pub fn heard(&self, at_us: i64) -> bool {
        at_us - self.heard_us < HELD_US
    }

    /// Высота, пока спутники слышны.
    pub fn height(&self) -> &Height {
        &self.height
    }

    /// Едет ли вниз: мчится, а вниз ли, ещё не видно, — может быть. Не слышно спутников или он просто небыстрый — не знаем, `None`.
    pub fn slides(&self, at_us: i64) -> Option<Slides> {
        let lately = |then_us: i64| at_us - then_us < HELD_US;
        match () {
            _ if lately(self.rode_us) => Some(Slides::Yes),
            _ if lately(self.hoisted_us) => Some(Slides::No),
            _ if lately(self.raced_us) => Some(Slides::Maybe),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Минута раз в секунду, высота и скорость на каждой: сколько секунд спутники отвечали «да», «может быть», «нет» и «не знаю».
    fn minute(seen: impl Fn(f32) -> Option<(f32, f32)>) -> [u32; 4] {
        let (mut sky, mut told) = (Sky::default(), [0; 4]);
        for second in 0..60 {
            if let Some((metres, speed)) = seen(second as f32) {
                sky.next(i64::from(second) * 1_000_000, metres, speed);
            }
            told[match sky.slides(i64::from(second) * 1_000_000) {
                Some(Slides::Yes) => 0,
                Some(Slides::Maybe) => 1,
                Some(Slides::No) => 2,
                None => 3,
            }] += 1;
        }
        told
    }

    /// Высота со спутников и на месте гуляет.
    fn breath(second: f32) -> f32 {
        0.7 * libm::sinf(second * 0.7)
    }

    #[test]
    fn down_is_riding_and_up_is_a_lift() {
        let [yes, _, no, _] = minute(|second| Some((2200.0 - 1.2 * second + breath(second), 7.0)));
        assert!(yes > 52 && no == 0, "{yes} {no}");
        let [yes, _, no, _] = minute(|second| Some((1700.0 + 1.5 * second + breath(second), 4.6)));
        assert!(yes == 0 && no > 52, "{yes} {no}");
    }

    #[test]
    fn neither_a_walk_nor_a_road_is_a_ride() {
        let [yes, maybe, ..] = minute(|second| Some((2200.0 - 0.3 * second + breath(second), 1.5))); // пешком под горку
        assert_eq!([yes, maybe], [0, 0]);
        let [yes, maybe, ..] = minute(|second| Some((2200.0 + 0.4 * breath(second), 6.0))); // ровно: едет ли он, решит снег
        assert!(yes == 0 && maybe > 50, "{yes} {maybe}");
    }

    #[test]
    fn a_slow_arc_does_not_end_the_run_and_a_stop_does() {
        let speed = |second: f32| if (30.0..42.0).contains(&second) { 1.6 } else { 7.0 };
        let slow = minute(|second| Some((2200.0 - 1.2 * second, speed(second))));
        let stop = minute(|second| Some((2200.0 - 1.2 * second, if speed(second) < 2.0 { 0.0 } else { 7.0 })));
        assert!(slow[0] > 55 && (46..52).contains(&stop[0]), "{slow:?} {stop:?}");
    }

    #[test]
    fn lost_satellites_are_soon_forgotten() {
        let ride = |second: f32| Some((2200.0 - 1.2 * second, 7.0)).filter(|_| !(20.0..50.0).contains(&second));
        let [yes, _, no, unknown] = minute(ride);
        assert!((28..36).contains(&yes) && no == 0 && unknown > 22, "{yes} {no} {unknown}");
    }
}
