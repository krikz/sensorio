//! Насколько в дуге трясёт человека. Не доску: на видео со склона, сведённом с записью, кант на пятках и на носках шуршит одинаково ровно
//! (девять дуг и десять). А до телефона в кармане на пятках доходит вдвое больше: ноги там почти прямые, и бугры гасить нечем. Мерка —
//! соседняя дуга, в другую сторону: скорость и снег у них одни.
//!
//! Трясёт на пятках не везде, а на входе. По 699 дугам первого дня на склоне: сел на них мягко — почти так же, как посреди прошлой дуги,
//! сразу всем весом — в 2,4 раза сильнее. К концу дуги стихает у всех.

use crate::math::Smooth;

/// Помним по десятым секунды, мкс: тринадцать секунд — хватит на самую длинную дугу.
const TENTH_US: i64 = 100_000;
const TENTHS: usize = 128;
/// Быстрое — то, что остаётся от тяги без сглаженной, с.
const EASE_S: f32 = 0.01;
/// Края дуги — перекладка: для середины по столько с каждого конца не берём. Вход в дугу — такая её доля.
const EDGE: f32 = 0.2;
const ENTRY: f32 = 0.4;

/// Десятая доля секунды: какая по счёту, сумма квадратов и сколько отсчётов.
type Tenth = (i64, f32, u32);

#[derive(Clone, Copy, Debug)]
pub struct Rough {
    calm: Smooth,
    heard_us: i64,
    tenths: [Tenth; TENTHS],
}

impl Default for Rough {
    fn default() -> Self {
        Rough { calm: Smooth::default(), heard_us: 0, tenths: [(-1, 0.0, 0); TENTHS] }
    }
}

impl Rough {
    /// Отсчёт акселерометра: насколько сильно тянет, g.
    pub fn next(&mut self, at_us: i64, pull: f32) {
        let dt = (at_us - self.heard_us).clamp(0, TENTH_US) as f32 / 1e6;
        self.heard_us = at_us;
        let fast = pull - self.calm.next(pull, dt, EASE_S);
        let number = at_us.div_euclid(TENTH_US);
        let tenth = &mut self.tenths[number.rem_euclid(TENTHS as i64) as usize];
        if tenth.0 != number {
            *tenth = (number, 0.0, 0);
        }
        (tenth.1, tenth.2) = (tenth.1 + fast * fast, tenth.2 + 1);
    }

    /// Насколько трясло посреди дуги, g. Телефон молчал или дуга слишком коротка — `None`.
    pub fn between(&self, from_us: i64, to_us: i64) -> Option<f32> {
        let edge = ((to_us - from_us) as f32 * EDGE) as i64;
        self.within(from_us + edge, to_us - edge)
    }

    /// И на входе в неё.
    pub fn entry(&self, from_us: i64, to_us: i64) -> Option<f32> {
        self.within(from_us, from_us + ((to_us - from_us) as f32 * ENTRY) as i64)
    }

    fn within(&self, from_us: i64, to_us: i64) -> Option<f32> {
        let whole = from_us.div_euclid(TENTH_US) + 1..to_us.div_euclid(TENTH_US);
        let inside = self.tenths.iter().filter(|(number, ..)| whole.contains(number));
        let (sum, count) = inside.fold((0.0, 0), |(sum, count), tenth| (sum + tenth.1, count + tenth.2));
        (count > 0).then(|| libm::sqrtf(sum / count as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skipping_edge_is_rougher_than_a_holding_one() {
        let mut rough = Rough::default();
        // секунду держит, секунду колотит двенадцать раз в секунду; а вес ходит и там и там
        for step in 0..400 {
            let second = step as f32 / 100.0;
            let skips = if step / 100 % 2 == 1 { 0.5 } else { 0.1 };
            let pull =
                1.2 + 0.4 * libm::sinf(second * 5.0) + skips * libm::sinf(second * 12.0 * core::f32::consts::TAU);
            rough.next(1_000_000 + step * 10_000, pull);
        }
        let (holds, skips) =
            (rough.between(3_000_000, 4_000_000).unwrap(), rough.between(4_000_000, 5_000_000).unwrap());
        assert!((4.0..6.0).contains(&(skips / holds)), "{holds} {skips}");
    }

    /// Дуга в две секунды: сел на пятки всем весом, и первые полсекунды колотит.
    #[test]
    fn a_rough_entry_is_not_lost_in_the_middle() {
        let mut rough = Rough::default();
        for step in 0..400 {
            let skips = if (200..250).contains(&step) { 0.5 } else { 0.1 };
            rough.next(step * 10_000, 1.2 + skips * libm::sinf(step as f32 * 0.12 * core::f32::consts::TAU));
        }
        let (entry, middle) =
            (rough.entry(2_000_000, 4_000_000).unwrap(), rough.between(2_000_000, 4_000_000).unwrap());
        assert!(entry > 2.0 * middle, "{entry} {middle}");
    }

    #[test]
    fn what_was_not_heard_is_not_smooth_but_unknown() {
        let mut rough = Rough::default();
        assert_eq!(rough.between(0, 1_000_000), None);
        for step in 0..3000 {
            rough.next(step * 10_000, 1.0);
        }
        assert_eq!(rough.between(0, 2_000_000), None); // давно
        assert_eq!(rough.between(28_000_000, 28_150_000), None); // коротко
        assert!(rough.between(27_000_000, 29_000_000).is_some());
    }
}
