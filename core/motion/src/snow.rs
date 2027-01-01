//! Едет ли человек по снегу — по тряске телефона. Барометр есть не в каждом телефоне, а трясёт любой: на ходу снег под доской
//! шуршит ровно и без остановки, шаги повторяют сами себя, а на подъёмнике, в очереди и на привале тихо.
//!
//! Уверенность копится: полсекунды ровной тряски прибавляют, тишина и шаги отнимают. Числа — по первой живой записи целого
//! круга, пешком в горку, подъёмник и спуск (`phone/tests/slope.rs`): ни одного лишнего спуска, а настоящие находятся, даже
//! если тряску ослабить вдвое, как в нагрудном кармане. И по записям MotionSense: двадцать четыре человека с телефоном в
//! кармане два часа шли и сорок пять минут бежали — и ни секунды не «ехали».
//!
//! Человек в сноубордических ботинках по лестнице и льду ступает медленно и неровно, и шаги себя не повторяют. Но и отдаются
//! они реже, чем шуршит снег: раз шесть в секунду, а не десять.
//!
//! Мягкий снег трясёт вчетверо слабее укатанного и тоже редко — и по шороху верх спуска терялся: в первой записи со спутниками (два
//! спуска, четырнадцать минут на ходу) так пропала каждая четвёртая минута. Но тихо и редко вместе больше не бывает почти нигде: колёса и
//! трос гудят часто, а шагают громко. В чужом дне (SHL, 147 минут в машине, 85 пешком и бегом) таких минут — одна, и та в машине.

use crate::math::Smooth;

/// Тряску меряем кусками, мкс.
const PIECE_US: i64 = 500_000;
/// Насколько тяга гуляет вокруг сглаженной, g: меньше первого — тишина, со второго — снег наверняка. На ходу обычно 0,16, на
/// подъёмнике — 0,006, в очереди — 0,02.
const HUSH: f32 = 0.05;
const SNOW: f32 = 0.085;
const EASE_S: f32 = 0.05;
/// Столько верных кусков набралось — едет: восемь секунд ровной езды. Ни одного не осталось — не едет; копим не больше
/// [`MOST`], и постоять для этого надо секунд пять.
const SURE: f32 = 16.0;
const MOST: f32 = 24.0;
/// Тихо на ходу не бывает, и шагов там нет: такой кусок перевешивает столько верных.
const AGAINST: f32 = 2.0;
/// Повторяет ли тяга сама себя через шаг, ищем за пять секунд, 25 отсчётов в секунду. Шаг, простой или двойной, — от 0,36 до
/// 1,5 с. Дуги тоже идут ровно, но не чаще раза в секунду, и сито их убирает: остаётся шорох, а он не повторяется.
const PULLS: usize = 125;
const PULL_US: i64 = 40_000;
const STEPS: core::ops::RangeInclusive<usize> = 9..=38;
const NO_STEPS: f32 = 0.4;
const WALKS: f32 = 0.5;
/// Сколько раз в секунду тяга поворачивает — росла и пошла вниз или наоборот, — в среднем за столько секунд. Реже — кусок ничего
/// не прибавляет. Считаем по пятьдесят отсчётов в секунду, сколько бы телефон ни давал.
const HISSES: f32 = 17.0;
const HISS_S: f32 = 2.0;
const HISS_US: i64 = 20_000;
/// Мягкий снег: за столько секунд в среднем трясёт вот настолько, g, и тяга поворачивает реже вот этого. А за последние [`HISS_S`] —
/// не тише: встал — уже не едет.
const LONG_S: f32 = 10.0;
const SOFT: core::ops::Range<f32> = 0.03..0.085;
const STILL: f32 = 0.025;
const SLOW: f32 = 15.0;
/// Колёса и трос: тише первого, g, и чаще второго. В машине так 98 % времени, а на снегу — два.
const HUMS: (f32, f32) = (0.08, 16.0);
/// Телефон иногда замолкает сам: обычно на три секунды, но бывает и на двадцать. Молчит дольше — едет ли, уже не знаем, мкс.
const SILENT_US: i64 = 30_000_000;

/// Сито на 25 отсчётов в секунду, от 1,7 до 6 Гц: звенья Баттерворта — четвёртый порядок снизу, второй сверху; `b0 b1 b2 a1 a2`.
const SIEVE: [[f32; 5]; 3] = [
    [0.56933, -1.13865, 0.56933, -1.31629, 0.44631],
    [1.00000, -2.00000, 1.00000, -1.57108, 0.72626],
    [0.27473, 0.54945, 0.27473, -0.07362, 0.17253],
];

#[derive(Clone, Copy, Debug, Default)]
struct Sieve([[f32; 2]; 3]);

impl Sieve {
    fn next(&mut self, value: f32) -> f32 {
        self.0.iter_mut().zip(SIEVE).fold(value, |value, (kept, [b0, b1, b2, a1, a2])| {
            let out = b0 * value + kept[0];
            *kept = [b1 * value - a1 * out + kept[1], b2 * value - a2 * out];
            out
        })
    }
}

/// Среднее за ровные промежутки.
#[derive(Clone, Copy, Debug, Default)]
struct Mean {
    until_us: Option<i64>,
    sum: f32,
    count: u32,
}

impl Mean {
    /// Промежуток кончился — среднее за него; число — уже в следующий.
    fn next(&mut self, at_us: i64, value: f32, every_us: i64) -> Option<f32> {
        let until_us = *self.until_us.get_or_insert(at_us + every_us);
        let mean = (at_us >= until_us).then(|| self.sum / self.count as f32);
        if mean.is_some() {
            let next_us = if at_us < until_us + every_us { until_us } else { at_us } + every_us;
            *self = Mean { until_us: Some(next_us), ..Mean::default() };
        }
        (self.sum, self.count) = (self.sum + value, self.count + 1);
        mean
    }
}

/// Едет ли: чем дальше, тем вернее.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slides {
    #[default]
    No,
    /// Похоже, но ещё не точно.
    Maybe,
    Yes,
}

#[derive(Clone, Copy, Debug)]
pub struct Snow {
    heard_us: Option<i64>,
    calm: Smooth,
    shakes: Mean,
    /// Тяга за прошлые двадцать миллисекунд, росла ли она, сколько раз за кусок повернула — и сколько это в секунду.
    fine: Mean,
    before: f32,
    rises: bool,
    flips: u32,
    hiss: Smooth,
    hisses: f32,
    /// Тряска за последние [`HISS_S`], а за [`LONG_S`] — и она, и повороты тяги.
    short: Smooth,
    lately: f32,
    long: [Smooth; 2],
    usual: [f32; 2],
    pull: Mean,
    sieve: Sieve,
    /// Просеянная тяга: последние [`PULLS`] отсчётов.
    pulls: [f32; PULLS],
    pulled: usize,
    score: f32,
    slides: Slides,
}

impl Default for Snow {
    fn default() -> Self {
        Snow {
            heard_us: None,
            calm: Smooth::default(),
            shakes: Mean::default(),
            fine: Mean::default(),
            before: 0.0,
            rises: false,
            flips: 0,
            hiss: Smooth::default(),
            hisses: 0.0,
            short: Smooth::default(),
            lately: 0.0,
            long: [Smooth::default(); 2],
            usual: [0.0; 2],
            pull: Mean::default(),
            sieve: Sieve::default(),
            pulls: [0.0; PULLS],
            pulled: 0,
            score: 0.0,
            slides: Slides::No,
        }
    }
}

impl Snow {
    /// Отсчёт акселерометра: насколько сильно тянет, g; куда — неважно.
    pub fn next(&mut self, at_us: i64, pull: f32) {
        let since_us = self.heard_us.map_or(0, |heard_us| at_us - heard_us);
        self.heard_us = Some(at_us);
        if since_us > PIECE_US {
            // через дыру шагов не видно
            (self.shakes, self.fine, self.pull) = Default::default();
            (self.pulled, self.flips) = (0, 0);
        }
        let calm = self.calm.next(pull, since_us as f32 / 1e6, EASE_S);
        if let Some(pull) = self.pull.next(at_us, pull - 1.0, PULL_US) {
            self.pulls[self.pulled % PULLS] = self.sieve.next(pull);
            self.pulled += 1;
        }
        if let Some(square) = self.shakes.next(at_us, (pull - calm) * (pull - calm), PIECE_US) {
            let piece_s = PIECE_US as f32 / 1e6;
            self.hisses = self.hiss.next(core::mem::take(&mut self.flips) as f32 / piece_s, piece_s, HISS_S);
            let now = [libm::sqrtf(square), self.hisses];
            self.lately = self.short.next(now[0], piece_s, HISS_S);
            for ((usual, long), now) in self.usual.iter_mut().zip(&mut self.long).zip(now) {
                *usual = long.next(now, piece_s, LONG_S);
            }
            self.judge(now[0]);
        }
        if let Some(pull) = self.fine.next(at_us, pull, HISS_US) {
            let rises = pull > core::mem::replace(&mut self.before, pull);
            self.flips += u32::from(core::mem::replace(&mut self.rises, rises) != rises);
        }
    }

    fn judge(&mut self, shakes: f32) {
        let loud = ((shakes - HUSH) / (SNOW - HUSH)).min(1.0);
        let loud = if loud < 0.0 { AGAINST * loud } else { loud };
        self.score += match self.steps() {
            Some(steps) if steps < NO_STEPS && self.hisses >= HISSES => loud,
            Some(steps) if steps >= WALKS => -AGAINST,
            _ => loud.min(0.0),
        };
        let least = if self.soft() { SURE } else { 0.0 };
        self.score = self.score.clamp(least, MOST);
        self.slides = match self.slides {
            _ if self.score <= 0.0 => Slides::No,
            Slides::Yes => Slides::Yes,
            _ if self.score >= SURE => Slides::Yes,
            _ => Slides::Maybe,
        };
    }

    /// Насколько тяга повторяет себя через шаг: 1 — в точности. Пяти секунд ещё не набралось — `None`.
    fn steps(&self) -> Option<f32> {
        let pull = |at: usize| self.pulls[(self.pulled + at) % PULLS];
        let alike = |lag: usize| (lag..PULLS).map(|at| pull(at) * pull(at - lag)).sum::<f32>() / (PULLS - lag) as f32;
        (self.pulled >= PULLS).then(|| STEPS.map(alike).fold(0.0, f32::max) / (alike(0) + 1e-7))
    }

    /// Снег мягкий: едет, но трясёт так слабо, что судить о дугах не по чему.
    pub fn soft(&self) -> bool {
        let [loud, often] = self.usual;
        self.pulled >= 2 * PULLS && SOFT.contains(&loud) && often < SLOW && self.lately > STILL
    }

    /// Гудит ровно и мелко: это колёса или трос, а не снег.
    pub fn hums(&self, at_us: i64) -> bool {
        let ([loud, often], (quiet, quick)) = (self.usual, HUMS);
        self.slides(at_us).is_some() && loud < quiet && often > quick
    }

    /// Едет ли. Телефон молчит или его нет — не знаем, `None`.
    pub fn slides(&self, at_us: i64) -> Option<Slides> {
        self.heard_us.filter(|heard_us| at_us - heard_us < SILENT_US).map(|_| self.slides)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Минута сто раз в секунду, как тянет телефон сверх обычного: сколько секунд из неё человек точно едет.
    fn sliding(pull: impl Fn(f32) -> f32) -> f32 {
        let (mut snow, mut count) = (Snow::default(), 0);
        for step in 0..6000 {
            snow.next(step * 10_000, 1.0 + pull(step as f32 / 100.0));
            count += u32::from(snow.slides(step * 10_000) == Some(Slides::Yes));
        }
        count as f32 / 100.0
    }

    /// Шорох снега, 0,15 g: каждый отсчёт сам по себе.
    fn hiss(second: f32) -> f32 {
        let mixed = ((second * 100.0 + 0.5) as u32).wrapping_mul(2_654_435_761);
        ((mixed ^ mixed >> 15).wrapping_mul(2_246_822_519) >> 16) as f32 / 65_535.0 * 0.52 - 0.26
    }

    #[test]
    fn snow_hisses_and_a_chairlift_does_not() {
        assert!(sliding(hiss) > 40.0, "{}", sliding(hiss));
        assert!(sliding(|second| 0.5 * hiss(second)) > 20.0); // телефон на груди: тряски вдвое меньше
        assert!(sliding(|second| hiss(second) + 0.3 * libm::sinf(second * core::f32::consts::TAU / 1.2)) > 40.0); // дуги по 1,2 с
        assert_eq!(sliding(|second| 0.1 * hiss(second)), 0.0);
        assert_eq!(sliding(|second| 0.1 * libm::sinf(second * 2.0)), 0.0); // кресло качается
    }

    /// Мягкий снег: 0,045 g, а тяга поворачивает тринадцать раз в секунду. Колёса трясут так же, но вдвое чаще.
    #[test]
    fn soft_snow_is_slow_and_wheels_are_quick() {
        let shake = |times: f32| {
            move |second: f32| {
                let phase = second * times * core::f32::consts::PI;
                0.065 * libm::sinf(phase + 2.0 * libm::sinf(second * 0.7)) * (1.0 + 0.3 * libm::sinf(second * 1.9))
            }
        };
        let told = |times: f32| {
            let (mut snow, mut soft, mut hums) = (Snow::default(), 0, 0);
            for step in 0..6000 {
                snow.next(step * 10_000, 1.0 + shake(times)(step as f32 / 100.0));
                soft += u32::from(snow.soft() && snow.slides(step * 10_000) == Some(Slides::Yes));
                hums += u32::from(snow.hums(step * 10_000));
            }
            (soft / 100, hums / 100)
        };
        assert!(matches!(told(13.0), (40.., 0..2)), "{:?}", told(13.0));
        assert!(matches!(told(26.0), (0, 50..)), "{:?}", told(26.0));
    }

    #[test]
    fn steps_are_not_sliding() {
        let step = |second: f32, period: f32| 0.9 * libm::expf(-(second % period) / 0.08) - 0.1;
        for period in [0.35, 0.45, 0.55, 0.7, 0.9] {
            assert_eq!(sliding(|second| step(second, period) + 0.5 * hiss(second)), 0.0, "шаг {period} с");
        }
    }

    #[test]
    fn a_jump_in_the_queue_is_not_a_run() {
        let jump = |second: f32| if (20.0..25.0).contains(&second) { 2.0 } else { 0.01 }; // датчик и в тишине шумит
        assert_eq!(sliding(|second| jump(second) * hiss(second)), 0.0);
    }

    #[test]
    fn a_short_stop_does_not_end_the_run() {
        let stop =
            |seconds: f32| move |second: f32| if (30.0..30.0 + seconds).contains(&second) { 0.0 } else { hiss(second) };
        let (through, short, long) = (sliding(hiss), sliding(stop(3.0)), sliding(stop(9.0)));
        assert!(through - short < 1.0 && through - long > 10.0, "{through} {short} {long}");
    }

    #[test]
    fn a_phone_that_falls_silent_for_a_moment_is_still_riding() {
        let mut snow = Snow::default();
        assert_eq!(snow.slides(0), None);
        for step in (0..2000).chain(2335..2500) {
            snow.next(step * 10_000, 1.0 + hiss(step as f32 / 100.0));
        }
        assert_eq!(snow.slides(45_000_000), Some(Slides::Yes));
        assert_eq!(snow.slides(60_000_000), None);
    }
}
