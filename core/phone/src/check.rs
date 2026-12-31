//! Проверка одного датчика: он из-под паяльника, и целы ли все его части, не видно.
//!
//! Внутрь — что он шлёт: позу и сырые отсчёты. Наружу — просьбы человеку («положи на стол», «поверни») и телефону
//! («толкни моторчиком»), а под конец — что в порядке и что перепаять. Пороги — по паспорту LSM6DS3, с запасом.

use sensorio_motion::battery;
use sensorio_motion::math::{degrees, Quat, Vec3};
use sensorio_motion::packet::{read_raw, state, Pose, Sample, TICKS};

/// Столько датчик лежит смирно, пока его меряем; столько ждём, чтобы улёгся, и столько — пока его повернут.
const LIE_US: i64 = 8_000_000;
const RESTLESS_US: i64 = 60_000_000;
const TURN_US: i64 = 45_000_000;
/// Столько трясёт моторчик, мс, и столько после каждой просьбы слушаем, дошла ли тряска. Просим дважды: просьба теряется
/// молча, а человек пошёл бы перепаивать целые провода.
const PUSH_MS: u16 = 400;
const PUSH_US: i64 = 700_000;
const PUSHES: u8 = 2;
/// Ни одного пакета за столько — датчик молчит.
const SILENT_US: i64 = 10_000_000;
/// Смирно — как в ядре: гироскоп гуляет не больше стольких °/с, акселерометр — стольких g.
const STILL_GYRO: f32 = 1.5;
const STILL_ACCEL: f32 = 0.04;
/// Лёжа датчик показывает 1 g. По паспорту он ошибается на 0,04 g по каждой оси, а пайка добавляет своё: пять градусов
/// наклона снимет примерка. Ноль гироскопа — до ±10 °/с на ось, у трёх вместе до 17: ядро найдёт его само.
const GRAVITY_OFF: f32 = 0.10;
const ZERO_MOST: f32 = 20.0;
const HISS_MOST: f32 = 0.3;
/// Отсчётов в секунду по паспорту и на какую долю он от него уходит.
const RATE: f32 = 208.0;
const RATE_OFF: f32 = 0.15;
/// Ось повернули, если крутили быстрее стольких °/с, а к небу она смотрела так, что на неё пришлось столько g.
const TURNED: f32 = 30.0;
const FACED: f32 = 0.8;
/// Поза расходится с отвесом не больше чем на столько градусов.
const LEAN_MOST: f32 = 6.0;
/// Моторчик слышно, если трясёт во столько раз сильнее, чем шумит сам датчик, и не слабее стольких g. А показывает датчик
/// уже на столько g не то, что лёжа, — его подняли раньше времени.
const BUZZ_TIMES: f32 = 3.0;
const BUZZ_LEAST: f32 = 0.02;
const LIFTED: f32 = 0.1;
/// Рядом с телефоном теряться не должно ничего; вот такая доля — уже поломка. Как и сигнал слабее стольких дБм.
const LOST_MOST: f32 = 0.05;
const FAINT: i32 = -80;
/// Напряжение живого аккумулятора, мВ.
const BATTERY: std::ops::RangeInclusive<u16> = 3300..=4300;
/// Состояние из объявления, `firmware/src/link.c`: не дошёл провод INT1; датчик движения не отвечает.
const NO_WIRE: u8 = 64;
const NO_SENSOR: u8 = 128;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Lie,
    Push,
    Turn,
    Done,
}

/// Номера пакетов подряд: чего не хватает, то потерялось.
#[derive(Default)]
struct Row {
    last: Option<u8>,
    got: u32,
    lost: u32,
}

impl Row {
    /// Пришёл пакет с таким номером; `true` — следующий за прошлым.
    fn heard(&mut self, number: u8) -> bool {
        let missed = self.last.map_or(0, |last| number.wrapping_sub(last).wrapping_sub(1));
        let next = self.last.is_some() && missed == 0;
        self.last = Some(number);
        self.got += 1;
        self.lost += u32::from(missed);
        next
    }
}

pub struct Check {
    /// Что датчик сказал о себе в объявлении.
    told: u8,
    step: Step,
    /// Когда начался шаг и когда датчик улёгся.
    since_us: i64,
    lying_us: i64,
    left: i64,
    poses: Row,
    raws: Row,
    /// Отсчёты и часы датчика между соседними пакетами: сколько их на самом деле в секунду.
    counted: u32,
    ticks: u32,
    raw_at: Option<u32>,
    still: Vec<Sample>,
    /// Сколько раз просили толкнуть, что пришло за это время и самая сильная тряска одного пакета, g.
    pushes: u8,
    pushed: Vec<Sample>,
    buzz: f32,
    faced: [bool; 3],
    fastest: [f32; 3],
    /// Насколько поза расходилась с отвесом, пока датчик держали ровно, °.
    leans: Vec<f32>,
    turn: Option<Quat>,
    /// Сила сигнала, пока датчик лежал, дБм.
    signal: Vec<f32>,
    millivolts: u16,
    state: u8,
}

impl Check {
    /// `told` — состояние из объявления датчика.
    pub fn new(told: u8, now_us: i64) -> Self {
        Check {
            told,
            step: Step::Lie,
            since_us: now_us,
            lying_us: now_us,
            left: -1,
            poses: Row::default(),
            raws: Row::default(),
            counted: 0,
            ticks: 0,
            raw_at: None,
            still: Vec::new(),
            pushes: 0,
            pushed: Vec::new(),
            buzz: 0.0,
            faced: [false; 3],
            fastest: [0.0; 3],
            leans: Vec::new(),
            turn: None,
            signal: Vec::new(),
            millivolts: 0,
            state: 0,
        }
    }

    /// Пакет позы.
    pub fn pose(&mut self, bytes: &[u8]) {
        if let Some(pose) = Pose::read(bytes) {
            self.poses.heard(pose.number);
            self.turn = pose.turns.last().copied();
            self.millivolts = pose.battery_mv;
            self.state = pose.state;
        }
    }

    /// Как громко телефон слышит датчик, дБм.
    pub fn signal(&mut self, dbm: i32) {
        if self.step == Step::Lie {
            self.signal.push(dbm as f32);
        }
    }

    /// Пакет сырых отсчётов.
    pub fn raw(&mut self, bytes: &[u8], arrived_us: i64) {
        let Some((head, samples)) = read_raw(bytes) else { return };
        let samples: Vec<Sample> = samples.collect();
        if self.raws.heard(head.number) {
            self.counted += samples.len() as u32;
            self.ticks = self.ticks.wrapping_add(head.at.wrapping_sub(self.raw_at.unwrap_or(head.at)));
        }
        self.raw_at = Some(head.at);
        match self.step {
            Step::Lie => samples.into_iter().for_each(|sample| self.lies(sample, arrived_us)),
            Step::Push => {
                self.buzz = self.buzz.max(shake(&samples));
                self.pushed.extend(samples);
            }
            Step::Turn => samples.into_iter().for_each(|sample| self.turns(sample)),
            Step::Done => {}
        }
    }

    fn lies(&mut self, sample: Sample, arrived_us: i64) {
        let stirred = self.still.first().is_some_and(|first| {
            degrees((sample.gyro - first.gyro).norm()) > STILL_GYRO || (sample.accel - first.accel).norm() > STILL_ACCEL
        });
        if stirred {
            self.still.clear();
        }
        if self.still.is_empty() {
            self.lying_us = arrived_us;
        }
        self.still.push(sample);
    }

    fn turns(&mut self, sample: Sample) {
        let gyro = sample.gyro - mean(&self.still).gyro;
        let axes = |v: Vec3| [v.x, v.y, v.z].map(f32::abs);
        for (most, now) in self.fastest.iter_mut().zip(axes(gyro)) {
            *most = most.max(degrees(now));
        }
        let steady = (sample.accel.norm() - 1.0).abs() < 0.2;
        for (faced, now) in self.faced.iter_mut().zip(axes(sample.accel)) {
            *faced |= steady && now > FACED;
        }
        let quiet = (sample.accel.norm() - 1.0).abs() < 0.03 && degrees(gyro.norm()) < 15.0;
        if let (true, Some(turn), Some(down)) = (quiet, self.turn, sample.accel.unit()) {
            self.leans.push(degrees(turn.up().dot(down).clamp(-1.0, 1.0).acos()));
        }
    }

    /// Шлёт одно и то же: у живого датчика отсчёты хоть немного да шумят.
    fn frozen(&self) -> bool {
        self.still.iter().all(|one| *one == self.still[0])
    }

    fn turned(&self) -> usize {
        self.faced.iter().zip(self.fastest).filter(|(&faced, fastest)| faced && *fastest > TURNED).count()
    }

    /// Дойти до нынешнего времени: что сказать и сделать, по строке JSON.
    pub fn run(&mut self, now_us: i64) -> Vec<String> {
        let mut told = Vec::new();
        let spent = now_us - self.since_us;
        match self.step {
            Step::Lie => {
                if self.left < 0 {
                    told.push(ask("Положи датчик на стол и не трогай."));
                }
                let lying = if self.still.is_empty() { 0 } else { now_us - self.lying_us };
                let left = ((LIE_US - lying).max(0) + 999_999) / 1_000_000;
                if left != self.left {
                    self.left = left;
                    told.push(format!("{{\"is\":\"left\",\"say\":\"{left}\"}}"));
                }
                let silent = self.raws.got == 0 && spent > SILENT_US;
                if silent || spent > RESTLESS_US || lying >= LIE_US && self.frozen() {
                    told.push(self.done());
                } else if lying >= LIE_US {
                    self.go(Step::Push, now_us);
                }
            }
            Step::Push if spent > PUSH_US * i64::from(self.pushes) => {
                if self.pushes < PUSHES {
                    self.pushes += 1;
                    told.push(format!("{{\"is\":\"push\",\"ms\":{PUSH_MS}}}"));
                } else if (mean(&self.pushed).accel - mean(&self.still).accel).norm() > LIFTED {
                    (self.pushes, self.buzz, self.pushed, self.still) = (0, 0.0, Vec::new(), Vec::new());
                    self.go(Step::Lie, now_us);
                } else {
                    self.go(Step::Turn, now_us);
                    told.push(ask("Возьми в руку и поверни вверх всеми боками."));
                }
            }
            Step::Turn => {
                let left = 3 - self.turned() as i64;
                if left != self.left {
                    self.left = left;
                    told.push(format!("{{\"is\":\"left\",\"say\":\"{} из 3\"}}", 3 - left));
                }
                if left == 0 || spent > TURN_US {
                    told.push(self.done());
                }
            }
            _ => {}
        }
        told
    }

    fn go(&mut self, step: Step, now_us: i64) {
        (self.step, self.since_us, self.left) = (step, now_us, -1);
    }

    /// Кончили: что в порядке, что нет и числа для того, кто чинит.
    fn done(&mut self) -> String {
        let reached = self.step;
        self.step = Step::Done;
        let mut rows: Vec<(bool, String)> = Vec::new();
        let charging = self.state & state::CHARGING != 0;
        let old = self.millivolts == 0 && !charging; // у старого датчика нет ни моторчика, ни измерения заряда
        let middle = mean(&self.still);
        let (hiss, rustle) = spread(&self.still, middle);
        let rate = if self.ticks > 0 { self.counted as f32 * TICKS as f32 / self.ticks as f32 } else { 0.0 };
        let (gravity, zero) = (middle.accel.norm(), degrees(middle.gyro.norm()));

        if self.told & NO_SENSOR != 0 {
            rows.push((false, "Датчик движения не отвечает: проверь пайку гребёнки.".into()));
        } else if self.poses.got + self.raws.got == 0 {
            rows.push((false, "Датчик подключился и молчит: выключи его и включи снова.".into()));
        } else if self.raws.got == 0 {
            rows.push((false, "Отсчётов нет, только поза: прошивка старше этой проверки.".into()));
        } else if self.frozen() {
            rows.push((false, "Датчик движения застыл: шлёт одно и то же число.".into()));
        } else if reached == Step::Lie {
            rows.push((false, "Датчик так и не улёгся: его трогали или он шумит.".into()));
        } else {
            rows.push((
                (rate / RATE - 1.0).abs() < RATE_OFF,
                format!("Отсчётов в секунду — {rate:.0}, по паспорту 208."),
            ));
            let well = (gravity - 1.0).abs() < GRAVITY_OFF;
            rows.push((
                well,
                format!("Акселерометр {}: лёжа — {} g.", if well { "верный" } else { "врёт" }, comma(gravity, 2)),
            ));
            let quiet = zero < ZERO_MOST && hiss < HISS_MOST;
            let how = if quiet {
                "спокоен"
            } else if hiss < HISS_MOST {
                "сбит"
            } else {
                "шумит"
            };
            rows.push((quiet, format!("Гироскоп {how}: ноль {} °/с, шум {}.", comma(zero, 1), comma(hiss, 2))));
        }
        let (lean, signal) = (middle_of(&mut self.leans), middle_of(&mut self.signal) as i32);
        if reached == Step::Turn {
            let silent: Vec<&str> = ["x", "y", "z"]
                .into_iter()
                .zip(self.fastest)
                .filter(|(_, most)| *most < TURNED)
                .map(|(name, _)| name)
                .collect();
            rows.push(match silent.len() {
                3 => (false, "Его так и не повернули.".into()),
                0 if lean > LEAN_MOST => (false, format!("Поза ушла от отвеса на {lean:.0}°.")),
                0 if self.turned() < 3 => (false, "Повернули не всеми боками: повтори проверку.".into()),
                0 => (true, "Поворачивается вместе с рукой.".into()),
                _ => (false, format!("Поворота вокруг оси {} не чувствует.", silent.join(" и "))),
            });
            if !old {
                let well = self.buzz > BUZZ_LEAST && self.buzz > BUZZ_TIMES * rustle;
                rows.push((
                    well,
                    if well {
                        "Моторчик толкает."
                    } else {
                        "Моторчика не чувствую: проверь провода к нему."
                    }
                    .into(),
                ));
            }
        }
        if self.poses.got > 0 {
            let (got, lost) = (self.poses.got + self.raws.got, self.poses.lost + self.raws.lost);
            let share = lost as f32 / (got + lost) as f32;
            let loud = format!("{signal} дБм").replace('-', "−");
            let heard = if signal < 0 { format!(", сигнал {loud}") } else { String::new() };
            rows.push(match lost {
                _ if share >= LOST_MOST => {
                    (false, format!("Радио теряет {:.0} % рядом с телефоном: посмотри антенну.", share * 100.0))
                }
                _ if signal < FAINT => {
                    (false, format!("Радио еле слышно: рядом с телефоном {loud}, посмотри антенну."))
                }
                0 => (true, format!("Радио: потерь нет, пакетов — {got}{heard}.")),
                _ => (true, format!("Радио: потеряно {lost} из {}{heard}.", got + lost)),
            });
        }
        if self.told & NO_WIRE != 0 {
            rows.push((false, "Провод INT1 не дошёл: сам не выключится.".into()));
        }
        if let Some(percent) = battery::percent(self.millivolts) {
            let volts = comma(f32::from(self.millivolts) / 1000.0, 2);
            let more = if charging { ", заряжается" } else { "" };
            rows.push((BATTERY.contains(&self.millivolts), format!("Аккумулятор: {volts} В, {percent} %{more}.")));
        } else if charging {
            rows.push((true, "Аккумулятор: пока датчик в USB, заряда не видно.".into()));
        }

        let well = rows.iter().all(|(well, _)| *well);
        let say = if well { "Датчик в порядке." } else { "Есть что поправить." };
        let shown: Vec<String> =
            rows.iter().map(|(well, say)| format!("{{\"well\":{well},\"say\":\"{say}\"}}")).collect();
        let axes = |v: Vec3| format!("{:.2},{:.2},{:.2}", v.x, v.y, v.z);
        let numbers = format!(
            "rate={rate:.1} g={gravity:.3} zero={} hiss={hiss:.3} rustle={rustle:.4} buzz={:.3} fast={:.0},{:.0},{:.0} \
             lean={lean:.1} signal={signal} pose={}/{} raw={}/{} mv={} state={} told={}",
            axes(middle.gyro * degrees(1.0)),
            self.buzz,
            self.fastest[0],
            self.fastest[1],
            self.fastest[2],
            self.poses.lost,
            self.poses.got,
            self.raws.lost,
            self.raws.got,
            self.millivolts,
            self.state,
            self.told,
        );
        format!(
            "{{\"is\":\"checked\",\"well\":{well},\"say\":\"{say}\",\"rows\":[{}],\"numbers\":\"{numbers}\"}}",
            shown.join(",")
        )
    }
}

fn ask(words: &str) -> String {
    format!("{{\"is\":\"ask\",\"say\":\"{words}\"}}")
}

/// Число с запятой, как пишут по-русски.
fn comma(value: f32, digits: usize) -> String {
    format!("{value:.digits$}").replace('.', ",")
}

fn mean(samples: &[Sample]) -> Sample {
    let by = 1.0 / samples.len().max(1) as f32;
    let sum = samples
        .iter()
        .fold(Sample::default(), |sum, one| Sample { gyro: sum.gyro + one.gyro, accel: sum.accel + one.accel });
    Sample { gyro: sum.gyro * by, accel: sum.accel * by }
}

/// Насколько отсчёты гуляют вокруг среднего: гироскоп, °/с, и акселерометр, g; среднее квадратичное.
fn spread(samples: &[Sample], middle: Sample) -> (f32, f32) {
    let of = |part: fn(Sample) -> Vec3, middle: Vec3| {
        let sum: f32 = samples.iter().map(|&one| (part(one) - middle).norm().powi(2)).sum();
        (sum / samples.len().max(1) as f32).sqrt()
    };
    (degrees(of(|one| one.gyro, middle.gyro)), of(|one| one.accel, middle.accel))
}

fn shake(samples: &[Sample]) -> f32 {
    spread(samples, mean(samples)).1
}

/// Среднее по порядку: один удар его не сдвинет.
fn middle_of(values: &mut [f32]) -> f32 {
    values.sort_by(f32::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sensorio_motion::math::radians;
    use sensorio_motion::packet::{write_raw, RawHead, TURNS};
    use serde_json::Value;

    /// Датчик на столе и рука, которая слушается просьб; сломать можно любую часть.
    struct Bench {
        /// Ноль гироскопа, °/с, шум гироскопа, °/с, и акселерометра, g.
        zero: f32,
        noise: (f32, f32),
        /// Во сколько раз врёт акселерометр и какая доля поворота доходит по каждой оси гироскопа.
        scale: f32,
        axes: [f32; 3],
        /// Как сильно трясёт моторчик, g, и настоящая частота отсчётов.
        motor: f32,
        rate: f32,
        /// Каждый такой пакет теряется; ноль — все дошли.
        drop_each: u32,
        /// Поза врёт на столько градусов.
        lean: f32,
        millivolts: u16,
        told: u8,
        frozen: bool,
        mute: bool,
        /// Не поворачивает; трогает всё время.
        lazy: bool,
        restless: bool,
        /// Состояние в пакете позы и сила сигнала, дБм.
        state: u8,
        signal: i32,
        /// Поднимет раньше просьбы — на толчке моторчика; один раз.
        hasty: bool,
        /// Столько первых просьб толкнуть до датчика не дошло.
        deaf: u32,
    }

    const FINE: Bench = Bench {
        zero: 3.0,
        noise: (0.08, 0.002),
        scale: 1.0,
        axes: [1.0; 3],
        motor: 0.3,
        rate: 211.0,
        drop_each: 0,
        lean: 0.0,
        millivolts: 3950,
        told: 0,
        frozen: false,
        mute: false,
        lazy: false,
        restless: false,
        state: 0,
        signal: -52,
        hasty: false,
        deaf: 0,
    };

    /// Рука: два раза по пол-оборота, вокруг `x` и `y`, и четверть вокруг `z`; между ними передышка.
    fn hand(second: f32) -> Vec3 {
        match second {
            1.0..3.0 => Vec3::new(90.0, 0.0, 0.0),
            3.5..5.5 => Vec3::new(0.0, 90.0, 0.0),
            6.0..7.0 => Vec3::new(0.0, 0.0, 90.0),
            _ => Vec3::default(),
        }
    }

    impl Bench {
        /// Вся проверка: строки JSON по порядку.
        fn examine(&self) -> Vec<Value> {
            let mut check = Check::new(self.told, 0);
            let (mut turn, mut seed, mut number, mut told) = (Quat::NONE, 1u32, 0u8, Vec::new());
            let (mut taken, mut lifted, mut pushed): (Option<f32>, Option<f32>, Option<f32>) = (None, None, None);
            let (mut hasty, mut deaf) = (self.hasty, self.deaf);
            let (mut rows, mut turns) = (Vec::new(), Vec::new());
            let mut chance = || {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 16) as f32 / 32768.0 - 1.0
            };
            for step in 1..(200.0 * self.rate) as u32 {
                let second = step as f32 / self.rate;
                let at_us = (f64::from(step) * 1e6 / f64::from(self.rate)) as i64;
                let mut spin = taken.filter(|_| !self.lazy).map_or(Vec3::default(), |from| hand(second - from));
                if let (true, Some(from)) = (hasty, lifted) {
                    // приподнял и положил обратно
                    spin.x = if second - from < 0.4 { 120.0 } else { -120.0 };
                    hasty = second - from < 0.8;
                }
                if let Some(axis) = spin.unit() {
                    turn = (turn * Quat::about(axis, radians(spin.norm()) / self.rate)).unit().unwrap();
                }
                let mut hiss = |much: f32| Vec3::new(chance(), chance(), chance()) * much;
                let shiver = if self.restless { 20.0 * (second * 9.0).sin() } else { 0.0 };
                let buzz = pushed.is_some_and(|from| second - from < 0.45);
                let felt = Vec3::new(spin.x * self.axes[0], spin.y * self.axes[1], spin.z * self.axes[2]);
                let gyro = felt + Vec3::new(self.zero + shiver, 0.0, 0.0) + hiss(self.noise.0);
                let accel = turn.up() * self.scale + hiss(if buzz { self.motor } else { self.noise.1 });
                let sample = Sample { gyro: gyro * radians(1.0), accel };
                rows.push(if self.frozen { [1, 2, 3, 0, 0, 2049] } else { sample.to_raw() });
                turns.push(turn);
                if rows.len() == 8 {
                    number = number.wrapping_add(1);
                    let clock = u32::MAX - 50_000; // часы вот-вот пойдут по второму кругу
                    let at = clock.wrapping_add((f64::from(step) * f64::from(TICKS) / f64::from(self.rate)) as u32);
                    let kept = self.drop_each == 0 || u32::from(number) % self.drop_each != 0;
                    if kept && !self.mute {
                        let head = RawHead { number, state: 0, count: 8, rate_hz: 208, at };
                        let mut out = [0; 244];
                        let size = write_raw(head, &rows, &mut out).unwrap();
                        check.raw(&out[..size], at_us);
                        let crooked = Quat::about(Vec3::new(1.0, 0.0, 0.0), radians(self.lean));
                        let turns: [Quat; TURNS] = std::array::from_fn(|place| crooked * turns[place * 2 + 1]);
                        let battery_mv = self.millivolts;
                        check.pose(&Pose { number, state: self.state, battery_mv, at, jolt_mg: 1000, turns }.write());
                    }
                    rows.clear();
                    turns.clear();
                }
                if step % 200 == 0 {
                    check.signal(self.signal + (step / 200 % 3) as i32);
                }
                if step % 20 == 0 {
                    for line in check.run(at_us) {
                        let line: Value = serde_json::from_str(&line).expect(&line);
                        let say = line["say"].as_str().unwrap_or("").to_owned();
                        match line["is"].as_str().unwrap() {
                            "ask" if say.starts_with("Возьми") => taken = Some(second),
                            "push" => {
                                lifted.get_or_insert(second);
                                pushed = if deaf == 0 { Some(second) } else { None };
                                deaf = deaf.saturating_sub(1);
                            }
                            _ => {}
                        }
                        told.push(line);
                    }
                    if told.last().is_some_and(|line| line["is"] == "checked") {
                        return told;
                    }
                }
            }
            panic!("проверка не кончилась: {told:?}");
        }

        /// Чем кончилось: в порядке ли и что именно нет.
        fn verdict(&self) -> (bool, Vec<String>) {
            let last = self.examine().pop().unwrap();
            println!("{last}");
            let rows = last["rows"].as_array().unwrap();
            let bad = rows.iter().filter(|row| row["well"] == false).map(|row| row["say"].as_str().unwrap().to_owned());
            (last["well"] == true, bad.collect())
        }
    }

    #[test]
    fn a_sound_sensor_passes_and_the_person_is_told_what_to_do() {
        let told = FINE.examine();
        let asked: Vec<_> =
            told.iter().filter(|line| line["is"] == "ask").map(|line| line["say"].as_str().unwrap()).collect();
        assert_eq!(asked, ["Положи датчик на стол и не трогай.", "Возьми в руку и поверни вверх всеми боками."]);
        let left: Vec<_> =
            told.iter().filter(|line| line["is"] == "left").map(|line| line["say"].as_str().unwrap()).collect();
        assert_eq!(left, ["8", "7", "6", "5", "4", "3", "2", "1", "0", "0 из 3", "1 из 3", "2 из 3", "3 из 3"]);
        let last = told.last().unwrap();
        assert_eq!((&last["well"], last["say"].as_str()), (&Value::Bool(true), Some("Датчик в порядке.")));
        let rows: Vec<_> = last["rows"].as_array().unwrap().iter().map(|row| row["say"].as_str().unwrap()).collect();
        println!("{rows:#?}");
        assert!(rows[0].starts_with("Отсчётов в секунду — 211") && rows[1] == "Акселерометр верный: лёжа — 1,00 g.");
        assert!(rows[2].starts_with("Гироскоп спокоен: ноль 3,0 °/с") && rows[5].starts_with("Радио: потерь нет"));
        assert!(rows[5].ends_with(", сигнал −51 дБм."), "{}", rows[5]);
        assert_eq!(rows[6], "Аккумулятор: 3,95 В, 75 %.");
        assert!(last["numbers"].as_str().unwrap().starts_with("rate=211."));
    }

    #[test]
    fn every_broken_part_is_named_and_only_it() {
        let faults = [
            (Bench { scale: 0.8, ..FINE }, "Акселерометр врёт: лёжа — 0,80 g."),
            (Bench { zero: 24.0, ..FINE }, "Гироскоп сбит: ноль 24,0 °/с"),
            (Bench { noise: (0.4, 0.002), ..FINE }, "Гироскоп шумит"),
            (Bench { rate: 150.0, ..FINE }, "Отсчётов в секунду — 150, по паспорту 208."),
            (Bench { axes: [1.0, 0.0, 1.0], ..FINE }, "Поворота вокруг оси y не чувствует."),
            (Bench { lean: 15.0, ..FINE }, "Поза ушла от отвеса на 15°."),
            (Bench { motor: 0.002, ..FINE }, "Моторчика не чувствую"),
            (Bench { drop_each: 10, ..FINE }, "Радио теряет 10 %"),
            (Bench { signal: -88, ..FINE }, "Радио еле слышно: рядом с телефоном −87 дБм"),
            (Bench { told: NO_WIRE, ..FINE }, "Провод INT1 не дошёл"),
            (Bench { millivolts: 2900, ..FINE }, "Аккумулятор: 2,90 В, 0 %."),
            (Bench { lazy: true, ..FINE }, "Его так и не повернули."),
        ];
        for (bench, expected) in faults {
            let (well, bad) = bench.verdict();
            assert!(!well && bad.len() == 1 && bad[0].starts_with(expected), "{expected}: {bad:?}");
        }
    }

    /// Хуже паспорт LSM6DS3 не разрешает: ±10 °/с по каждой оси и ±40 мг, да ещё пайка.
    #[test]
    fn the_worst_chip_the_datasheet_allows_is_a_sound_one() {
        for scale in [0.93, 1.07] {
            let (well, bad) = Bench { zero: 17.3, scale, ..FINE }.verdict();
            assert!(well, "{bad:?}");
        }
    }

    #[test]
    fn a_push_that_never_arrived_is_not_a_broken_wire() {
        let (well, bad) = Bench { deaf: 1, ..FINE }.verdict();
        assert!(well, "{bad:?}");
        assert!(Bench { deaf: 2, ..FINE }.verdict().1[0].starts_with("Моторчика не чувствую"));
    }

    #[test]
    fn a_dead_sensor_is_told_from_a_dead_radio() {
        assert_eq!(
            Bench { mute: true, ..FINE }.verdict().1,
            ["Датчик подключился и молчит: выключи его и включи снова."]
        );
        let sensor = Bench { told: NO_SENSOR, mute: true, ..FINE }.verdict().1;
        assert_eq!(sensor, ["Датчик движения не отвечает: проверь пайку гребёнки."]);
        let frozen = Bench { frozen: true, ..FINE }.verdict().1;
        assert_eq!(frozen, ["Датчик движения застыл: шлёт одно и то же число."]);
    }

    #[test]
    fn a_restless_hand_is_not_a_broken_sensor() {
        assert_eq!(Bench { restless: true, ..FINE }.verdict().1, ["Датчик так и не улёгся: его трогали или он шумит."]);
    }

    /// На старом датчике нет ни моторчика, ни измерения заряда: это не поломка.
    #[test]
    fn the_old_sensor_is_not_blamed_for_what_it_never_had() {
        let told = Bench { millivolts: 0, motor: 0.0, ..FINE }.examine();
        let last = told.last().unwrap();
        assert_eq!(last["well"], true, "{last}");
        assert!(!last.to_string().contains("оторчик") && !last.to_string().contains("Аккумулятор"));
    }

    /// Новый датчик прошили, а аккумулятора ещё нет: он в USB, и моторчик на нём уже проверить можно.
    #[test]
    fn a_new_sensor_without_a_battery_is_still_new() {
        let told = Bench { millivolts: 0, state: state::CHARGING, ..FINE }.examine();
        let last = told.last().unwrap().to_string();
        assert!(last.contains("Моторчик толкает.") && last.contains("в USB, заряда не видно"), "{last}");
    }

    #[test]
    fn lifted_too_early_it_is_asked_to_lie_again() {
        let told = Bench { hasty: true, motor: 0.0, ..FINE }.examine();
        let asked = told.iter().filter(|line| line["is"] == "ask").count();
        assert_eq!(asked, 3, "{told:?}"); // положи, положи снова, поверни
        let bad = told.last().unwrap()["rows"].as_array().unwrap().iter().filter(|row| row["well"] == false).count();
        assert_eq!(bad, 1, "рука — не моторчик: {told:?}");
    }

    #[test]
    fn one_lost_packet_is_not_a_fault() {
        let (well, _) = Bench { drop_each: 100, ..FINE }.verdict();
        assert!(well);
    }
}
