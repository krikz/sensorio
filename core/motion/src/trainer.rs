//! Всё вместе: датчики — в позу, поза — в повороты, повороты — в слова.
//!
//! Телефон отдаёт сюда пакеты и зовёт [`Trainer::run`]; назад приходят события: что сказать, какой был поворот, какой
//! датчик пропал. Поза собирается с опозданием в четверть секунды — чтобы успели дойти пакеты всех датчиков.

use crate::air::{Air, Flight};
use crate::body::{Fitting, Lean, Misfit, Mount, Nose, Place, Pose, Side, PLACES};
use crate::clock::Clock;
use crate::coach::{marks, Coach, Drill, Mark, Marks, Sport, When, MARKS, RULES, SQUAT_SEEN};
use crate::height::Height;
use crate::kind::Kinds;
use crate::math::{degrees, Quat, Smooth, Vec3};
use crate::packet;
use crate::rough::Rough;
use crate::sky::Sky;
use crate::snow::{Slides, Snow};
use crate::sway::{Sway, Wobble};
use crate::turns::{
    Now, Rep, Reps, Sight, Turn, Turns, BY_BODY, BY_BODY_BLIND, BY_EDGE, BY_EYE, BY_KNEE, BY_THIGH, LEAN,
};

/// Шаг позы и насколько она отстаёт, мкс.
const STEP_US: i64 = 20_000;
const LATE_US: i64 = 250_000;
/// Дыра больше этой — датчика в этот момент не было, мкс.
const GAP_US: i64 = 200_000;
/// Столько датчика не слышно — о нём пора сказать, мкс. Откликнуться в первый раз — дольше: телефон зовёт их по одному. И
/// дольше этого не ждём никого. Свой датчик телефон не теряет, но заглушить его может и на полминуты (`app`, `Hush.kt`).
const GONE_US: i64 = 3_000_000;
const JOIN_US: i64 = 20_000_000;
const OWN_US: i64 = 60_000_000;
/// Приседания видны по бёдрам.
const THIGHS: [Place; 2] = [Place::LeftThigh, Place::RightThigh];
/// Поворотов помним: треть секунды — хватает и на опоздание, и на скорость поворота.
const KEPT: usize = 64;
/// Курс меняется — смотрим на столько вперёд и назад, мкс.
const YAW_US: i64 = 40_000;

/// Повороты одного датчика по времени телефона.
#[derive(Clone, Copy)]
struct Track {
    kept: [(i64, Quat); KEPT],
    count: usize,
    clock: Clock,
    heard_us: i64,
    /// Датчика не слышно — и не слышно так давно, что ждать его незачем.
    gone: bool,
    lost: bool,
    /// Это датчик самого телефона.
    own: bool,
}

impl Track {
    const EMPTY: Track = Track {
        kept: [(0, Quat::NONE); KEPT],
        count: 0,
        clock: Clock::NEW,
        heard_us: i64::MIN / 2,
        gone: false,
        lost: false,
        own: false,
    };

    fn push(&mut self, at_us: i64, turn: Quat) {
        if self.count == 0 || at_us > self.last().0 {
            self.kept[self.count % KEPT] = (at_us, turn);
            self.count += 1;
        }
    }

    fn last(&self) -> (i64, Quat) {
        self.kept[(self.count + KEPT - 1) % KEPT]
    }

    fn alive(&self) -> bool {
        self.count > 0 && !self.gone
    }

    /// Поворот в этот момент — между двумя соседними отсчётами.
    fn at(&self, at_us: i64) -> Option<Quat> {
        let known = self.count.min(KEPT);
        let mut after: Option<(i64, Quat)> = None;
        for back in 1..=known {
            let (time, turn) = self.kept[(self.count - back) % KEPT];
            if time <= at_us {
                return match after {
                    Some((next, other)) if next - time <= GAP_US => {
                        Some(turn.between(other, (at_us - time) as f32 / (next - time) as f32))
                    }
                    None if at_us - time <= STEP_US => Some(turn),
                    _ => None,
                };
            }
            after = Some((time, turn));
        }
        None
    }

    /// Как быстро датчик поворачивается вокруг отвеса, °/с, влево — плюс.
    fn yaw(&self, at_us: i64) -> Option<f32> {
        let (before, after) = (self.at(at_us - YAW_US)?, self.at(at_us + YAW_US)?);
        let change = after * before.back();
        Some(degrees(2.0 * libm::atan2f(change.z, change.w.abs()) * change.w.signum()) / (2.0 * YAW_US as f32 / 1e6))
    }

    /// Как быстро он поворачивается вообще, °/с, в его осях.
    fn spin(&self, at_us: i64) -> Option<Vec3> {
        let (before, after) = (self.at(at_us - YAW_US)?, self.at(at_us + YAW_US)?);
        let change = before.back() * after;
        Some(Vec3::new(change.x, change.y, change.z) * (degrees(change.w.signum()) / (YAW_US as f32 / 1e6)))
    }
}

/// Что происходит.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// Сказать в наушник.
    Say(&'static str),
    /// Был поворот: какой и что в его глубине.
    Turn(Turn, Marks),
    /// Было приседание: которое по счёту и что в самом низу.
    Rep(u16, Marks),
    /// Прыгнул и поехал дальше: сколько секунд был в воздухе и рекорд ли это — с тех пор как поехал.
    Jump(f32, bool),
    /// Отрезок кончился: человек остановился или давно едет прямо.
    Run(Run),
    /// Спуск кончился: человек давно не едет — он на подъёмнике. Который по счёту, все отрезки вместе — и прошлый, чтобы сравнить.
    Descent(u16, Run, Option<Run>),
    /// Примерка этого датчика не вышла; остальные ждут.
    Misfit(Place, Misfit),
    /// Примерка кончилась, можно ехать — без этих: их не слышно или так и не поняли.
    Fitted {
        without: [bool; PLACES],
    },
    /// Датчик пропал или так и не откликнулся — и нашёлся.
    Gone(Place),
    Back(Place),
}

/// Отрезок спуска до остановки — или весь спуск: сколько поворотов в каждую сторону и сколько они длились. В зале — подход: сколько
/// приседаний.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Run {
    pub from_us: i64,
    pub to_us: i64,
    pub left: Arcs,
    pub right: Arcs,
    /// Сколько раз повернул не туда же, куда в прошлый раз, — и самая длинная цепочка таких поворотов без перерыва.
    pub swaps: u16,
    pub chain: u16,
    /// Сколько поворотов, в которых тело качалось, но не в поворот, — и сколько точно на ходу: видели спутники или слышно мягкий снег.
    pub astray: u16,
    pub seen: u16,
    /// На какой высоте начал и на какой кончил, м; ни барометра, ни спутников — пусто.
    pub from_m: Option<f32>,
    pub to_m: Option<f32>,
    /// Сколько раз прыгнул и сколько длился самый долгий прыжок, с.
    pub jumps: u16,
    pub air_s: f32,
    pub reps: u16,
    /// Глубину мерил телефон в кармане: не до параллели, а как в других приседаниях этого подхода.
    pub by_phone: bool,
    /// Правила по порядку таблицы: сколько раз смотрели и сколько раз вышло. Оттачивал одно — тогда стоит оно, дугами: всё вместе, на пятках, на
    /// носках, — а прочее пусто.
    pub kept: [(u16, u16); RULES],
    pub drill: Option<Drill>,
}

/// Повороты в одну сторону.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Arcs {
    pub count: u16,
    pub seconds: f32,
    /// Насколько трясло, g, — мягкий снег не в счёт. Насколько заваливался, °; с датчиком на доске — как круто она стояла на канте, а с ним и
    /// голенями — насколько круче них.
    pub rough: Mean,
    pub lean: Mean,
    pub edge: Mean,
    pub angle: Mean,
}

impl Arcs {
    fn join(&mut self, next: Arcs) {
        (self.count, self.seconds) = (self.count + next.count, self.seconds + next.seconds);
        let mine = [&mut self.rough, &mut self.lean, &mut self.edge, &mut self.angle];
        for (mine, theirs) in mine.into_iter().zip([next.rough, next.lean, next.edge, next.angle]) {
            (mine.sum, mine.count) = (mine.sum + theirs.sum, mine.count + theirs.count);
        }
    }
}

/// Среднее по тем поворотам, в которых это число видно.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mean {
    sum: f32,
    count: u16,
}

impl Mean {
    pub fn add(&mut self, value: Option<f32>) {
        if let Some(value) = value {
            (self.sum, self.count) = (self.sum + value, self.count + 1);
        }
    }

    /// Нигде не видно — пусто.
    pub fn get(self) -> Option<f32> {
        self.over(1)
    }

    /// Видно хотя бы в стольких поворотах, а не в одном случайном.
    pub fn over(self, least: u16) -> Option<f32> {
        (self.count >= least).then(|| self.sum / f32::from(self.count))
    }
}

impl Run {
    /// Следующий отрезок того же спуска — к прошлым.
    fn join(&mut self, next: &Run) {
        if self.turns() == 0 {
            *self = *next;
            return;
        }
        self.to_us = next.to_us;
        self.left.join(next.left);
        self.right.join(next.right);
        (self.swaps, self.astray, self.seen) =
            (self.swaps + next.swaps, self.astray + next.astray, self.seen + next.seen);
        self.chain = self.chain.max(next.chain);
        (self.jumps, self.air_s) = (self.jumps + next.jumps, self.air_s.max(next.air_s));
        (self.from_m, self.to_m) = (self.from_m.or(next.from_m), next.to_m.or(self.to_m));
        if self.drill != next.drill {
            (self.drill, self.kept) = (next.drill, next.kept); // взялся за другое: прежний счёт был не о том
            return;
        }
        for ((seen, good), next) in self.kept.iter_mut().zip(next.kept) {
            (*seen, *good) = (*seen + next.0, *good + next.1);
        }
    }

    /// Как зовут то, что считали на этом месте в `kept`.
    pub fn name(&self, sport: Sport, at: usize) -> &'static str {
        match (self.drill, at) {
            (None, _) => sport.rules()[at].name,
            (Some(drill), 0) => drill.name(),
            (Some(_), 1) => "на пятках",
            (Some(_), _) => "на носках",
        }
    }

    pub fn turns(&self) -> u16 {
        self.left.count + self.right.count
    }

    /// Насколько спустился, м, — вместе с тем, что просто сполз между поворотами.
    pub fn drop_m(&self) -> Option<f32> {
        Some(self.from_m? - self.to_m?)
    }

    /// Это спуск, а не толчки ногой по ровному у подъёмника: едут то влево, то вправо. В трёх живых записях дуги чередуются в
    /// девяти случаях из десяти, а толчки — в пяти-семи; подряд без перерыва — от шестнадцати дуг, а толчков — не больше восьми.
    /// Точно ехал — и спрашивать не о чем.
    pub fn sure(&self) -> bool {
        let swaps = 4 * self.swaps >= 3 * self.turns().saturating_sub(1);
        self.chain >= CHAIN || self.turns() >= RUN_TURNS && (swaps || self.vouched())
    }

    /// Почти всё это — точно на ходу.
    fn vouched(&self) -> bool {
        2 * self.seen > self.turns()
    }

    fn add(&mut self, turn: &Turn, [rough, lean, edge, angle]: [Option<f32>; 4]) {
        if self.turns() == 0 {
            self.from_us = turn.from_us;
        }
        self.to_us = turn.to_us;
        let arcs = if turn.side == Side::Left { &mut self.left } else { &mut self.right };
        arcs.count += 1;
        arcs.seconds += turn.seconds();
        arcs.rough.add(rough);
        arcs.lean.add(lean);
        arcs.edge.add(edge);
        arcs.angle.add(angle);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// Ждём: углы видны, если датчики примерены, но никто никого не учит.
    Idle,
    /// Примерка, но откликнулись ещё не все надетые.
    Gathering,
    /// Человек стоит прямо; с какого времени — ровно. Оно бывает и впереди: просьбу ещё дослушивают.
    Standing { calm_us: i64 },
    /// Приседает: сколько раз уже и внизу ли сейчас.
    Squatting { done: u8, down: bool },
    /// Едет или занимается.
    Going,
}

/// Просьбу встать прямо слушают столько, мкс.
const ASKED_US: i64 = 2_500_000;
/// Стоять ровно столько, мкс, — и ровно это значит: быстрее стольких градусов в секунду не качается.
const CALM_US: i64 = 2_000_000;
const CALM: f32 = 25.0;
/// Дольше просьбу не ждём, мкс: постоять и присесть. И просим столько раз: лучше ехать с теми, кого поняли, чем приседать до
/// вечера.
const STAND_US: i64 = 30_000_000;
const SQUAT_US: i64 = 16_000_000;
const TRIES: u8 = 2;
/// Телефон в кармане штанов стоит торчком: его экран смотрит вбок, а не вверх, — косинус угла.
const UPRIGHT: f32 = 0.7;
/// Приседаний на примерке; присел — наклон больше, встал — меньше, °.
const SQUATS: u8 = 3;
const DOWN: f32 = 25.0;
const RISEN: f32 = 10.0;
/// На прямой голени наклонены не больше чем на столько градусов от привычного; каждый раз верим новому на такую долю.
const NEARLY_FLAT: f32 = 25.0;
const NEUTRAL_SHARE: f32 = 0.3;
/// На столько секунд сглажены поворот и кант, когда ищем прямую.
const SLOW_S: f32 = 0.5;
/// Плуг: голени завалены друг к другу больше чем на столько градусов дольше стольких мкс — и помним об этом столько. У
/// инструкторов в плуге между голенями 31–47°, а на параллельных — не больше 12.
const WEDGE: f32 = 25.0;
const WEDGE_HELD_US: i64 = 300_000;
const WEDGE_KEPT_US: i64 = 10_000_000;
/// Телефон в кармане: мельче такой доли своего обычного приседания — не приседание, %. И говорить об этом — не чаще, мкс.
const A_SQUAT: f32 = 50.0;
const HALF_US: i64 = 3_000_000;
/// Числа поворота сглажены на столько секунд: снег трясёт ногу.
const EASE_S: f32 = 0.1;
/// Не видно, едет человек или нет, — спуск кончился, когда он столько не поворачивал, мкс. Поворотов меньше — и спуска не
/// было.
const OVER_US: i64 = 12_000_000;
const RUN_TURNS: u16 = 4;
/// Спуск — от подъёмника до подъёмника: не ехал столько — он уже наверх едет, мкс. В живых записях на склоне стоят до двух с половиной
/// минут, а подъём с очередью занимает от семи. Высота известна — видно и сразу: поднялся на столько метров и поднимается дальше.
const LIFT_US: i64 = 240_000_000;
const LIFT_M: f32 = 20.0;
/// Столько поворотов подряд, то туда, то сюда, бывает только на спуске.
const CHAIN: u16 = 10;
/// Завал — число, только когда он ходит вместе с поворотом хотя бы настолько ровно. А качается шире стольких градусов, да не в
/// поворот, — значит, толкается ногой или идёт.
const LEANS: f32 = 0.5;
const WOBBLES: f32 = 5.0;
/// Куда клонится телефон, выясняется не с первой дуги, а то и за двадцать секунд. Прежние дуги ждут: столько их помним, и тогда завалился
/// в поворот — это в среднем за дугу хотя бы на столько градусов в ту сторону.
const UNSURE: usize = 32;
const INTO: f32 = 3.0;
/// Пока не ясно, едет ли он, повороты ждут: столько за это время и набирается. Ждут не дольше стольких мкс: едет он теперь — не значит,
/// что ехал и тогда.
const EARLY: usize = 16;
const EARLY_US: i64 = 30_000_000;
/// Поворот, который ждёт, что было в его глубине и на какой высоте он начался, м.
type Waits = (Turn, Marks, Option<f32>);
/// Дуги сравниваем, если вторая началась сразу за первой, мкс.
const LINKED_US: i64 = 1_500_000;
/// Датчик молчал дольше — начатый поворот уже не тот, мкс.
const LOST_US: i64 = 1_000_000;
/// Прыжок засчитан, если через столько после приземления, мкс, его всё ещё трясёт хотя бы настолько, g: поехал дальше, а не упал.
const ROLLS_US: i64 = 2_000_000;
const ROLLS: f32 = 0.02;

pub struct Trainer {
    sport: Sport,
    /// Что человек оттачивает; пусто — всё подряд.
    drill: Option<Drill>,
    /// Какая нога на доске впереди.
    front: Side,
    /// Позу видит камера, а не датчики.
    watched: bool,
    /// Какие датчики человек надел и с какого времени их ждём.
    worn: [bool; PLACES],
    waits_us: Option<i64>,
    tracks: [Track; PLACES],
    fittings: [Fitting; PLACES],
    mounts: [Option<Mount>; PLACES],
    stage: Stage,
    /// Примерка: докуда ждём нынешнюю просьбу и который это раз.
    until_us: i64,
    tries: u8,
    next_us: Option<i64>,
    pose: Pose,
    turns: Option<(Turns, Sight)>,
    by_edge: bool,
    nose: Nose,
    reps: Reps,
    /// Два самых глубоких приседания подхода, °.
    lowest: [f32; 2],
    /// Сколько раз подряд присел мелко.
    halves: u8,
    easing: [Smooth; MARKS],
    /// Числа в глубине нынешнего движения.
    deepest: Marks,
    /// Прошлый поворот, сколько их уже подряд без перерыва — то туда, то сюда, — и нынешний отрезок.
    last: Option<Turn>,
    chain: u16,
    run: Run,
    /// Отрезки нынешнего спуска вместе, сколько их, который это спуск и когда человек ехал последний раз. И прошлый спуск.
    past: Option<Run>,
    whole: Run,
    parts: u16,
    descents: u16,
    rode_us: i64,
    /// Высота по барометру телефона и что видно со спутников.
    height: Height,
    sky: Sky,
    /// Ниже этого он за спуск не был, м.
    low_m: Option<f32>,
    /// Кто говорит за всё тело и насколько оно завалилось в поворот; когда это было видно последний раз.
    middle: Option<Place>,
    sway: Sway,
    /// Как оно качается сейчас и наибольший завал за нынешний поворот, °, — влево и вправо: на входе в дугу тело ещё лежит на прошлой стороне.
    wobble: Wobble,
    leaned: [f32; 2],
    last_lean: Option<f32>,
    /// Дуги, в которых ещё не было ясно, завалился ли: куда клонился телефон.
    unsure: [Option<Vec3>; UNSURE],
    seen_us: i64,
    /// Едет ли по снегу — по тряске телефона, и повороты, которые ждут ответа.
    snow: Snow,
    early: [Option<Waits>; EARLY],
    rough: Rough,
    kinds: Kinds,
    /// Прыжки: прошлый, о котором ещё не сказано, и самый долгий с тех пор, как поехал, с.
    air: Air,
    flew: Option<Flight>,
    record_s: f32,
    coach: Coach,
    /// Приседает с одним телефоном в кармане: с какого времени он стоит спокойно и видели ли уже стойку.
    calm_us: Option<i64>,
    levelled: bool,
    /// Как стоят голени на прямой, ° — и куда тело поворачивало только что; кант и поворот, сглаженные.
    neutral: f32,
    went_left: bool,
    slow: [Smooth; 2],
    /// С какого времени голени стоят плугом и когда это видели последний раз.
    wedge_us: Option<i64>,
    ploughed_us: i64,
}

impl Trainer {
    pub fn new(sport: Sport, front: Side) -> Self {
        Trainer {
            sport,
            drill: None,
            front,
            watched: false,
            worn: [false; PLACES],
            waits_us: None,
            tracks: [Track::EMPTY; PLACES],
            fittings: [Fitting::default(); PLACES],
            mounts: [None; PLACES],
            stage: Stage::Idle,
            until_us: 0,
            tries: 0,
            next_us: None,
            pose: Pose::default(),
            turns: None,
            by_edge: false,
            nose: Nose::default(),
            reps: Reps::default(),
            lowest: [0.0; 2],
            halves: 0,
            easing: [Smooth::default(); MARKS],
            deepest: [None; MARKS],
            last: None,
            chain: 0,
            run: Run::default(),
            past: None,
            whole: Run::default(),
            parts: 0,
            descents: 0,
            rode_us: i64::MIN / 2,
            height: Height::default(),
            sky: Sky::default(),
            low_m: None,
            middle: None,
            sway: Sway::default(),
            wobble: Wobble::default(),
            leaned: [0.0; 2],
            last_lean: None,
            unsure: [None; UNSURE],
            seen_us: i64::MIN / 2,
            snow: Snow::default(),
            early: [None; EARLY],
            rough: Rough::default(),
            kinds: Kinds::default(),
            air: Air::default(),
            flew: None,
            record_s: 0.0,
            coach: Coach::new(sport),
            calm_us: None,
            levelled: false,
            neutral: 0.0,
            went_left: false,
            slow: [Smooth::default(); 2],
            wedge_us: None,
            ploughed_us: i64::MIN / 2,
        }
    }

    /// Пакет с позой дошёл по BLE. Не разобрать — `None`; разобрался — он и есть: в нём заряд и состояние.
    pub fn heard(&mut self, place: Place, bytes: &[u8], arrived_us: i64) -> Option<packet::Pose> {
        let packet = packet::Pose::read(bytes)?;
        let track = &mut self.tracks[place as usize];
        track.clock.heard(packet.at, arrived_us);
        for (ticks, turn) in packet.timed() {
            if let Some(at_us) = track.clock.phone_us(ticks) {
                track.push(at_us, turn);
            }
        }
        track.heard_us = arrived_us;
        Some(packet)
    }

    /// Поворот датчика, чьё время уже по часам телефона: его собственный датчик или разобранный сырой пакет.
    pub fn moved(&mut self, place: Place, at_us: i64, turn: Quat) {
        let track = &mut self.tracks[place as usize];
        track.push(at_us, turn);
        (track.heard_us, track.own) = (at_us, true);
    }

    /// Высота телефона, м, — от чего угодно: считается, только пока человек едет вниз. Нет барометра — считается всегда.
    pub fn rose(&mut self, at_us: i64, metres: f32) {
        self.height.next(at_us, metres);
    }

    /// Где телефон по спутникам: высота, м, и скорость, м/с, раз в секунду. Молчат — решает тряска.
    pub fn placed(&mut self, at_us: i64, metres: f32, speed: f32) {
        self.sky.next(at_us, metres, speed);
        self.kinds.rode(at_us, speed);
    }

    /// Куда тянуло датчик последние столько секунд, g, в земных осях: по толчкам вбок видно, куда повернул путь. Слушаем того, кто говорит за
    /// всё тело.
    pub fn pushed(&mut self, place: Place, at_us: i64, pull: Vec3, seconds: f32) {
        if self.middle.is_none_or(|middle| middle == place) {
            self.kinds.pushed(at_us, pull, seconds);
        }
    }

    /// Как сильно тянет телефон, g: по тряске видно, едет человек, идёт или стоит. Не говорили — повороты считаются всегда.
    pub fn shook(&mut self, at_us: i64, pull: f32) {
        self.snow.next(at_us, pull);
        self.rough.next(at_us, pull);
        self.flew = self.air.next(at_us, pull).or(self.flew);
    }

    /// Едет ли человек вниз: что скажут снег, спутники и барометр. Все молчат — верим поворотам на слово.
    pub fn rides(&self, at_us: i64) -> Slides {
        if self.height.sinks() == Some(false) {
            return Slides::No;
        }
        self.slides(at_us).unwrap_or(Slides::Yes)
    }

    /// Снег слышно по тряске, скорость видно со спутников: хватит и одного. Но в гору не едут, а под гору везёт и машина: колёса гудят не
    /// как снег, и тогда ещё не ясно.
    fn slides(&self, at_us: i64) -> Option<Slides> {
        let snow = self.snow.slides(at_us);
        match self.sky.slides(at_us) {
            Some(Slides::No) => Some(Slides::No),
            Some(Slides::Yes) if self.snow.hums(at_us) => snow.max(Some(Slides::Maybe)),
            seen => seen.max(snow),
        }
    }

    /// Высота: по барометру она точнее, нет его — со спутников.
    fn high(&self) -> &Height {
        if self.height.now().is_some() {
            &self.height
        } else {
            self.sky.height()
        }
    }

    /// Примерить надетые датчики: дождаться всех, постоять, присесть. Телефона в кармане это не касается: он не пристёгнут,
    /// и посадка, снятая сейчас, потом обманет.
    pub fn fit(&mut self, worn: &[Place]) {
        self.expect(worn);
        self.mounts = [None; PLACES];
        self.tries = 0;
        self.stage = Stage::Gathering;
    }

    /// Надеты эти: кто не откликнется, о том надо сказать.
    fn expect(&mut self, worn: &[Place]) {
        self.worn = Place::ALL.map(|place| worn.contains(&place));
        self.waits_us = None;
    }

    /// Поехали с этими датчиками. Примерку можно взять прошлую — [`Trainer::wear`].
    pub fn go(&mut self, worn: &[Place]) {
        self.expect(worn);
        self.turns = None;
        (self.reps, self.lowest, self.halves) = (Reps::default(), [0.0; 2], 0);
        (self.past, self.whole, self.parts, self.descents) = (None, Run::default(), 0, 0);
        (self.last, self.run, self.coach) = (None, Run::default(), self.fresh());
        (self.flew, self.record_s) = (None, 0.0);
        if self.by_phone() {
            self.fittings = [Fitting::default(); PLACES];
            (self.calm_us, self.levelled) = (None, false);
        }
        self.stage = Stage::Going;
    }

    /// Приседания с одним телефоном в кармане штанов: примерять нечего, хватит и стойки.
    fn by_phone(&self) -> bool {
        self.sport == Sport::Squat && THIGHS.iter().all(|&place| self.mounts[place as usize].is_none())
    }

    /// Оттачивать одно: тренер просит только об этом и о прочем молчит. Пусто — всё подряд.
    pub fn drill(&mut self, drill: Option<Drill>) {
        self.drill = drill.filter(|_| self.sport == Sport::Board);
        self.coach = self.fresh();
    }

    /// Тренер, который ещё ничего не просил.
    fn fresh(&self) -> Coach {
        match self.drill {
            _ if self.watched => Coach::by(SQUAT_SEEN),
            Some(drill) => Coach::by(drill.rules()),
            None => Coach::new(self.sport),
        }
    }

    /// Нынешний отрезок, даже если он ещё не кончился.
    pub fn summary(&self) -> Run {
        let mut run = Run { by_phone: self.by_phone(), drill: self.drill, ..self.run };
        if self.drill.is_none() {
            run.kept = self.coach.tallies().map(|tally| (tally.seen, tally.good));
        }
        run
    }

    /// Столько спусков сегодня уже кончилось.
    pub fn already(&mut self, descents: u16) {
        self.descents = descents;
    }

    /// Что вышло в прошлом спуске, если он был ещё до этой записи: `kept` спуска, где он оттачивал то же, что сейчас.
    pub fn before(&mut self, kept: [(u16, u16); RULES]) {
        self.past = Some(Run { kept, drill: self.drill, ..Run::default() });
    }

    /// Нынешний спуск вместе с начатым отрезком: который он, всё вместе и прошлый. Ни разу не останавливался — `None`.
    pub fn descent(&self) -> Option<(u16, Run, Option<Run>)> {
        let mut whole = self.whole;
        if self.descends() {
            whole.join(&self.summary());
        }
        (self.parts > 0).then_some((self.descents + 1, whole, self.past))
    }

    /// Как сидят датчики: сохранить и вернуть завтра, если их не снимали.
    pub fn mounts(&self) -> &[Option<Mount>; PLACES] {
        &self.mounts
    }

    pub fn wear(&mut self, place: Place, mount: Mount) {
        self.mounts[place as usize] = Some(mount);
    }

    pub fn pose(&self) -> &Pose {
        &self.pose
    }

    /// Как сейчас качается тело: завал в поворот и наклон вдоль пути (`sway.rs`).
    pub fn wobble(&self) -> Wobble {
        self.wobble
    }

    pub fn coach(&self) -> &Coach {
        &self.coach
    }

    /// Смотреть со стороны: позу видит камера, углы готовы, и примерять нечего. Пока так — только приседания.
    pub fn watching() -> Self {
        let mut trainer = Trainer::new(Sport::Squat, Side::Left);
        trainer.watched = true;
        trainer.mounts = [Some(Mount::STRAIGHT); PLACES];
        trainer.go(&[]);
        trainer
    }

    /// Поза, какой её увидели: раз в 20 мс.
    pub fn seen(&mut self, pose: Pose, tell: &mut dyn FnMut(Event)) {
        self.pose = pose;
        self.lifting(pose.at_us, tell);
    }

    /// Дойти до нынешнего времени телефона и рассказать, что было.
    pub fn run(&mut self, now_us: i64, tell: &mut dyn FnMut(Event)) {
        self.missing(now_us, tell);
        let mut at_us = self.next_us.unwrap_or(now_us - LATE_US).max(now_us - 2 * LATE_US);
        while at_us <= now_us - LATE_US {
            self.step(at_us, tell);
            at_us += STEP_US;
        }
        self.next_us = Some(at_us);
    }

    fn missing(&mut self, now_us: i64, tell: &mut dyn FnMut(Event)) {
        let waits_us = *self.waits_us.get_or_insert(now_us);
        for place in Place::ALL {
            let track = &mut self.tracks[place as usize];
            let (silent_us, patience_us) = match track.count {
                0 => (now_us - waits_us, JOIN_US),
                _ => (now_us - track.heard_us, if track.own { OWN_US } else { GONE_US }),
            };
            let gone = silent_us > patience_us && (track.count > 0 || self.worn[place as usize]);
            track.lost = silent_us > JOIN_US;
            if gone != track.gone {
                track.gone = gone;
                tell(if gone { Event::Gone(place) } else { Event::Back(place) });
            }
        }
    }

    fn step(&mut self, at_us: i64, tell: &mut dyn FnMut(Event)) {
        let turns: [Option<Quat>; PLACES] = core::array::from_fn(|place| self.tracks[place].at(at_us));
        self.pose.at_us = at_us;
        for (place, turn) in turns.iter().enumerate() {
            self.pose.leans[place] = self.mounts[place].zip(*turn).map(|(mount, turn)| mount.lean(turn));
        }
        if self.stage == Stage::Going && self.by_phone() {
            self.level(at_us, &turns, tell);
        }
        // поворачивается всё тело: курс берём у того, кто ближе к середине
        let middle =
            [Place::Pelvis, Place::Chest, Place::LeftThigh, Place::RightThigh, Place::LeftShank, Place::RightShank];
        let seen = middle.iter().find_map(|&place| Some((place, self.tracks[place as usize].yaw(at_us)?)));
        self.pose.yaw = seen.map(|(_, yaw)| yaw);
        if let Some((place, _)) = seen.filter(|(place, _)| self.middle != Some(*place)) {
            (self.middle, self.sway) = (Some(place), Sway::default()); // другой датчик и лежит иначе
        }
        let worn = core::array::from_fn(|place| turns[place].filter(|_| self.worn[place]));
        match self.stage {
            Stage::Idle => {}
            Stage::Going if self.sport == Sport::Squat => self.lifting(at_us, tell),
            Stage::Going => self.riding(at_us, tell),
            // кто-то ещё не откликнулся или пропал посреди примерки: начнём, когда он вернётся
            _ if self.waited().any(|track| !track.alive()) => self.stage = Stage::Gathering,
            Stage::Gathering if self.waited().next().is_none() => self.fitted(at_us, tell), // никого и не слышно
            Stage::Gathering => {
                self.fittings = [Fitting::default(); PLACES];
                self.stage = Stage::Standing { calm_us: at_us + ASKED_US };
                self.until_us = at_us + STAND_US;
                tell(Event::Say("Встань прямо и постой спокойно."));
            }
            _ if at_us > self.until_us => self.fitted(at_us, tell),
            Stage::Standing { calm_us } => self.standing(at_us, calm_us, &worn, tell),
            Stage::Squatting { done, down } => self.squatting(at_us, done, down, &worn, tell),
        }
    }

    /// Надетые датчики, кроме тех, кого ждать уже незачем.
    fn waited(&self) -> impl Iterator<Item = &Track> {
        self.worn.iter().zip(&self.tracks).filter(|(worn, track)| **worn && !track.lost).map(|(_, track)| track)
    }

    /// Есть ли кому приседать.
    fn waited_to_squat(&self) -> bool {
        Place::ALL.iter().any(|&place| self.worn[place as usize] && place.squats() != 0.0)
    }

    fn standing(&mut self, at_us: i64, calm_us: i64, turns: &[Option<Quat>; PLACES], tell: &mut dyn FnMut(Event)) {
        let Some(moves) = self.quickest(at_us, turns).filter(|_| at_us >= calm_us) else { return };
        if moves > CALM {
            self.fittings = [Fitting::default(); PLACES];
            self.stage = Stage::Standing { calm_us: at_us };
            return;
        }
        for (fitting, turn) in self.fittings.iter_mut().zip(turns) {
            if let Some(turn) = turn {
                fitting.stand(*turn);
            }
        }
        if at_us - calm_us >= CALM_US && !self.waited_to_squat() {
            self.fitted(at_us, tell); // доске и рукам хватит и стойки
        } else if at_us - calm_us >= CALM_US {
            self.stage = Stage::Squatting { done: 0, down: false };
            self.until_us = at_us + SQUAT_US;
            tell(Event::Say("Хорошо. Теперь три раза присядь, руки вперёд."));
        }
    }

    fn squatting(
        &mut self,
        at_us: i64,
        mut done: u8,
        mut down: bool,
        turns: &[Option<Quat>; PLACES],
        tell: &mut dyn FnMut(Event),
    ) {
        let mut most = 0.0_f32;
        for (fitting, turn) in self.fittings.iter_mut().zip(turns) {
            if let Some(turn) = turn {
                fitting.squat(*turn);
                most = most.max(fitting.tilt(*turn));
            }
        }
        if most > DOWN {
            down = true;
        } else if down && most < RISEN {
            (done, down) = (done + 1, false);
        }
        self.stage = Stage::Squatting { done, down };
        if done == SQUATS {
            self.fitted(at_us, tell);
        }
    }

    /// Просьбу выполнили — или ждать её больше нечего: кого поняли, тот примерен, остальных просим ещё раз.
    fn fitted(&mut self, at_us: i64, tell: &mut dyn FnMut(Event)) {
        let (mut wrong, mut slept) = (false, false);
        for place in Place::ALL {
            let at = place as usize;
            if !self.worn[at] || !self.tracks[at].alive() || self.mounts[at].is_some() {
                continue;
            }
            let fit = &self.fittings[at];
            match if place == Place::Board { fit.board(self.front) } else { fit.mount(place) } {
                Ok(mount) => self.mounts[place as usize] = Some(mount),
                Err(why) => {
                    wrong = true;
                    slept |= why == Misfit::Restless;
                    tell(Event::Misfit(place, why));
                }
            }
        }
        self.tries += 1;
        if wrong && self.tries < TRIES {
            if slept {
                self.stage = Stage::Gathering; // стойку датчик проспал, и одними приседаниями её не вернуть
                return;
            }
            for fitting in &mut self.fittings {
                fitting.again();
            }
            self.stage = Stage::Squatting { done: 0, down: false };
            self.until_us = at_us + SQUAT_US;
            // в жёстком ботинке голень вперёд не наклонить, а оторвал пятки — наклоняется вместе с ним
            tell(Event::Say("Не разобрал. Присядь ещё три раза, пониже и ровно. Пятки можно оторвать."));
            return;
        }
        let without = core::array::from_fn(|at| self.worn[at] && self.mounts[at].is_none());
        self.stage = Stage::Idle;
        tell(Event::Fitted { without });
        if without == [false; PLACES] {
            tell(Event::Say("Готово, датчики сидят."));
        } else {
            tell(Event::Say("Не все датчики понял, глянь на экран."));
        }
    }

    /// Числа позы, сглаженные. Кадры камеры сглаживать незачем: датчик дрожит, а кадр врёт целиком, и сглаженный он только шире.
    fn marks(&mut self) -> Marks {
        let mut now = marks(&self.pose, self.sport, self.front);
        if self.watched {
            return now;
        }
        for (value, easing) in now.iter_mut().zip(&mut self.easing) {
            *value = value.map(|value| easing.next(value, STEP_US as f32 / 1e6, EASE_S));
        }
        now
    }

    /// По каким датчикам виден кант: по самой доске, а нет на ней датчика — по голеням. Потерялся пакет-другой — это не повод
    /// переходить на других.
    fn edges(&self) -> &'static [Place] {
        const SHANKS: [Place; 2] = [Place::LeftShank, Place::RightShank];
        let works = |place: &Place| self.mounts[*place as usize].is_some() && self.tracks[*place as usize].alive();
        if self.sport == Sport::Board && works(&Place::Board) {
            &[Place::Board]
        } else if SHANKS.iter().any(works) {
            &SHANKS
        } else {
            &[]
        }
    }

    /// Наклон канта, влево — плюс: на доске — на пятки или на носки, на лыжах — вбок.
    fn swing(&self) -> Option<f32> {
        let leans = || self.edges().iter().filter_map(|&place| self.pose.lean(place));
        let count = leans().count();
        if count == 0 {
            return None;
        }
        let sum: f32 = leans().map(|lean| if self.sport == Sport::Board { lean.forward } else { lean.right }).sum();
        let toes_go_left = self.sport == Sport::Board && self.front == Side::Right;
        Some(sum / count as f32 * if toes_go_left { 1.0 } else { -1.0 })
    }

    /// Кант: голени — от того, как они стоят, когда человек едет прямо. На примерке он стоял столбом, а едет, подогнув
    /// колени, и голени смотрят вперёд: без поправки дуги на носках выходили бы длиннее, а на пятках — короче. Едет прямо —
    /// это когда тело перестаёт поворачивать в одну сторону и вот-вот начнёт в другую.
    fn edge(&mut self) -> Option<f32> {
        let swing = self.swing()?;
        // тело качается и внутри дуги, поэтому поворот сглажен — и кант вместе с ним: отстают они одинаково
        let [slow_swing, slow_yaw] = &mut self.slow;
        let dt = STEP_US as f32 / 1e6;
        let flat = slow_swing.next(swing, dt, SLOW_S);
        let left = slow_yaw.next(self.pose.yaw.unwrap_or_default(), dt, SLOW_S) > 0.0;
        if left != self.went_left && (flat - self.neutral).abs() < NEARLY_FLAT {
            self.neutral += NEUTRAL_SHARE * (flat - self.neutral);
        }
        self.went_left = left;
        Some(swing - self.neutral)
    }

    /// Едет ли плугом. Лыжи тогда стоят на разных кантах, и по среднему двух голеней поворота не видно: видно его по тому,
    /// как поворачивает тело.
    fn ploughs(&mut self, at_us: i64) -> bool {
        let shanks = self.pose.shank(Side::Left).zip(self.pose.shank(Side::Right));
        let wedge = shanks.map_or(0.0, |(left, right)| left.right - right.right);
        if self.sport != Sport::Ski || wedge < WEDGE {
            self.wedge_us = None;
        } else if at_us - *self.wedge_us.get_or_insert(at_us) >= WEDGE_HELD_US {
            self.ploughed_us = at_us;
        }
        at_us - self.ploughed_us < WEDGE_KEPT_US
    }

    /// Поворот одним числом, влево — плюс: как поворачивает тело и насколько при этом завалилось.
    fn body(&mut self, at_us: i64) -> Option<f32> {
        let yaw = self.pose.yaw?;
        let up = self.tracks[self.middle? as usize].at(at_us)?.up();
        self.wobble = self.sway.next(up, yaw, STEP_US as f32 / 1e6);
        let Wobble { into, over, sure, along, .. } = self.wobble;
        self.kinds.posed(at_us, yaw, [into, along], STEP_US as f32 / 1e6);
        if sure > LEANS {
            let [left, right] = self.leaned;
            self.leaned = [left.max(over), right.max(-over)];
        }
        Some(yaw + LEAN * into * sure)
    }

    /// Датчик на доске приклеен на глаз: по первым перекладкам поправить, куда смотрит нос.
    fn aim(&mut self, at_us: i64) {
        let board = Place::Board as usize;
        if self.edges() != [Place::Board] || self.rides(at_us) != Slides::Yes {
            return;
        }
        let Some((mount, spin)) = self.mounts[board].zip(self.tracks[board].spin(at_us)) else { return };
        if let Some(better) = self.nose.next(&mount, spin, STEP_US as f32 / 1e6) {
            self.mounts[board] = Some(better);
        }
    }

    fn riding(&mut self, at_us: i64, tell: &mut dyn FnMut(Event)) {
        self.aim(at_us);
        let by_edge = !self.ploughs(at_us) && !self.edges().is_empty();
        self.by_edge = by_edge;
        let slides = self.slides(at_us);
        let sight = match slides {
            _ if by_edge => BY_EDGE,
            Some(_) => BY_BODY,
            None => BY_BODY_BLIND,
        };
        let long = at_us - self.run.to_us >= OVER_US;
        let over = match slides {
            Some(Slides::No) => true,
            Some(Slides::Yes) => long && self.height.sinks() == Some(false), // бугель тянет в гору
            Some(Slides::Maybe) | None => long,
        };
        if over {
            self.over(tell);
        }
        self.lifted(at_us, slides, tell);
        self.landed(at_us, tell);
        match self.rides(at_us) {
            Slides::No => {
                self.early = [None; EARLY];
                self.sway.forget();
                self.kinds.forget();
            }
            Slides::Maybe => {}
            Slides::Yes => {
                let early = core::mem::take(&mut self.early);
                if slides.is_some() {
                    let fresh = |(turn, ..): &Waits| at_us - turn.to_us < EARLY_US;
                    early.into_iter().flatten().filter(fresh).for_each(|waits| self.turned(at_us, waits, tell));
                } // а телефон замолк совсем — ехал ли тогда, уже не узнать
            }
        }
        let Some(swing) = (if by_edge { self.edge() } else { self.body(at_us) }) else { return };
        if at_us - core::mem::replace(&mut self.seen_us, at_us) > LOST_US {
            self.turns = None;
        }
        let now_marks = self.marks();
        let turns = match &mut self.turns {
            Some((turns, by)) if *by == sight => turns,
            other => &mut other.insert((Turns::new(sight), sight)).0,
        };
        match turns.next(at_us, swing, STEP_US as f32 / 1e6) {
            Now::Straight => {
                self.leaned = [0.0; 2];
                self.sway.arcs();
            }
            Now::Turning { deeper } => {
                if deeper {
                    self.deepest = now_marks;
                }
            }
            Now::Done(turn) => {
                let tilt = self.sway.arcs()[turn.side as usize];
                let [rough, entry] = [Rough::between, Rough::entry].map(|of| of(&self.rough, turn.from_us, turn.to_us));
                let heels = (self.sport == Sport::Board).then_some(self.front);
                let kind = self.kinds.arc(turn.side, turn.from_us, turn.to_us, heels);
                let turn = Turn { rough, entry, tilt, kind, ..turn };
                let mut marks = self.deepest;
                let leaned = core::mem::take(&mut self.leaned)[turn.side as usize];
                let seen = leaned > 0.0 || self.wobble.wide > WOBBLES;
                marks[Mark::Lean as usize] = (seen && !self.by_edge).then_some(leaned);
                if !self.by_edge {
                    marks[Mark::ShinGap as usize] = None; // едет плугом и сам это знает
                }
                let waits = (turn, marks, self.high().before());
                match self.rides(at_us) {
                    Slides::Yes => self.turned(at_us, waits, tell),
                    Slides::Maybe => {
                        self.early.rotate_left(1);
                        self.early[EARLY - 1] = Some(waits);
                    }
                    Slides::No => {} // повернулся, но не едет
                }
            }
        }
    }

    /// Прыгнул — и едет дальше. Прыгают и стоя, сбить с доски снег, и падая: таких прыжков не считаем.
    fn landed(&mut self, at_us: i64, tell: &mut dyn FnMut(Event)) {
        let Some(flight) = self.flew.filter(|flight| at_us - flight.landed_us >= ROLLS_US) else { return };
        self.flew = None;
        let after = self.rough.between(flight.landed_us, flight.landed_us + ROLLS_US);
        let rolls = after.is_some_and(|rough| rough > ROLLS);
        if !rolls || self.rides(at_us) != Slides::Yes {
            return;
        }
        let record = self.record_s > 0.0 && flight.seconds > self.record_s;
        self.record_s = self.record_s.max(flight.seconds);
        (self.run.jumps, self.run.air_s) = (self.run.jumps + 1, self.run.air_s.max(flight.seconds));
        tell(Event::Jump(flight.seconds, record));
    }

    /// Был поворот: в счёт, на экран и тренеру.
    fn turned(&mut self, at_us: i64, (turn, mut marks, from_m): Waits, tell: &mut dyn FnMut(Event)) {
        let other = self.last.filter(|last| last.side != turn.side);
        let linked = other.filter(|last| turn.from_us - last.to_us < LINKED_US);
        // по мягкому снегу едет тихо, не заваливаясь: дуга есть, а судить о ней не по чему
        let soft = self.snow.soft() || self.snow.slides(at_us).is_some_and(|slides| slides != Slides::Yes);
        let (rough, entry) = (turn.rough.filter(|_| !soft), turn.entry.filter(|_| !soft));
        marks[Mark::Arc as usize] = linked.map(|last| 100.0 * turn.seconds() / last.seconds());
        marks[Mark::Rough as usize] =
            linked.and_then(|last| last.rough).zip(entry).map(|(last, entry)| 100.0 * entry / last.max(1e-3));
        let lean = marks[Mark::Lean as usize].filter(|lean| *lean > 0.0);
        let leans = lean.zip(core::mem::replace(&mut self.last_lean, lean)).filter(|_| linked.is_some());
        marks[Mark::LeanShare as usize] = leans.map(|(now, last)| 100.0 * now / last);
        // с груди ног не видно
        let legs = |value: Option<f32>| value.filter(|_| self.middle != Some(Place::Chest));
        // как телефон сел в карман, так завал и протекает в наклон вдоль доски, на пятках и на носках — с разным знаком: судим две дуги вместе
        let both = linked.and_then(|last| last.kind.eight).zip(turn.kind.eight);
        let eight = both.map(|(last, now)| (last + now) / 2.0);
        (marks[Mark::Bend as usize], marks[Mark::Eight as usize]) = (legs(turn.kind.bend), legs(eight));
        marks[Mark::Slip as usize] = turn.kind.twisted(lean.unwrap_or_default());
        marks[Mark::Radius as usize] = turn.kind.radius;
        (self.last, self.rode_us) = (Some(turn), at_us);
        if self.run.turns() == 0 {
            self.run.from_m = from_m;
        }
        self.run.swaps += u16::from(other.is_some());
        // толкаться ногой от подъёмника тоже мягко: слышны спутники — верим им
        let rides = if self.sky.heard(at_us) {
            self.sky.slides(at_us) == Some(Slides::Yes) && !self.snow.hums(at_us)
        } else {
            self.snow.soft()
        };
        self.run.seen += u16::from(rides);
        self.chain = if linked.is_some() { self.chain + 1 } else { 1 };
        self.run.chain = self.run.chain.max(self.chain);
        let edge = (self.by_edge && self.edges() == [Place::Board]).then_some(turn.most);
        let angle = &mut marks[Mark::Angle as usize];
        *angle = angle.map(|angle| if turn.side == self.front { -angle } else { angle }); // к носкам — плюс, а нужно — в поворот
        self.run.add(&turn, [rough, lean, edge, *angle]);
        self.judge(marks[Mark::Lean as usize].filter(|lean| *lean <= 0.0).map(|_| turn.tilt));
        self.run.to_m = self.high().now().or(self.run.to_m);
        let side = match (self.sport, turn.side == self.front, turn.side) {
            (Sport::Board, true, _) => When::Heel,
            (Sport::Board, false, _) => When::Toe,
            (_, _, Side::Left) => When::Left,
            (_, _, Side::Right) => When::Right,
        };
        let whens = [When::Turn, side];
        // один телефон советует, только когда уже ясно, что это спуск
        let judged = self.by_edge || self.descends() && (!soft || self.drill.is_some_and(|drill| !drill.by_ear()));
        let good = self.drill.filter(|_| judged).and_then(|_| self.coach.met(&whens, &marks));
        if let Some(good) = good {
            for at in [0, if turn.side == self.front { 1 } else { 2 }] {
                let (seen, well) = &mut self.run.kept[at];
                (*seen, *well) = (*seen + 1, *well + u16::from(good));
            }
        }
        tell(Event::Turn(Turn { good, ..turn }, marks));
        if judged {
            if let Some(words) = self.coach.look(at_us, &whens, &marks) {
                tell(Event::Say(words));
            }
        }
    }

    /// Спуск это или он толкается ногой по ровному: дуги чередуются, а на доске в них ещё и заваливаются — толчок наклоняет как попало.
    /// По пологому и мягкому едут, почти не ложась: там довольно и того, что точно едет.
    pub fn descends(&self) -> bool {
        let astray = self.run.astray + self.unsure.iter().flatten().count() as u16;
        let leans = self.sport != Sport::Board || 2 * astray <= self.run.turns();
        self.run.sure() && (leans || self.run.vouched())
    }

    /// Качался в дуге, а завалился ли в неё, не видно, — дуга ждёт. Ясно, куда клонится телефон, — судим все, что ждали.
    fn judge(&mut self, doubtful: Option<Vec3>) {
        if doubtful.is_some() {
            self.unsure.rotate_left(1);
            let forgotten = core::mem::replace(&mut self.unsure[UNSURE - 1], doubtful);
            self.run.astray += u16::from(forgotten.is_some());
        }
        if let Some(axis) = self.sway.axis().filter(|_| self.wobble.sure > LEANS) {
            let past = core::mem::replace(&mut self.unsure, [None; UNSURE]);
            self.run.astray += past.iter().flatten().filter(|tilt| tilt.dot(axis) < INTO).count() as u16;
        }
    }

    /// Отрезок кончился — если он был.
    fn over(&mut self, tell: &mut dyn FnMut(Event)) {
        if self.descends() {
            let run = self.summary();
            self.whole.join(&run);
            self.parts += 1;
            tell(Event::Run(run));
        }
        if self.run.turns() > 0 {
            (self.last, self.run, self.unsure) = (None, Run::default(), [None; UNSURE]);
            if self.parts > 0 {
                self.coach.onward();
            } else {
                self.coach = self.fresh();
            }
        }
    }

    /// Не на подъёмнике ли уже: давно не едет или поднялся. Тогда спуск кончился, и следующий отрезок — уже другого спуска.
    fn lifted(&mut self, at_us: i64, slides: Option<Slides>, tell: &mut dyn FnMut(Event)) {
        let now_m = self.high().now();
        if slides == Some(Slides::Yes) && self.height.sinks() != Some(false) {
            self.rode_us = at_us;
        }
        if self.parts == 0 {
            self.low_m = now_m;
            return;
        }
        self.low_m = self.low_m.zip(now_m).map(|(low, now)| low.min(now)).or(self.low_m).or(now_m);
        let rises = self.high().fell().is_some_and(|fell| fell < 0.0);
        let climbed = rises && self.low_m.zip(now_m).is_some_and(|(low, now)| now - low > LIFT_M);
        if climbed || at_us - self.rode_us >= LIFT_US {
            self.descents += 1;
            let whole = core::mem::take(&mut self.whole);
            tell(Event::Descent(self.descents, whole, self.past.replace(whole)));
            (self.parts, self.coach) = (0, self.fresh());
        }
    }

    /// Как быстро поворачивается самый непоседливый датчик, °/с.
    fn quickest(&self, at_us: i64, turns: &[Option<Quat>; PLACES]) -> Option<f32> {
        let speeds = turns.iter().zip(&self.tracks).filter_map(|(now, track)| {
            let change = (*now)? * track.at(at_us - 100_000)?.back();
            Some(degrees(2.0 * libm::acosf(change.w.abs().min(1.0))) * 10.0)
        });
        speeds.fold(None, |most: Option<f32>, speed| Some(most.map_or(speed, |most| most.max(speed))))
    }

    /// Телефон в кармане штанов: стойка — любая спокойная поза, в которой он торчком, а наклон бедра — наклон от неё. На
    /// столе и внизу приседания он лежит плашмя, и за стойку их не примешь.
    fn level(&mut self, at_us: i64, turns: &[Option<Quat>; PLACES], tell: &mut dyn FnMut(Event)) {
        let calm = self.quickest(at_us, turns).is_some_and(|speed| speed < CALM);
        for place in THIGHS.map(|place| place as usize) {
            let Some(turn) = turns[place] else { continue };
            if self.levelled {
                let tilt = self.fittings[place].tilt(turn);
                self.pose.leans[place] = Some(Lean { forward: -tilt, right: 0.0, total: tilt });
            }
            if !calm || turn.up().z.abs() > UPRIGHT {
                self.calm_us = None;
                continue;
            }
            let since = *self.calm_us.get_or_insert(at_us);
            if at_us - since >= CALM_US {
                self.fittings[place] = Fitting::default();
                self.fittings[place].stand(turn);
                if !self.levelled {
                    self.levelled = true;
                    tell(Event::Say("Можно приседать."));
                }
            }
        }
    }

    fn lifting(&mut self, at_us: i64, tell: &mut dyn FnMut(Event)) {
        let marks = self.marks();
        let (knee, thigh) = (marks[Mark::Knee as usize], marks[Mark::Thigh as usize]);
        let seen = if self.watched {
            thigh.map(|thigh| (thigh, BY_EYE))
        } else {
            knee.map(|knee| (knee, BY_KNEE)).or(thigh.map(|thigh| (thigh, BY_THIGH)))
        };
        let Some((bend, dip)) = seen else { return };
        let (rep, deeper) = self.reps.next(at_us, bend, dip);
        if deeper {
            self.deepest = marks;
        }
        let Some(rep) = rep else { return };
        let mut marks = self.deepest;
        let full = match rep {
            Rep::Half(_) => false,
            Rep::Full(depth) if self.by_phone() => {
                let share = self.as_usual(depth);
                marks[Mark::Thigh as usize] = Some(share);
                share >= A_SQUAT
            }
            Rep::Full(_) => true,
        };
        if !full {
            // пока он не присел и дважды, это не поблажка себе, а человек устраивается. Но перед камерой он уже стоит, и если мелко дважды
            // подряд, молчать нельзя: он решит, что его не видят
            self.halves = self.halves.saturating_add(1);
            let in_earnest = self.run.reps > 1 || self.watched && self.halves > 1;
            if in_earnest && self.coach.quiet(at_us, HALF_US) {
                tell(Event::Say("Мелко, не считаю."));
            }
            return;
        }
        self.halves = 0;
        self.run.reps += 1;
        tell(Event::Rep(self.run.reps, marks));
        if let Some(words) = self.coach.look(at_us, &[When::Rep], &marks) {
            tell(Event::Say(words));
        }
    }

    /// Глубина против других приседаний подхода, %: сколько градусов бедра прячет карман, не узнать. Мерка — второе по глубине:
    /// один раз можно и за гантелью нагнуться.
    fn as_usual(&mut self, depth: f32) -> f32 {
        let [most, second] = self.lowest;
        self.lowest = if depth > most { [depth, most] } else { [most, second.max(depth)] };
        if second > 0.0 {
            100.0 * depth / second
        } else {
            100.0
        }
    }
}
