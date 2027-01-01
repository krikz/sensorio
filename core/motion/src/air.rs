//! Прыжок — по одной нагрузке: в воздухе тело ничего не держит, и телефон в кармане почти ничего не весит, а приземлился — удар.
//!
//! Мерка — 803 прыжка по 0,45–0,8 с, у которых отрыв видела силовая платформа (White и De Lazzari, Zenodo 10975077, датчик на пояснице): нашлись
//! восемь из десяти, длина ошиблась не больше чем на десятую у девяти из десяти. И 125 прыжков с телефоном Xiaomi у груди: нашлись 95. А за
//! четыре с половиной часа на склоне с телефоном в кармане — два полёта по полсекунды, и оба настоящие: толчок, невесомость и удар в 4,5 и 8 g.

/// Нагрузку меряем ровными долями, сколько бы раз в секунду телефон её ни отдавал, мкс. Молчал дольше второго — прошлого не помним.
const PIECE_US: i64 = 10_000;
const SILENT_US: i64 = 100_000;
/// Столько долей — в среднем: толчок и ветер в кармане короче.
const PIECES: usize = 10;
/// Держит земля или уже нет, g: средняя нагрузка выше первого — ещё стоит. За полёт она не больше второго, а в какой-то миг — не больше
/// третьего: на буграх лёгкость короче и мельче.
const HELD: f32 = 1.25;
const LOAD: f32 = 0.62;
const DEEP: f32 = 0.45;
/// Приземлился: перед этим было легко, а теперь — удар, g.
const LIGHT: f32 = 0.95;
const BLOW: f32 = 1.8;
/// После толчка тело ещё звенит, и первые столько секунд полёта на него непохожи.
const RINGS_S: f32 = 0.145;
/// Короче — кочка, а не прыжок, с: три сотни кочек за день на склоне никому не интересны.
const LEAST_S: f32 = 0.45;

/// Полёт кончился: когда приземлился и сколько был в воздухе.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub landed_us: i64,
    pub seconds: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Air {
    /// Начатая доля: которая она по счёту, сумма и сколько в ней отсчётов.
    number: i64,
    sum: f32,
    count: u16,
    /// Последние доли, сколько их уже было и чему была равна прошлая.
    last: [f32; PIECES],
    heard: usize,
    /// С тех пор как держала земля: сколько долей, сколько в них набралось и какой была самая лёгкая десятая секунды.
    aloft: u16,
    load: f32,
    least: f32,
}

impl Air {
    /// Отсчёт акселерометра: насколько сильно тянет, g; куда — неважно. Приземлился — полёт.
    pub fn next(&mut self, at_us: i64, pull: f32) -> Option<Flight> {
        let number = at_us.div_euclid(PIECE_US);
        let passed = number - self.number;
        let mut flight = None;
        if !(0..=SILENT_US / PIECE_US).contains(&passed) {
            *self = Air { number, ..Air::default() };
        } else if passed > 0 {
            let piece = self.sum / f32::from(self.count.max(1));
            for _ in 0..passed {
                flight = flight.or(self.piece(piece)); // телефон отдаёт и реже — тогда доля повторяется
            }
            (self.number, self.sum, self.count) = (number, 0.0, 0);
        }
        (self.sum, self.count) = (self.sum + pull, self.count + 1);
        flight.map(|seconds| Flight { landed_us: at_us, seconds })
    }

    /// Ещё одна доля: сколько летел, если на ней приземлился.
    fn piece(&mut self, pull: f32) -> Option<f32> {
        let mean = |last: &[f32; PIECES]| last.iter().sum::<f32>() / PIECES as f32;
        let full = self.heard >= PIECES;
        let lands = full && pull >= BLOW && mean(&self.last) < LIGHT;
        let seconds = f32::from(self.aloft) * PIECE_US as f32 / 1e6 + RINGS_S;
        let flew = lands && seconds >= LEAST_S && self.load <= LOAD * f32::from(self.aloft) && self.least <= DEEP;
        self.last[self.heard % PIECES] = pull;
        self.heard += 1;
        let now = mean(&self.last);
        if flew || !full || now >= HELD {
            (self.aloft, self.load, self.least) = (0, 0.0, f32::MAX);
        } else {
            (self.aloft, self.load) = (self.aloft.saturating_add(1), self.load + pull);
            if usize::from(self.aloft) >= PIECES {
                self.least = self.least.min(now);
            }
        }
        flew.then_some(seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Сколько тянет в эту секунду — и какие полёты нашлись; телефон отдаёт столько отсчётов в секунду.
    fn found(rate: f32, seconds: f32, pull: impl Fn(f32) -> f32) -> [Option<Flight>; 4] {
        let (mut air, mut flights, mut count) = (Air::default(), [None; 4], 0);
        for step in 0..(seconds * rate) as i64 {
            let second = step as f32 / rate;
            if let Some(flight) =
                air.next(7_000_000 + (f64::from(step as i32) * 1e6 / f64::from(rate)) as i64, pull(second))
            {
                flights[count] = Some(flight);
                count += 1;
            }
        }
        flights
    }

    /// Снег шуршит под ногами: вокруг единицы на треть.
    fn hiss(second: f32) -> f32 {
        1.0 + 0.3 * libm::sinf(second * 75.0) + 0.1 * libm::sinf(second * 190.0)
    }

    /// Едет, с пятой секунды толкнулся, столько летел и приземлился.
    fn jump(second: f32, aloft: f32) -> f32 {
        match second - 5.0 {
            from if (-0.25..0.0).contains(&from) => 2.3,
            from if (0.0..aloft).contains(&from) => 0.25 + 0.2 * libm::sinf(from * 60.0),
            from if (aloft..aloft + 0.08).contains(&from) => 4.5,
            _ => hiss(second),
        }
    }

    #[test]
    fn a_jump_is_as_long_as_it_was() {
        for rate in [60.0, 100.0, 400.0] {
            for aloft in [0.45, 0.6, 0.8, 1.2] {
                let [Some(flight), None, ..] = found(rate, 12.0, |second| jump(second, aloft)) else {
                    panic!("{rate} {aloft}")
                };
                assert!((flight.seconds - aloft).abs() < 0.13, "{rate} {aloft} {flight:?}");
                let landed = (flight.landed_us - 7_000_000) as f32 / 1e6;
                assert!((landed - 5.0 - aloft).abs() < 0.05, "{rate} {aloft} {landed}");
            }
        }
    }

    #[test]
    fn a_ride_a_bump_and_a_drop_of_weight_are_not_jumps() {
        assert_eq!(found(100.0, 60.0, hiss), [None; 4]);
        assert_eq!(found(100.0, 12.0, |second| jump(second, 0.2)), [None; 4]); // кочка
                                                                               // разгрузился, перекладывая доску: полсекунды стоит вполсилы
        let lighter = |second: f32| if (5.0..5.5).contains(&second) { 0.7 } else { hiss(second) };
        assert_eq!(found(100.0, 12.0, lighter), [None; 4]);
        // потерял вес, но не упал: лифт поехал вниз
        let lift = |second: f32| if (5.0..7.0).contains(&second) { 0.5 } else { 1.0 };
        assert_eq!(found(100.0, 12.0, lift), [None; 4]);
    }

    /// Телефон замолчал в воздухе — сколько летел, не узнать.
    #[test]
    fn what_was_not_heard_is_not_a_jump() {
        let mut air = Air::default();
        for step in (0..1200).filter(|step| !(510..560).contains(step)) {
            assert_eq!(air.next(step * 10_000, jump(step as f32 / 100.0, 0.7)), None, "{step}");
        }
    }
}
