//! Каким вышел поворот: вела доска или скользила, вставал человек на смене канта или приседал. Видит это один телефон в кармане штанов.
//!
//! **Вела или скользила.** За дугу тело поворачивается на столько-то, путь — на столько-то. Поровну — доска едет, куда смотрит; тело
//! повернулось больше — остальное она проехала боком. Тело меряет гироскоп вокруг отвеса, путь — толчок вбок за дугу, делённый на скорость со
//! спутников: ни компас, ни их курс не нужны. Таз в дуге едет внутри, и его путь прямее, чем у доски, на пятую часть — прибавляем то, как
//! быстро он переваливает через доску. Чистую нитку от лёгкого подскальзывания так не отличить: бедро крутится меньше доски.
//!
//! **Вставал или приседал.** Бедро наклоняют двое: завал, который на смене канта на пятки и на носки ходит в разные стороны, и колено, которое
//! сгибается одинаково. Складываем две соседние смены канта — завал уходит, остаётся колено. По высоте таза судить нельзя: он и сам
//! поднимается на смене канта на десяток сантиметров, потому что человек выпрямляется из завала.
//!
//! **Таз восьмёркой.** Вбок бедро ходит раз за две дуги, а вдоль доски — раз за одну: после смены канта к носу, к концу дуги к хвосту.
//!
//! То же на питоне, по записи, — `phone/tools/turn_kinds.py`; сверка с правдой, двумя измеренными спусками, — `phone/tests/kind.rs`.

use crate::body::Side;
use crate::math::{degrees, radians, Vec3};

const G: f32 = 9.80665;
/// Помним по двадцатым секунды, мкс: тринадцать секунд — хватит на две самые длинные дуги.
const TICK_US: i64 = 50_000;
const TICK_S: f32 = 0.05;
const TICKS: usize = 256;
/// Поворот тела сглажен на столько двадцатых в обе стороны, когда ищем, где он сменил знак.
const CALM: i64 = 8;
/// О смене канта [`crate::turns`] узнаёт на столько позже: он сглаживает. Дальше стольких двадцатых от этого места её не ищем.
const HEARD: i64 = 7;
const NEAR: i64 = 16;
/// Дуга — это столько двадцатых от смены канта до смены; половина её — не меньше и не больше стольких.
const APART: core::ops::RangeInclusive<i64> = 14..=100;
const HALF: (i64, i64) = (10, 26);
/// Доска ложится плоско не раньше и не позже, чем через столько двадцатых после того, как тело начало поворачивать: обычно — через четверть
/// секунды.
const FLATS: core::ops::Range<i64> = -4..14;
/// Первые дуги ядро ещё присматривается, куда клонится телефон, и колено врёт вдвое: о нём молчим.
const FIRST: u8 = 5;
/// Путь меняет сторону позже тела, но не больше чем на столько двадцатых.
const LATEST: i64 = 10;
/// Спутники опаздывают на столько, мкс, — и молчат не дольше стольких, пока скорости ещё верим.
const SKY_LATE_US: i64 = 400_000;
const SKY_HELD_US: i64 = 2_500_000;
const SPEEDS: usize = 16;
/// Медленнее не едут, а ползут: угол пути по толчку уже не посчитать, м/с. Повернул меньше — едет прямо, рад.
const CRAWL: f32 = 1.0;
const STRAIGHT: f32 = 0.05;
/// От снега до телефона, м.
const HIP_M: f32 = 0.7;

/// Каким вышел поворот. Чего не видно — пусто: без спутников — пути, без новой дуги следом — ничего.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Kind {
    /// На сколько градусов повернулось тело и на сколько — путь доски. И какой ширины вышла дуга, м: режет доска только по своему вырезу.
    pub body: Option<f32>,
    pub path: Option<f32>,
    pub radius: Option<f32>,
    /// Насколько колено на смене канта согнуто больше, чем в дугах, °: присел — плюс, встал — минус. По двум сменам — на входе и на выходе, — и
    /// одна пара врёт градусов на девять: судить — по нескольким.
    pub bend: Option<f32>,
    /// На сколько секунд позже, чем начало поворачивать тело, доска легла плоско — и дальше на новый кант.
    pub late: Option<f32>,
    /// Таз восьмёркой: насколько бедро подалось к носу в первой половине дуги и к хвосту во второй, °. Наоборот — минус.
    pub eight: Option<f32>,
}

/// Вырез обычной доски, м: положенная на кант, она сама едет по такой дуге, а завалена — ещё туже.
const SIDECUT_M: f32 = 8.0;

impl Kind {
    /// На сколько градусов тело за дугу повернулось дальше, чем доска на канте повезла бы сама: столько он её докрутил. `lean` — завал, °.
    pub fn twisted(&self, lean: f32) -> Option<f32> {
        let (body, path, radius) = (self.body?, self.path?, self.radius?);
        let alone_m = SIDECUT_M * libm::cosf(radians(lean));
        Some(body - path * (radius / alone_m).min(1.0))
    }
}

/// Двадцатая доля секунды: какая по счёту, толчок вдоль земли, м/с, поворот тела, °, наклон бедра в ту сторону и к носу, °, — суммы и сколько
/// в них отсчётов.
#[derive(Clone, Copy, Debug)]
struct Tick {
    number: i64,
    push: [f32; 2],
    yaw: f32,
    lean: f32,
    along: f32,
    poses: u8,
}

const SILENT: Tick = Tick { number: -1, push: [0.0; 2], yaw: 0.0, lean: 0.0, along: 0.0, poses: 0 };

#[derive(Clone, Copy, Debug)]
pub struct Kinds {
    ticks: [Tick; TICKS],
    /// Последняя двадцатая, в которой толчок уже весь.
    pushed: i64,
    /// Скорость со спутников, м/с, и когда она пришла.
    speeds: [(i64, f32); SPEEDS],
    heard: usize,
    /// Сколько дуг уже видели с тех пор, как поехал.
    arcs: u8,
}

impl Default for Kinds {
    fn default() -> Self {
        Kinds { ticks: [SILENT; TICKS], pushed: -1, speeds: [(0, 0.0); SPEEDS], heard: 0, arcs: 0 }
    }
}

impl Kinds {
    /// Что тянет телефон, g, в земных осях: какие они вокруг отвеса, неважно, лишь бы стояли на месте. `seconds` — сколько это длилось.
    pub fn pushed(&mut self, at_us: i64, pull: Vec3, seconds: f32) {
        let tick = self.open(at_us);
        tick.push[0] += pull.x * G * seconds;
        tick.push[1] += pull.y * G * seconds;
        self.pushed = at_us.div_euclid(TICK_US) - 1;
    }

    /// Как тело поворачивает, °/с, и насколько бедро наклонено в ту сторону, °: влево — плюс. И насколько — к носу.
    pub fn posed(&mut self, at_us: i64, yaw: f32, [lean, along]: [f32; 2], seconds: f32) {
        let tick = self.open(at_us);
        tick.yaw += yaw * seconds;
        (tick.lean, tick.along, tick.poses) = (tick.lean + lean, tick.along + along, tick.poses + 1);
    }

    /// Человек не едет: куда клонится телефон, [`crate::sway`] узнает заново.
    pub fn forget(&mut self) {
        self.arcs = 0;
    }

    /// Скорость со спутников, м/с.
    pub fn rode(&mut self, at_us: i64, speed: f32) {
        self.speeds[self.heard % SPEEDS] = (at_us, speed);
        self.heard += 1;
    }

    fn open(&mut self, at_us: i64) -> &mut Tick {
        let number = at_us.div_euclid(TICK_US);
        let tick = &mut self.ticks[number.rem_euclid(TICKS as i64) as usize];
        if tick.number != number {
            *tick = Tick { number, ..SILENT };
        }
        tick
    }

    fn tick(&self, number: i64) -> Option<&Tick> {
        Some(&self.ticks[number.rem_euclid(TICKS as i64) as usize]).filter(|tick| tick.number == number)
    }

    /// Поворот кончился: в какую он был сторону и когда, по [`crate::turns`]. `heels` — с какой стороны пятки; у лыж их нет, и колена не видно.
    pub fn arc(&mut self, side: Side, from_us: i64, to_us: i64, heels: Option<Side>) -> Kind {
        let whole = self.change(from_us, side).zip(self.change(to_us, side.other()));
        let whole = whole.filter(|(entry, exit)| APART.contains(&(exit - entry)));
        self.arcs = self.arcs.saturating_add(1);
        // выход из дуги — это смена канта, которую он только что сделал
        let knee = whole.filter(|_| self.arcs > FIRST).and_then(|(entry, exit)| self.bend(entry, exit));
        let (bend, late) = knee.unzip();
        let eight = whole.zip(late).and_then(|((entry, exit), late)| {
            let flat = libm::roundf(late / TICK_S) as i64;
            self.eight(entry + flat, exit + flat)
        });
        let sign = if side == Side::Left { 1.0 } else { -1.0 };
        let body = whole.and_then(|(entry, exit)| {
            (entry..exit).try_fold(0.0, |sum, number| Some(sum + sign * self.tick(number)?.yaw))
        });
        let (path, radius) = whole.and_then(|(entry, exit)| self.path(entry, exit)).unzip();
        Kind {
            body,
            path,
            radius,
            bend: heels.and_then(|heels| Some(if heels == Side::Left { bend? } else { -bend? })),
            late,
            eight,
        }
    }

    /// Поворот тела, сглаженный в обе стороны, — всё равно, в каких единицах: нужен только знак.
    fn calm(&self, number: i64) -> Option<f32> {
        (-CALM..=CALM).try_fold(0.0, |sum, step| {
            let weight = (CALM + 1 - step.abs()) as f32;
            Some(sum + weight * self.tick(number + step)?.yaw)
        })
    }

    /// Когда тело начало поворачивать в эту сторону: ближе всего к тому, что услышал [`crate::turns`].
    fn change(&self, heard_us: i64, side: Side) -> Option<i64> {
        let middle = heard_us.div_euclid(TICK_US) - HEARD;
        let sign = if side == Side::Left { 1.0 } else { -1.0 };
        let turns = |number: i64| self.calm(number).map(|yaw| yaw * sign);
        let starts = |number: &i64| matches!((turns(number - 1), turns(*number)), (Some(was), Some(now)) if was <= 0.0 && now > 0.0);
        (middle - NEAR..=middle + NEAR).filter(starts).min_by_key(|number| (number - middle).abs())
    }

    /// Наклон бедра в эту двадцатую, °: снег дрожит, поэтому вместе с соседними.
    fn lean(&self, number: i64) -> Option<f32> {
        let of = |number: i64| {
            let tick = self.tick(number).filter(|tick| tick.poses > 0)?;
            Some(tick.lean / f32::from(tick.poses))
        };
        Some((of(number - 1)? + 2.0 * of(number)? + of(number + 1)?) / 4.0)
    }

    /// Две соседние смены канта: насколько колено на них согнуто больше, чем посреди дуг перед ними, °, и на сколько секунд позже поворота тела
    /// доска легла плоско. Плоская она там, где бедро на обеих сменах наклонено одинаково. Дуги перед двумя сменами — те же, что после: одна на
    /// пятках, одна на носках, — а ждать того, что после, незачем.
    fn bend(&self, one: i64, other: i64) -> Option<(f32, f32)> {
        // завал на двух сменах — в разные стороны, и в сумме его нет
        let knee = |step: i64| Some((self.lean(one + step)? + self.lean(other + step)?) / 2.0);
        let gap = |step: i64| Some((self.lean(one + step)? - self.lean(other + step)?).abs());
        let (_, flat) = FLATS.filter_map(|step| Some((gap(step)?, step))).min_by(|a, b| a.0.total_cmp(&b.0))?;
        let half = ((other - one) / 2).clamp(HALF.0, HALF.1);
        Some((knee(flat)? - knee(flat - half)?, flat as f32 * TICK_S))
    }

    /// Дуга от плоской доски до плоской: насколько бедро подаётся к носу в первой её половине и к хвосту во второй, °. Вбок оно ходит раз за две
    /// дуги, вдоль — раз за одну: вместе выходит восьмёрка. Сам склон — доска смотрит то вниз, то поперёк — добавляет сюда треть градуса.
    fn eight(&self, entry: i64, exit: i64) -> Option<f32> {
        let along = |number: i64| {
            let tick = self.tick(number).filter(|tick| tick.poses > 0)?;
            Some(tick.along / f32::from(tick.poses))
        };
        // последняя двадцатая-другая может быть ещё не видна
        let known = (entry..exit).map_while(along).count() as i64;
        if exit - known > entry + 2 {
            return None;
        }
        let lasts = (exit - entry) as f32;
        let sum = (entry..entry + known).filter_map(|number| {
            let share = ((number - entry) as f32 + 0.5) / lasts;
            Some(along(number)? * libm::sinf(share * core::f32::consts::TAU))
        });
        Some(2.0 * sum.sum::<f32>() / known as f32)
    }

    /// Как быстро бедро переваливает через доску, рад/с: полсекунды вокруг смены канта, сколько из них уже видно.
    fn rolls(&self, change: i64) -> Option<f32> {
        let steps =
            (change - 5..change + 5).filter_map(|number| Some((self.lean(number + 1)? - self.lean(number)?).abs()));
        let (sum, count) = steps.fold((0.0, 0), |(sum, count), step| (sum + step, count + 1));
        (count >= 4).then(|| radians(sum / count as f32 / TICK_S))
    }

    /// На сколько градусов доска повернула свой путь между двумя сменами канта и какой ширины вышла дуга, м.
    fn path(&self, entry: i64, exit: i64) -> Option<(f32, f32)> {
        // толчок за дугу считаем там, где он больше всего: путь меняет сторону чуть позже тела
        let gain = |later: i64| {
            let sum = (entry + later..exit + later).try_fold([0.0; 2], |[x, y], number| {
                let push = self.tick(number)?.push;
                Some([x + push[0], y + push[1]])
            })?;
            Some((libm::hypotf(sum[0], sum[1]), later))
        };
        let known = (0..LATEST).filter(|later| exit + later <= self.pushed);
        let (gained, later) = known.filter_map(gain).max_by(|a, b| a.0.total_cmp(&b.0))?;
        let rolls = self.rolls(entry + later)?;
        let gained = gained + HIP_M * (rolls + self.rolls(exit + later).unwrap_or(rolls));
        let (before, after) = (self.speed(entry + later)?, self.speed(exit + later)?);
        let sine = (gained * gained - (after - before) * (after - before)) / (4.0 * before * after);
        let turned = 2.0 * libm::asinf(libm::sqrtf(sine.clamp(0.0, 1.0)));
        let passed = (before + after) / 2.0 * (exit - entry) as f32 * TICK_S;
        Some((degrees(turned), passed / turned.max(STRAIGHT)))
    }

    /// Скорость в эту двадцатую, м/с, — с поправкой на то, что спутники опаздывают.
    fn speed(&self, number: i64) -> Option<f32> {
        let at_us = number * TICK_US + SKY_LATE_US;
        let mut after: Option<(i64, f32)> = None;
        for back in 1..=self.heard.min(SPEEDS) {
            let (time, speed) = self.speeds[(self.heard - back) % SPEEDS];
            if time <= at_us {
                let speed = match after {
                    Some((next, faster)) if next - time <= SKY_HELD_US => {
                        speed + (faster - speed) * ((at_us - time) as f32 / (next - time) as f32)
                    }
                    _ if at_us - time <= SKY_HELD_US => speed,
                    _ => return None,
                };
                return (speed >= CRAWL).then_some(speed);
            }
            after = Some((time, speed));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f32::consts::PI;

    const SPEED: f32 = 7.5;
    const LASTS: f32 = 1.8;
    const LEG: f32 = HIP_M;

    /// Ездок с телефоном на бедре: путь ходит на 40° туда-сюда, тело — в `1 + extra` раз шире, колено на смене канта согнуто на `work`° больше, чем в
    /// дугах, а таз ходит восьмёркой на `tip`°. Чем вышли дуги с шестнадцатой секунды по тридцать вторую; `sky` — слышны ли спутники.
    fn rode(extra: f32, work: f32, tip: f32, sky: bool) -> Kind {
        let phase = |t: f32| PI * t / LASTS;
        let way = |t: f32| radians(20.0) * libm::sinf(phase(t)); // влево — плюс
        let lean = |t: f32| {
            let rate = (way(t + 0.01) - way(t - 0.01)) / 0.02;
            libm::atanf(SPEED * rate / G)
        };
        // таз — внутри дуги: вбок от доски на столько, насколько завалился; его скорость
        let hip = |t: f32| [libm::cosf(way(t)), libm::sinf(way(t))].map(|part| part * SPEED);
        let aside = |t: f32| LEG * libm::sinf(lean(t));
        let speed = |t: f32| {
            let (along, across) = (hip(t), (aside(t + 0.01) - aside(t - 0.01)) / 0.02);
            [along[0] - across * libm::sinf(way(t)), along[1] + across * libm::cosf(way(t))]
        };
        let knee = |t: f32| 45.0 - work / 2.0 * libm::cosf(2.0 * phase(t));
        // смена канта — на половине дуги
        let eight = |t: f32| tip * libm::sinf((t / LASTS - 0.5) * 2.0 * PI);
        let (mut kinds, mut sum, mut count) = (Kinds::default(), [0.0; 6], [0.0_f32; 6]);
        for step in 0..3400 {
            let (at_us, t) = (i64::from(step) * 10_000, step as f32 / 100.0);
            let (now, next) = (speed(t), speed(t + 0.01));
            let pull = Vec3::new((next[0] - now[0]) / 0.01 / G, (next[1] - now[1]) / 0.01 / G, 1.0);
            kinds.pushed(at_us, pull, 0.01);
            if step % 2 == 0 {
                let yaw = degrees((way(t + 0.02) - way(t)) / 0.02) * (1.0 + extra);
                // пятки слева, и согнутое колено валит бедро к ним
                kinds.posed(at_us, yaw, [degrees(lean(t)) + knee(t), eight(t)], 0.02);
            }
            if sky && step % 100 == 0 {
                kinds.rode(at_us, SPEED);
            }
            // о смене канта ядро услышит на треть секунды позже
            let arc = (t / LASTS - 0.5) as i32;
            if (t / LASTS - 0.5 - arc as f32) * LASTS < 0.0099 && t > 10.0 {
                let heard = |number: f32| ((number + 0.5) * LASTS * 1e6) as i64 + 350_000;
                // нынешняя дуга ещё не кончилась, а позапрошлая — в ту же сторону
                let side = if arc % 2 == 0 { Side::Right } else { Side::Left };
                let kind = kinds.arc(side, heard(arc as f32 - 2.0), heard(arc as f32 - 1.0), Some(Side::Left));
                if t > 16.0 {
                    let numbers = [kind.body, kind.path, kind.bend, kind.late, kind.radius, kind.eight];
                    for (at, value) in numbers.into_iter().enumerate() {
                        if let Some(value) = value {
                            (sum[at], count[at]) = (sum[at] + value, count[at] + 1.0);
                        }
                    }
                }
            }
        }
        let mean = |at: usize| (count[at] > 5.0).then(|| sum[at] / count[at]);
        Kind { body: mean(0), path: mean(1), bend: mean(2), late: mean(3), radius: mean(4), eight: mean(5) }
    }

    fn near(value: Option<f32>, wanted: f32, by: f32) -> bool {
        value.is_some_and(|value| (value - wanted).abs() <= by)
    }

    #[test]
    fn a_board_that_slides_turns_the_body_more_than_the_path() {
        for (extra, body) in [(0.0, 40.0), (0.5, 60.0), (1.5, 100.0)] {
            let kind = rode(extra, 0.0, 0.0, true);
            assert!(near(kind.body, body, 2.0) && near(kind.path, 40.0, 3.0), "{extra}: {kind:?}");
            assert!(near(kind.radius, SPEED * LASTS / radians(40.0), 1.5), "{extra}: {kind:?}");
        }
    }

    /// Повернул доску туже, чем она на канте умеет, — значит, крутил, хотя путь и тело сошлись.
    #[test]
    fn a_pivot_is_not_a_carve() {
        let kind = |body: f32, path: f32, radius: f32| Kind {
            body: Some(body),
            path: Some(path),
            radius: Some(radius),
            ..Kind::default()
        };
        assert!(near(kind(40.0, 42.0, 20.0).twisted(25.0), -2.0, 0.1)); // ведёт широкой дугой
        assert!(near(kind(60.0, 60.0, 4.0).twisted(10.0), 30.0, 1.0)); // топчется на месте
        assert!(near(kind(90.0, 95.0, 5.0).twisted(52.0), -5.0, 1.0)); // лёг глубоко: ему и туже можно
        assert_eq!(Kind { path: None, ..kind(40.0, 0.0, 9.0) }.twisted(0.0), None);
    }

    #[test]
    fn getting_up_is_told_from_sitting_down() {
        for work in [-30.0, 0.0, 30.0] {
            let kind = rode(0.5, work, 0.0, true);
            assert!(near(kind.bend, work, 5.0) && near(kind.late, 0.0, 0.1), "{work}: {kind:?}");
        }
    }

    #[test]
    fn the_figure_of_eight_has_its_direction() {
        for tip in [-5.0, 0.0, 5.0] {
            let kind = rode(0.5, 0.0, tip, false);
            assert!(near(kind.eight, tip, 1.0), "{tip}: {kind:?}");
        }
    }

    #[test]
    fn without_satellites_the_path_is_unknown_and_the_knee_is_not() {
        let kind = rode(0.5, 30.0, 0.0, false);
        assert!(kind.path.is_none() && near(kind.body, 60.0, 3.0) && near(kind.bend, 30.0, 5.0), "{kind:?}");
    }

    #[test]
    fn nothing_heard_is_nothing_told() {
        assert_eq!(Kinds::default().arc(Side::Left, 5_000_000, 7_000_000, Some(Side::Left)), Kind::default());
    }
}
