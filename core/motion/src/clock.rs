//! Часы датчика и часы телефона.
//!
//! Датчик подписывает повороты своим временем, а телефон знает только, когда пакет дошёл. В дороге пакет проводит от
//! единиц до сотен миллисекунд: радио под курткой теряет, и он уходит со второго раза. Но самые быстрые идут почти без
//! задержки — по ним часы и сверяются. У всех датчиков самая быстрая дорога одинакова, и позы сходятся во времени.

use crate::packet::TICKS;

/// Самую быструю дорогу ищем среди стольких микросекунд: кварцы расходятся на 40 миллионных, за 20 с — на 0,8 мс.
const WINDOW_US: i64 = 10_000_000;

#[derive(Clone, Copy, Debug, Default)]
pub struct Clock {
    /// Последнее время датчика и сколько это от его начала, если часы пошли по второму кругу.
    last: Option<(u32, u64)>,
    /// Наименьшая разница часов в этом окне и в прошлом.
    now: Option<i64>,
    before: Option<i64>,
    window: i64,
}

impl Clock {
    pub const NEW: Clock = Clock { last: None, now: None, before: None, window: 0 };

    /// Пакет со временем `ticks` дошёл в `arrived_us` по часам телефона.
    pub fn heard(&mut self, ticks: u32, arrived_us: i64) {
        let gap = arrived_us - self.own_us(ticks);
        if self.now.is_none() || arrived_us - self.window > WINDOW_US {
            self.before = self.now;
            self.now = None;
            self.window = arrived_us;
        }
        self.now = Some(self.now.map_or(gap, |least| least.min(gap)));
    }

    /// Время датчика — по часам телефона, мкс.
    pub fn phone_us(&mut self, ticks: u32) -> Option<i64> {
        let least = match (self.now, self.before) {
            (Some(now), Some(before)) => now.min(before),
            (now, before) => now.or(before)?,
        };
        Some(self.own_us(ticks) + least)
    }

    /// Время датчика от его начала, мкс. Часы тридцатидвухбитные и через 36 часов начинают сначала. Первый же пакет рассказывает
    /// и о том, что было до него, поэтому счёт идёт со второго круга: до начала первого времени нет.
    fn own_us(&mut self, ticks: u32) -> i64 {
        let whole = match self.last {
            None => 1 << 32 | u64::from(ticks),
            Some((last, whole)) => whole.wrapping_add_signed(i64::from(ticks.wrapping_sub(last) as i32)),
        };
        self.last = Some((ticks, whole));
        (whole * 1_000_000 / u64::from(TICKS)) as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_packet_does_not_move_the_clock() {
        let mut clock = Clock::default();
        let mut worst = 0;
        for number in 0..2_000u32 {
            let real = i64::from(number) * 40_000;
            let ticks = 77_000 + (real * i64::from(TICKS) / 1_000_000) as u32;
            let road = 6_000 + i64::from(number * 7919 % 13) * 9_000; // от 6 до 114 мс
            clock.heard(ticks, 5_000_000 + real + road);
            let told = clock.phone_us(ticks).unwrap();
            if number > 20 {
                worst = worst.max((told - (5_000_000 + real + 6_000)).abs());
            }
        }
        assert!(worst < 100, "{worst}");
    }

    #[test]
    fn follows_a_drifting_crystal() {
        let mut clock = Clock::default();
        for number in 0..50_000i64 {
            let real = number * 40_000; // тридцать три минуты
            let ticks = (real as f64 * 1.00004 * f64::from(TICKS) / 1e6) as u32;
            clock.heard(ticks, real + 6_000);
            if number == 49_999 {
                let off = clock.phone_us(ticks).unwrap() - (real + 6_000);
                assert!(off.abs() < 1_000, "{off}");
            }
        }
    }

    #[test]
    fn lives_through_the_wrap() {
        let mut clock = Clock::default();
        clock.heard(u32::MAX - 100, 1_000_000);
        clock.heard(227, 1_010_000);
        assert!((clock.phone_us(227).unwrap() - 1_010_000).abs() < 50);
    }

    #[test]
    fn a_sensor_may_start_its_clock_from_zero() {
        let mut clock = Clock::default();
        clock.heard(0, 1_000_000);
        let before = 0_u32.wrapping_sub(TICKS / 100); // первый пакет несёт и поворот на сотую секунды раньше
        assert!((clock.phone_us(before).unwrap() - 990_000).abs() < 50);
        clock.heard(TICKS, 2_000_000);
        assert!((clock.phone_us(TICKS).unwrap() - 2_000_000).abs() < 50);
    }
}
