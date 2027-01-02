//! Что подсказать и когда промолчать.
//!
//! Правила — таблица: в какой момент, какое число, каким ему быть. Хороший тренер говорит одно за раз: выбирает главное,
//! ждёт, пока выйдет, хвалит и только потом берётся за следующее. Не выходит с трёх раз — оставляет до конца спуска.

use crate::body::{mean, Pose, Side};

/// Чем занят человек.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sport {
    Board,
    Ski,
    Squat,
}

/// Когда смотреть на число: в глубине поворота или в самом низу приседания.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// На пятках и на носках — доска.
    Heel,
    Toe,
    /// Влево и вправо — лыжи.
    Left,
    Right,
    Turn,
    Rep,
}

/// Числа, по которым судят. Углы — от того, как человек стоял на примерке, °.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Mark {
    /// Сгиб колен, среднее двух ног.
    Knee,
    /// Насколько одно колено согнуто больше другого.
    KneeGap,
    /// Сложился в поясе: таз согнут сильнее, чем колени.
    Waist,
    /// Наклон спины вперёд.
    Back,
    /// Куда ушёл вес с середины стоп, см: вперёд — плюс.
    Weight,
    /// Насколько голени стоят не вместе.
    ShinGap,
    /// Поднята рука: на доске — задняя, на лыжах — та, что ниже.
    Arm,
    /// Бедро от стойки: 90 — параллельно полу.
    Thigh,
    /// Насколько эта дуга длится дольше прошлой, в другую сторону, %: 100 — поровну. Видно и одному датчику.
    Arc,
    /// Насколько на входе в неё трясёт сильнее, чем посреди прошлой, %: 100 — поровну. Видно одному телефону.
    Rough,
    /// Насколько всё тело завалилось в поворот, ° — по одному датчику, как бы он ни лежал ([`crate::sway`]).
    Lean,
    /// То же против прошлой дуги, в другую сторону, %: 100 — поровну.
    LeanShare,
    /// Ангуляция: насколько доска стоит на канте круче, чем наклонены голени, °. Нужен датчик на доске.
    Angle,
    /// Насколько колено на смене канта согнуто больше, чем в дуге, °: присел — плюс, встал — минус ([`crate::kind`]).
    Bend,
    /// На сколько градусов тело за дугу повернулось дальше, чем доска на канте повезла бы сама: столько он её докрутил.
    Slip,
    /// Ширина дуги, м: радиус, в среднем за неё.
    Radius,
    /// Таз восьмёркой: насколько бедро подалось к носу в начале дуги и к хвосту к её концу, °.
    Eight,
}

pub const MARKS: usize = 17;

impl Mark {
    /// Число всей дуги, а не позы в её глубине: такие стоят в конце.
    fn of_arc(self) -> bool {
        self as usize >= Mark::Arc as usize && self != Mark::Angle
    }
}

/// Числа одного момента.
pub type Marks = [Option<f32>; MARKS];

const ALL: [Mark; MARKS] = [
    Mark::Knee,
    Mark::KneeGap,
    Mark::Waist,
    Mark::Back,
    Mark::Weight,
    Mark::ShinGap,
    Mark::Arm,
    Mark::Thigh,
    Mark::Arc,
    Mark::Rough,
    Mark::Lean,
    Mark::LeanShare,
    Mark::Angle,
    Mark::Bend,
    Mark::Slip,
    Mark::Radius,
    Mark::Eight,
];

/// Все числа позы. `front` — какая нога впереди на доске.
pub fn marks(pose: &Pose, sport: Sport, front: Side) -> Marks {
    let both = |of: &dyn Fn(Side) -> Option<f32>| mean(of(Side::Left), of(Side::Right));
    let gap = |of: &dyn Fn(Side) -> Option<f32>| Some((of(Side::Left)? - of(Side::Right)?).abs());
    ALL.map(|mark| match mark {
        Mark::Knee => both(&|side| pose.knee(side)),
        Mark::KneeGap => gap(&|side| pose.knee(side)),
        Mark::Waist => pose.waist(),
        Mark::Back => pose.back(),
        Mark::Weight => pose.weight().filter(|_| sport == Sport::Ski), // мерка — жёсткий ботинок
        Mark::ShinGap => gap(&|side| Some(pose.shank(side)?.right)),
        Mark::Arm if sport == Sport::Board => pose.arm(front.other()),
        Mark::Arm => match (pose.arm(Side::Left), pose.arm(Side::Right)) {
            (Some(left), Some(right)) => Some(left.min(right)),
            (one, other) => one.or(other),
        },
        Mark::Thigh => both(&|side| Some(-pose.thigh(side)?.forward)),
        Mark::Angle => pose.angulation(),
        _ => None, // это числа всей дуги, а не позы
    })
}

/// Каким числу быть.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Need {
    AtLeast(f32),
    AtMost(f32),
}

impl Need {
    pub fn met(self, value: f32) -> bool {
        match self {
            Need::AtLeast(least) => value >= least,
            Need::AtMost(most) => value <= most,
        }
    }
}

/// Правило и слова к нему: попросить и похвалить.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    pub name: &'static str,
    pub when: When,
    pub mark: Mark,
    pub need: Need,
    pub ask: &'static str,
    pub praise: &'static str,
}

const fn rule(name: &'static str, when: When, mark: Mark, need: Need, ask: &'static str, praise: &'static str) -> Rule {
    Rule { name, when, mark, need, ask, praise }
}

/// Правила по порядку важности. Пороги — по разбору роликов со склона, учебникам и углам двух настоящих спусков
/// (`sim/tests/slalom.rs`): профи и опытного любителя тренер не одёргивает. Тряска — по пяти живым записям, 1410 дуг: на входе
/// вдвое сильнее, чем посреди прошлой дуги, на носках трясло одну из двадцати пяти, на пятках — четыре из десяти. Но если человек
/// садился на них мягко — одну из шести, а если сразу всем весом — две из трёх: оттого и «садись мягче».
pub const BOARD: &[Rule] = &[
    rule("колени на пятках", When::Heel, Mark::Knee, Need::AtLeast(35.0), "Ниже. Сядь на стул.", "Вот так, сидишь."),
    rule("задняя рука", When::Turn, Mark::Arm, Need::AtMost(55.0), "Рука. К бедру.", "Рука на месте."),
    rule("таз на носках", When::Toe, Mark::Waist, Need::AtMost(45.0), "Таз вперёд.", "Хорошо, таз над доской."),
    rule("колени на носках", When::Toe, Mark::Knee, Need::AtLeast(35.0), "Мягче колени.", "Колени работают."),
    rule(
        "мягкий вход на пятки",
        When::Heel,
        Mark::Rough,
        Need::AtMost(200.0),
        "На пятках трясёт. Садись мягче.",
        "Вот, не трясёт.",
    ),
    rule("дуга на пятках", When::Heel, Mark::Arc, Need::AtLeast(60.0), "На пятках держи дольше.", "Дуги ровные."),
    rule("дуга на носках", When::Toe, Mark::Arc, Need::AtLeast(60.0), "На носках держи дольше.", "Дуги ровные."),
    // на двух живых спусках, где стороны ровные, мельче трёх пятых прошлой — одна дуга из шестидесяти
    rule(
        "завал на пятках",
        When::Heel,
        Mark::LeanShare,
        Need::AtLeast(60.0),
        "На пятках ложись смелее.",
        "Завал ровный.",
    ),
    rule(
        "завал на носках",
        When::Toe,
        Mark::LeanShare,
        Need::AtLeast(60.0),
        "На носках ложись смелее.",
        "Завал ровный.",
    ),
];

/// Пороги — по двенадцати инструкторам, снятым на склоне (`sim/tests/ski.rs`): ни в одном виде поворотов тренер их не
/// одёргивает. Руки — «кисти чуть выше пояса, локти не дальше груди» (PSIA, США): предплечье лежит почти ровно. Дуги — по
/// 1676 парам поворотов SkiC-LSTM: у умеющих короче трёх пятых прошлой одна из двадцати.
pub const SKI: &[Rule] = &[
    rule("вес впереди", When::Turn, Mark::Weight, Need::AtLeast(-20.0), "Голенью в ботинок.", "Да, стоишь впереди."),
    rule("ноги вместе", When::Turn, Mark::ShinGap, Need::AtMost(20.0), "Обе ноги на кант.", "Ноги идут вместе."),
    rule("колени", When::Turn, Mark::Knee, Need::AtLeast(10.0), "Мягче колени.", "Колени работают."),
    rule("руки", When::Turn, Mark::Arm, Need::AtLeast(55.0), "Руки вперёд.", "Руки на месте."),
    rule("дуга влево", When::Left, Mark::Arc, Need::AtLeast(60.0), "Влево веди дольше.", "Дуги ровные."),
    rule("дуга вправо", When::Right, Mark::Arc, Need::AtLeast(60.0), "Вправо веди дольше.", "Дуги ровные."),
];

pub const SQUAT: &[Rule] = &[
    rule("спина", When::Rep, Mark::Back, Need::AtMost(45.0), "Спину ровнее.", "Спина ровная."),
    rule("глубина", When::Rep, Mark::Thigh, Need::AtLeast(80.0), "Глубже.", "Глубина есть."),
    rule(
        "поровну на ноги",
        When::Rep,
        Mark::KneeGap,
        Need::AtMost(12.0),
        "Поровну на обе ноги.",
        "Ноги работают ровно.",
    ),
];

/// То же, когда смотрит камера. Кадров в секунду мало, самый низ попадает между ними, и угол она меряет с ошибкой в несколько градусов:
/// пороги мягче. Ноги порознь так точно ей не видно.
pub const SQUAT_SEEN: &[Rule] = &[
    rule("спина", When::Rep, Mark::Back, Need::AtMost(50.0), "Спину ровнее.", "Спина ровная."),
    rule("глубина", When::Rep, Mark::Thigh, Need::AtLeast(75.0), "Глубже.", "Глубина есть."),
];

/// Человек выбрал, что оттачивать, — и тренер просит только об этом. Мягко на пятки: в первый день на склоне ровными так были две мягких дуги из
/// трёх и одна жёсткая из шести.
pub const HEELS: &[Rule] = &[rule(
    "мягкий вход на пятки",
    When::Heel,
    Mark::Rough,
    Need::AtMost(150.0),
    "На пятках трясёт. Садись мягче.",
    "Вот, не трясёт.",
)];

/// Горизонтальная работа: таз ходит восьмёркой, вбок — с канта на кант, вдоль доски — к носу и к хвосту за каждую дугу. Понемногу так выходит само,
/// на три с половиной градуса; порог — чуть дальше, на пробу.
pub const EIGHT: &[Rule] = &[
    rule(
        "восьмёрка на пятках",
        When::Heel,
        Mark::Eight,
        Need::AtLeast(4.5),
        "На пятках — таз к носу доски.",
        "Вот, восьмёрка.",
    ),
    rule(
        "восьмёрка на носках",
        When::Toe,
        Mark::Eight,
        Need::AtLeast(4.5),
        "На носках — таз к носу доски.",
        "Вот, восьмёрка.",
    ),
];

/// Разгрузка вверх и вниз. Ездок, который на смене канта разгибает колено на тридцать градусов, даёт на телефоне 18, на сорок пять — 26; а сами собой
/// ноги за день на склоне дальше двенадцати ходили раз из десяти. Нарочно это ещё никто не показывал (#53): порог — на пробу.
pub const UP: &[Rule] = &[rule(
    "разгрузка вверх",
    When::Turn,
    Mark::Bend,
    Need::AtMost(-12.0),
    "Вставай на смене канта.",
    "Вот, встал — и перекинул.",
)];
pub const DOWN: &[Rule] = &[rule(
    "разгрузка вниз",
    When::Turn,
    Mark::Bend,
    Need::AtLeast(12.0),
    "Присядь на смене канта.",
    "Да, снизу перекинул.",
)];

/// Карвинг: доску не крутят, она режет дугу сама, не шире своего выреза, — у обычной он метров восемь-девять, и ещё немного уходит на смену канта.
/// За день обычного катания так выходила одна дуга из десяти. Чистую нитку от лёгкого подскальзывания телефон не отличает. Нужны спутники.
pub const CARVE: &[Rule] = &[
    rule(
        "доска ведёт",
        When::Turn,
        Mark::Slip,
        Need::AtMost(15.0),
        "Не крути доску. Ляг и жди.",
        "Ведёт, не скользит.",
    ),
    rule("дуга по вырезу", When::Turn, Mark::Radius, Need::AtMost(11.0), "Ложись на кант глубже.", "Вот, по вырезу."),
];

/// Карвинг с разгрузкой: и доска ведёт, и на смене канта встал или присел. Само собой за день так вышла одна дуга из трёхсот и восемь.
pub const CARVE_UP: &[Rule] = &[CARVE[0], CARVE[1], UP[0]];
pub const CARVE_DOWN: &[Rule] = &[CARVE[0], CARVE[1], DOWN[0]];

/// Укладка: телом почти на снег. У любителя середина завала — 31°, и глубже сорока пяти сами собой ложились пять дуг из ста; у фанкарверов — за
/// шестьдесят. Порог — на пробу.
pub const LAY: &[Rule] =
    &[rule("укладка", When::Turn, Mark::Lean, Need::AtLeast(45.0), "Ложись в дугу глубже.", "Вот это лёг.")];

/// Правил ни в одной таблице не больше.
pub const RULES: usize = 10;

/// Что человек оттачивает на доске.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drill {
    Heels,
    Eight,
    Up,
    Down,
    Carve,
    CarveUp,
    CarveDown,
    Lay,
}

impl Drill {
    pub const ALL: [Drill; 8] = [
        Drill::Heels,
        Drill::Eight,
        Drill::Up,
        Drill::Down,
        Drill::Carve,
        Drill::CarveUp,
        Drill::CarveDown,
        Drill::Lay,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Drill::Heels => "мягкий вход на пятки",
            Drill::Eight => "таз восьмёркой",
            Drill::Up => "разгрузка вверх",
            Drill::Down => "разгрузка вниз",
            Drill::Carve => "карвинг",
            Drill::CarveUp => "карвинг с разгрузкой вверх",
            Drill::CarveDown => "карвинг с разгрузкой вниз",
            Drill::Lay => "укладка",
        }
    }

    pub fn rules(self) -> &'static [Rule] {
        match self {
            Drill::Heels => HEELS,
            Drill::Eight => EIGHT,
            Drill::Up => UP,
            Drill::Down => DOWN,
            Drill::Carve => CARVE,
            Drill::CarveUp => CARVE_UP,
            Drill::CarveDown => CARVE_DOWN,
            Drill::Lay => LAY,
        }
    }

    /// Слышно по тому, как трясёт: на мягком снегу судить не по чему.
    pub fn by_ear(self) -> bool {
        self == Drill::Heels
    }
}

impl Sport {
    pub fn rules(self) -> &'static [Rule] {
        match self {
            Sport::Board => BOARD,
            Sport::Ski => SKI,
            Sport::Squat => SQUAT,
        }
    }
}

/// Между любыми двумя подсказками, мкс.
const QUIET_US: i64 = 5_000_000;
/// Ту же просьбу — не раньше, мкс.
const SAME_US: i64 = 15_000_000;
/// Из скольких последних раз и сколько плохих — повод просить; сколько хороших подряд — повод хвалить. Дуги и у мастера
/// неровны: одна короткая или тряская — ещё не привычка, и просить о них с двух раз — каждый второй раз зря.
const LOOK: (u32, u32) = (3, 2);
const LOOK_AT_ARCS: (u32, u32) = (4, 3);
const GOOD: u32 = 2;
/// Просить одно и то же — не больше стольких раз за спуск, даже если между просьбами выходило: живой тренер не бубнит.
const TRIES: u8 = 3;

/// Как дела с одним правилом.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    pub seen: u16,
    pub good: u16,
    /// Последние разы, младший бит — последний; единица — плохо.
    past: u8,
    asked: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct Coach {
    rules: &'static [Rule],
    tallies: [Tally; RULES],
    /// Над чем работаем.
    focus: Option<usize>,
    said_us: i64,
    asked_us: i64,
}

impl Coach {
    pub fn new(sport: Sport) -> Self {
        Self::by(sport.rules())
    }

    pub fn by(rules: &'static [Rule]) -> Self {
        Coach { rules, tallies: [Tally::default(); RULES], focus: None, said_us: -QUIET_US, asked_us: -SAME_US }
    }

    /// Постоял и поехал дальше, а спуск всё тот же: что выходит, считаем заново, а сколько раз просили — помним.
    pub fn onward(&mut self) {
        self.focus = None;
        for tally in &mut self.tallies {
            *tally = Tally { asked: tally.asked, ..Tally::default() };
        }
    }

    /// Можно ли сказать что-то кроме правил: молчим ли уже столько. Можно — значит, уже говорят.
    pub fn quiet(&mut self, at_us: i64, for_us: i64) -> bool {
        let quiet = at_us - self.said_us >= for_us;
        if quiet {
            self.said_us = at_us;
        }
        quiet
    }

    /// Момент настал: числа — и что сказать, если пора.
    pub fn look(&mut self, at_us: i64, whens: &[When], marks: &Marks) -> Option<&'static str> {
        let mut fresh = [None; RULES];
        for (place, rule) in self.rules.iter().enumerate() {
            let Some(value) = marks[rule.mark as usize].filter(|_| whens.contains(&rule.when)) else { continue };
            let met = rule.need.met(value);
            let tally = &mut self.tallies[place];
            tally.seen += 1;
            tally.good += u16::from(met);
            tally.past = tally.past << 1 | u8::from(!met);
            fresh[place] = Some(met);
        }
        if at_us - self.said_us < QUIET_US {
            return None;
        }
        let said = self.working(at_us, &fresh).or_else(|| self.choose(at_us, &fresh))?;
        self.said_us = at_us;
        Some(said)
    }

    /// Вышло ли всё, о чём просит таблица. Хотя бы об одном судить не по чему — пусто: полдела за дело не считаем.
    pub fn met(&self, whens: &[When], marks: &Marks) -> Option<bool> {
        let mut asked = self.rules.iter().filter(|rule| whens.contains(&rule.when)).peekable();
        asked.peek()?;
        asked.try_fold(true, |all, rule| Some(rule.need.met(marks[rule.mark as usize]?) && all))
    }

    /// То, над чем работаем: вышло — похвалить, нет — напомнить или оставить.
    fn working(&mut self, at_us: i64, fresh: &[Option<bool>; RULES]) -> Option<&'static str> {
        let place = self.focus?;
        let met = fresh[place]?;
        let tally = &mut self.tallies[place];
        if met {
            if tally.past & ((1 << GOOD) - 1) == 0 {
                self.focus = None;
                return Some(self.rules[place].praise);
            }
            return None;
        }
        if at_us - self.asked_us < SAME_US {
            return None;
        }
        if tally.asked >= TRIES {
            self.focus = None;
            return None;
        }
        tally.asked += 1;
        self.asked_us = at_us;
        Some(self.rules[place].ask)
    }

    /// Главное из того, что не выходит. Пока над чем-то работаем — ничего.
    fn choose(&mut self, at_us: i64, fresh: &[Option<bool>; RULES]) -> Option<&'static str> {
        if self.focus.is_some() {
            return None;
        }
        let place = (0..self.rules.len()).find(|&place| {
            let tally = &self.tallies[place];
            let (look, bad) = if self.rules[place].mark.of_arc() { LOOK_AT_ARCS } else { LOOK };
            let seen = (tally.past & ((1 << look) - 1)).count_ones();
            fresh[place] == Some(false) && tally.asked < TRIES && seen >= bad
        })?;
        self.focus = Some(place);
        self.tallies[place].asked += 1;
        self.asked_us = at_us;
        Some(self.rules[place].ask)
    }

    /// Как дела с каждым правилом, по порядку таблицы.
    pub fn tallies(&self) -> &[Tally; RULES] {
        &self.tallies
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heel(knee: f32) -> Marks {
        let mut marks = [None; MARKS];
        marks[Mark::Knee as usize] = Some(knee);
        marks
    }

    /// Поворот на пятках раз в 4 с: что сказано на каждом.
    fn ride<const N: usize>(knees: [f32; N]) -> [Option<&'static str>; N] {
        let mut coach = Coach::new(Sport::Board);
        let mut number = 0;
        knees.map(|knee| {
            number += 1;
            coach.look(number * 4_000_000, &[When::Heel, When::Turn], &heel(knee))
        })
    }

    #[test]
    fn a_short_arc_or_two_is_not_a_habit() {
        let mut coach = Coach::new(Sport::Board);
        let mut said = [None; 8];
        for (number, arc) in [50.0, 90.0, 55.0, 110.0, 50.0, 52.0, 95.0, 90.0].into_iter().enumerate() {
            let mut marks = [None; MARKS];
            marks[Mark::Arc as usize] = Some(arc);
            said[number] = coach.look(number as i64 * 8_000_000, &[When::Turn, When::Toe], &marks);
        }
        // две короткие из трёх — молчит, три из четырёх — просит; две ровные подряд — хвалит
        assert_eq!(said[..5], [None; 5]);
        assert_eq!((said[5], said[6], said[7]), (Some("На носках держи дольше."), None, Some("Дуги ровные.")));
    }

    #[test]
    fn asks_after_the_second_bad_turn_and_praises_when_it_works() {
        let said = ride([20.0, 22.0, 30.0, 44.0, 47.0, 50.0, 52.0]);
        assert_eq!(said, [None, Some(BOARD[0].ask), None, None, Some(BOARD[0].praise), None, None]);
    }

    #[test]
    fn one_bad_turn_is_nobodys_business() {
        assert_eq!(ride([50.0, 20.0, 50.0, 50.0, 20.0, 50.0]), [None; 6]);
    }

    #[test]
    fn gives_up_after_three_tries() {
        let said = ride([10.0; 30]);
        assert_eq!(said.iter().flatten().count(), usize::from(TRIES));
        let times: [usize; 3] = {
            let mut found = said.iter().enumerate().filter(|(_, said)| said.is_some()).map(|(number, _)| number);
            [found.next().unwrap(), found.next().unwrap(), found.next().unwrap()]
        };
        assert!(times[1] - times[0] >= 4 && times[2] - times[1] >= 4, "{times:?}");
        // не чаще раза в 15 с
    }

    /// То выходит, то нет, весь спуск: попросил трижды, похвалил — и хватит.
    #[test]
    fn does_not_go_on_and_on() {
        let said = ride(core::array::from_fn::<_, 60, _>(|number| if number / 5 % 2 == 0 { 20.0 } else { 50.0 }));
        let asked = said.iter().flatten().filter(|words| **words == BOARD[0].ask).count();
        assert_eq!(asked, usize::from(TRIES), "{said:?}");
        assert!(said[40..].iter().all(Option::is_none), "{said:?}");
    }

    #[test]
    fn a_stop_halfway_does_not_start_the_asking_over() {
        let mut coach = Coach::new(Sport::Board);
        let mut asked = 0;
        for number in 0..60 {
            if number % 20 == 19 {
                coach.onward();
                assert_eq!(coach.tallies()[0].seen, 0);
            }
            asked += coach.look(number * 4_000_000, &[When::Heel, When::Turn], &heel(10.0)).iter().count();
        }
        assert_eq!(asked, usize::from(TRIES));
    }

    #[test]
    fn a_drill_judges_only_what_it_is_about() {
        let with = |mark: Mark, value| {
            let mut marks = heel(10.0); // колени прямые, но об этом его не просили
            marks[mark as usize] = Some(value);
            marks
        };
        let met = |drill: Drill, when, marks| Coach::by(drill.rules()).met(&[When::Turn, when], &marks);
        assert_eq!(met(Drill::Up, When::Heel, with(Mark::Bend, -18.0)), Some(true));
        assert_eq!(met(Drill::Up, When::Toe, with(Mark::Bend, 3.0)), Some(false));
        assert_eq!(met(Drill::Down, When::Toe, with(Mark::Bend, 18.0)), Some(true));
        assert_eq!(met(Drill::Heels, When::Heel, with(Mark::Rough, 120.0)), Some(true));
        assert_eq!(met(Drill::Heels, When::Toe, with(Mark::Rough, 120.0)), None); // на носках не просили
        assert_eq!(met(Drill::Carve, When::Heel, heel(10.0)), None); // спутников не слышно
        assert_eq!(met(Drill::Lay, When::Toe, with(Mark::Lean, 52.0)), Some(true));
        // карвинг с разгрузкой — это всё сразу; чего-то не видно — не судим
        let both = |slip, bend| {
            let mut marks = with(Mark::Radius, 9.0);
            (marks[Mark::Slip as usize], marks[Mark::Bend as usize]) = (slip, bend);
            marks
        };
        let carved = |slip, bend| met(Drill::CarveUp, When::Heel, both(slip, bend));
        assert_eq!(carved(Some(5.0), Some(-18.0)), Some(true));
        assert_eq!((carved(Some(5.0), Some(2.0)), carved(Some(40.0), Some(-18.0))), (Some(false), Some(false)));
        assert_eq!((carved(None, Some(-18.0)), carved(Some(5.0), None)), (None, None));
        assert_eq!(met(Drill::CarveDown, When::Heel, both(Some(5.0), Some(18.0))), Some(true));
        for drill in Drill::ALL {
            assert!(!drill.rules().is_empty() && drill.rules().len() <= RULES);
        }
    }

    #[test]
    fn works_on_one_thing_at_a_time() {
        let mut coach = Coach::new(Sport::Board);
        let mut marks = heel(10.0);
        marks[Mark::Arm as usize] = Some(90.0);
        let said: [Option<&str>; 4] =
            core::array::from_fn(|number| coach.look(number as i64 * 6_000_000, &[When::Heel, When::Turn], &marks));
        assert_eq!(said, [None, Some(BOARD[0].ask), None, None]);
    }

    #[test]
    fn a_missing_sensor_is_not_a_mistake() {
        let mut coach = Coach::new(Sport::Board);
        for number in 0..10 {
            assert_eq!(coach.look(number * 6_000_000, &[When::Heel, When::Turn], &[None; MARKS]), None);
        }
        assert!(coach.tallies().iter().all(|tally| tally.seen == 0));
    }

    #[test]
    fn every_table_fits() {
        for sport in [Sport::Board, Sport::Ski, Sport::Squat] {
            assert!(sport.rules().len() <= RULES);
        }
    }
}
