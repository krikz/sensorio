//! Половина ядра для телефона.
//!
//! Внутрь — пакеты датчиков по BLE и отсчёты собственного датчика телефона: в кармане он видит повороты и без остальных.
//! Наружу — события строками JSON и поза для рисунка. Для Андроида — [`android`].

pub mod check;
pub mod told;

#[cfg(target_os = "android")]
mod android;

use sensorio_motion::balance::{Balance, Spot, HEIGHT_M};
use sensorio_motion::body::{Mount, Place, Side, PLACES};
use sensorio_motion::coach::{Drill, Sport, RULES};
use sensorio_motion::fusion::Fusion;
use sensorio_motion::math::{Quat, Vec3};
use sensorio_motion::packet::{self, Sample};
use sensorio_motion::snow::Slides;
use sensorio_motion::trainer::{Event, Trainer};

/// Ускорение свободного падения: Андроид отдаёт м/с², ядро считает в g.
const G: f32 = 9.80665;
/// За столько секунд телефон верит акселерометру: быстрее, чем датчики на ногах. Ему нужен не кант до градуса, а отвес,
/// который не теряется; на записях настоящих спусков с 8 с он терялся, и треть поворотов вместе с ним.
const TRUST_S: f32 = 3.0;
/// А куда толкает вбок, видно лучше, если верить ему дольше: за дугу он сам валится вместе с ногой. С двадцатью секундами толчки сходятся со
/// спутниками лучше, чем с тремя, десятью и сорока.
const STEADY_S: f32 = 20.0;
/// Шаг, с которым телефон считает свой поворот, мкс.
const STEP_US: i64 = 10_000;
/// Молчал дольше — ориентация потеряна, начинаем заново.
const SILENT_US: i64 = 300_000;
/// Высота со спутников хуже стольких метров — не высота: первые секунды она ошибается и на семьдесят.
const CLOSE_M: f32 = 20.0;

/// Собственный датчик телефона. Просим сто отсчётов в секунду, а система отдаёт, как ей удобно: то 119, а включили камеру —
/// сразу четыреста. Фильтру нужен ровный шаг, поэтому время режем сами, и в каждом шаге — среднее того, что на него пришлось.
#[derive(Default)]
struct Own {
    fusion: Option<Fusion>,
    /// То же, но акселерометру верит дольше: для толчков вбок.
    steady: Option<Fusion>,
    last_us: i64,
    /// Начатый шаг: докуда он и что в нём уже набралось — отсчёты, умноженные на их доли шага.
    until_us: i64,
    sum: Sample,
}

impl Own {
    /// Отсчёт — и повороты, которые стали известны, а с ними куда тянуло, g, в земных осях.
    fn next(&mut self, at_us: i64, sample: Sample) -> Vec<(i64, Quat, Vec3)> {
        if at_us <= self.last_us {
            return Vec::new();
        }
        let silent = at_us - self.last_us > SILENT_US;
        let Some(fusion) = self.fusion.as_mut().filter(|_| !silent) else {
            let fusion = |trust_s| {
                let mut fusion = Fusion::trusting(1e6 / STEP_US as f32, trust_s);
                fusion.set_zero(Vec3::default()); // ноль гироскопа Андроид вычитает сам
                Some(fusion)
            };
            let (fusion, steady) = (fusion(TRUST_S), fusion(STEADY_S));
            *self = Own { fusion, steady, last_us: at_us, until_us: at_us + STEP_US, sum: Sample::default() };
            return Vec::new();
        };
        let mut known = Vec::new();
        while self.last_us < at_us {
            let to_us = at_us.min(self.until_us);
            let share = (to_us - self.last_us) as f32 / STEP_US as f32;
            self.sum.gyro = self.sum.gyro + sample.gyro * share;
            self.sum.accel = self.sum.accel + sample.accel * share;
            self.last_us = to_us;
            if to_us == self.until_us {
                let whole = core::mem::take(&mut self.sum);
                let steady = self.steady.as_mut().map_or(Quat::NONE, |fusion| fusion.next(whole));
                known.push((to_us, fusion.next(whole), steady.turn(whole.accel)));
                self.until_us += STEP_US;
            }
        }
        known
    }
}

pub struct Phone {
    trainer: Trainer,
    sport: Sport,
    front: Side,
    own: [Own; PLACES],
    /// Где центр тяжести над доской — по датчику на теле (`balance.rs`) и где он был последний раз, м.
    balance: Balance,
    spot: Option<Spot>,
    /// Как последний раз сидел телефон: откуда у него отвес.
    upright: Option<Quat>,
}

impl Phone {
    pub fn new(sport: Sport, front: Side) -> Self {
        let balance = Balance::new(front, HEIGHT_M);
        Phone {
            trainer: Trainer::new(sport, front),
            sport,
            front,
            own: Default::default(),
            balance,
            spot: None,
            upright: None,
        }
    }

    /// Оттачивать одно — тренер просит только об этом, и у каждой дуги видно, вышло ли. Пусто — всё подряд.
    pub fn drill(&mut self, drill: Option<Drill>) {
        self.trainer.drill(drill);
    }

    /// Примерить датчики, которые человек надел: они — битами по порядку мест.
    pub fn fit(&mut self, worn: u32) {
        self.trainer.fit(&places(worn));
    }

    /// Поехали с этими датчиками; ноль — с одним телефоном.
    pub fn go(&mut self, worn: u32) {
        self.trainer.go(&places(worn));
    }

    /// Пакет датчика; в нём ещё заряд и состояние.
    pub fn packet(&mut self, place: Place, bytes: &[u8], arrived_us: i64) -> Option<packet::Pose> {
        self.trainer.heard(place, bytes, arrived_us)
    }

    /// Отсчёт телефона: гироскоп, рад/с, и акселерометр, м/с².
    pub fn moved(&mut self, place: Place, at_us: i64, gyro: [f32; 3], accel: [f32; 3]) {
        let vec = |v: [f32; 3]| Vec3::new(v[0], v[1], v[2]);
        let sample = Sample { gyro: vec(gyro), accel: vec(accel) * (1.0 / G) };
        let dt = ((at_us - self.own[place as usize].last_us) as f32 / 1e6).clamp(0.0, 0.1);
        self.trainer.shook(at_us, sample.accel.norm());
        for (time, turn, pull) in self.own[place as usize].next(at_us, sample) {
            self.trainer.moved(place, time, turn);
            self.trainer.pushed(place, time, pull, STEP_US as f32 / 1e6);
            self.upright = Some(turn);
        }
        if let Some(upright) = self.upright.filter(|_| place != Place::Board) {
            self.spot = self.balance.next(upright.up(), sample.gyro, sample.accel, dt).or(self.spot);
        }
    }

    /// Давление воздуха по барометру телефона, гПа.
    pub fn pressed(&mut self, at_us: i64, hpa: f32) {
        self.trainer.rose(at_us, 44_330.0 * (1.0 - (hpa / 1013.25).powf(0.1903)));
    }

    /// Место со спутников: высота и насколько ей верить, м, и скорость, м/с; чего телефон не знает — NaN.
    pub fn placed(&mut self, at_us: i64, metres: f32, close_m: f32, speed: f32) {
        if (close_m.is_nan() || close_m <= CLOSE_M) && metres.is_finite() && speed.is_finite() {
            self.trainer.placed(at_us, metres, speed);
        }
    }

    /// Дойти до нынешнего времени: события, по строке JSON на каждое.
    pub fn run(&mut self, now_us: i64) -> Vec<String> {
        let (sport, front) = (self.sport, self.front);
        let mut lines = Vec::new();
        self.trainer.run(now_us, &mut |event: Event| lines.push(told::json(&event, sport, front)));
        lines
    }

    /// Едет ли человек сейчас.
    pub fn rides(&self, now_us: i64) -> Slides {
        self.trainer.rides(now_us)
    }

    /// Итог спуска, который ещё не кончился: нажали «стоп». Останавливался по дороге — сперва, молча, последний отрезок, а потом всё вместе.
    pub fn sum_up(&self) -> Vec<String> {
        let (run, sure) = (self.trainer.summary(), self.trainer.descends());
        let descent = self.trainer.descent();
        let mut lines = Vec::new();
        if sure || descent.is_none() && run.turns() + run.reps > 0 {
            let say = told::spoken(&run, self.sport);
            lines.push(told::ridden("run", &run, &say, (descent.is_none(), sure), self.sport, self.front));
        }
        if let Some((number, whole, past)) = descent {
            lines.push(told::json(&Event::Descent(number, whole, past), self.sport, self.front));
        }
        lines
    }

    /// Столько спусков сегодня уже было, считая и до «стоп»: следующий — ещё на один больше.
    pub fn already(&mut self, descents: u16) {
        self.trainer.already(descents);
    }

    /// Что вышло в прошлом спуске — из его события `descent`, `kept`: «Стоп» между спусками не мешает их сравнить. Оттачивал тогда то же, что
    /// сейчас: сперва [`Phone::drill`].
    pub fn before(&mut self, kept: &[u16]) {
        let mut rules = [(0, 0); RULES];
        for (rule, pair) in rules.iter_mut().zip(kept.chunks_exact(2)) {
            *rule = (pair[0], pair[1].min(pair[0]));
        }
        self.trainer.before(rules);
    }

    /// Поза для рисунка, °: голень, бедро — левые и правые, таз, грудь, поворот тела в секунду; не видно — NaN.
    /// Куда человек давит на доску, от центра стойки, м: к пяткам и к носу — плюс; пока не знаем — NaN. Грубо: `balance.rs`.
    pub fn balance(&self) -> [f32; 2] {
        self.spot.map_or([f32::NAN; 2], |spot| [spot.across, spot.along])
    }

    /// Высота центра тяжести над доской, м: примерно половина роста.
    pub fn set_height(&mut self, height_m: f32) {
        if (0.5..1.5).contains(&height_m) {
            self.balance = Balance::new(self.front, height_m);
            self.spot = None;
        }
    }

    /// Качание тела для `listen --curve`: завал в поворот от обычного положения и от плоской доски, наклон вдоль пути, °, и насколько
    /// завал ходит вместе с поворотом.
    pub fn swayed(&self) -> [f32; 4] {
        let wobble = self.trainer.wobble();
        [wobble.into, wobble.over, wobble.along, wobble.sure]
    }

    pub fn drawn(&self) -> [f32; 7] {
        let pose = self.trainer.pose();
        let lean = |place| pose.lean(place).map_or(f32::NAN, |lean| lean.forward);
        [
            lean(Place::LeftShank),
            lean(Place::RightShank),
            lean(Place::LeftThigh),
            lean(Place::RightThigh),
            lean(Place::Pelvis),
            lean(Place::Chest),
            pose.yaw.unwrap_or(f32::NAN),
        ]
    }

    /// Как сидят датчики: по девять чисел на место, не примерен — NaN. Сохранить — и завтра не примерять заново.
    pub fn mounts(&self) -> Vec<f32> {
        self.trainer.mounts().iter().flat_map(|mount| mount.map_or([f32::NAN; 9], Mount::to_array)).collect()
    }

    pub fn wear(&mut self, saved: &[f32]) {
        for (place, row) in Place::ALL.into_iter().zip(saved.chunks_exact(9)) {
            if let Some(mount) = row.try_into().ok().and_then(Mount::from_array) {
                self.trainer.wear(place, mount);
            }
        }
    }
}

fn places(bits: u32) -> Vec<Place> {
    Place::ALL.into_iter().filter(|&place| bits >> place as u32 & 1 == 1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Сколько тянет телефон на ходу, м/с²: снег трясёт его на 0,15 g.
    fn rough(step: i32) -> f32 {
        let mixed = (step as u32 + 1).wrapping_mul(2_654_435_761);
        let hiss = ((mixed ^ mixed >> 15).wrapping_mul(2_246_822_519) >> 16) as f32 / 65_535.0 * 0.52 - 0.26;
        G * (1.0 + hiss)
    }

    /// Гироскоп телефона в нагрудном кармане, верх — его ось y: дуги по две секунды, тело поворачивает до `yaw` °/с и заваливается на 15°.
    fn swerve(second: f32, yaw: f32) -> [f32; 3] {
        let (sin, cos) = (second * std::f32::consts::FRAC_PI_2).sin_cos();
        [15.0 * std::f32::consts::FRAC_PI_2 * cos, yaw * sin, 0.0].map(f32::to_radians)
    }

    /// Телефон в нагрудном кармане: человек поехал, с шестой секунды крутит связанные повороты, 2 с влево и 2 с вправо, и стоит.
    #[test]
    fn a_phone_in_the_pocket_counts_turns() {
        let mut phone = Phone::new(Sport::Board, Side::Left);
        phone.go(0);
        let (mut turns, mut runs) = (Vec::new(), Vec::new());
        for step in 0..119 * 46 {
            // телефон обещал 100 отсчётов в секунду, а отдаёт 119
            let second = step as f32 / 119.0;
            let gyro = if (6.0..30.0).contains(&second) { swerve(second - 6.0, 50.0) } else { [0.0; 3] };
            let at_us = 7_000_000 + (f64::from(step) * 1e6 / 119.0) as i64;
            let pull = if second < 30.0 { rough(step) } else { G };
            phone.moved(Place::Chest, at_us, gyro, [0.0, pull, 0.0]);
            if step % 12 == 0 {
                for line in phone.run(at_us) {
                    let event: serde_json::Value = serde_json::from_str(&line).unwrap();
                    match event["is"].as_str().unwrap() {
                        "turn" => turns.push(event["side"].as_str().unwrap().to_owned()),
                        "run" => runs.push(event),
                        _ => {}
                    }
                }
            }
        }
        assert_eq!(turns.len(), 12, "{turns:?}");
        assert!(turns.chunks(2).all(|pair| pair == ["пятки", "носки"]), "{turns:?}");
        assert_eq!(runs.len(), 1);
        let said = runs[0]["say"].as_str().unwrap();
        println!("{said}");
        assert!(said.starts_with("Двенадцать поворотов."), "{said}");
    }

    /// Включили камеру, и гироскоп стал отдавать отсчёты вчетверо чаще: повороты от этого быстрее не стали.
    #[test]
    fn a_camera_speeds_up_the_gyro_but_not_the_turns() {
        let mut phone = Phone::new(Sport::Board, Side::Left);
        phone.go(0);
        let (mut at_us, mut step, mut most) = (5_000_000, 0, Vec::new());
        while at_us < 65_000_000 {
            let second = at_us as f32 / 1e6 - 5.0;
            phone.moved(Place::Chest, at_us, swerve(second, 50.0), [0.0, rough(step), 0.0]);
            if at_us % 100_000 == 0 {
                let told = phone.run(at_us).into_iter();
                let told = told.map(|line| serde_json::from_str::<serde_json::Value>(&line).unwrap());
                let turns = told.filter(|event| event["is"] == "turn");
                most.extend(turns.map(|event| event["most"].as_f64().unwrap()));
            }
            (step, at_us) = (step + 1, at_us + if second < 40.0 { 10_000 } else { 2_500 });
        }
        // первые повороты ядро ещё присматривается, куда лежит телефон; камера — с двадцатого
        assert!(most.len() > 25 && most[8..].iter().all(|turn| (turn / most[16] - 1.0).abs() < 0.1), "{most:?}");
    }

    /// На пятках ложится на тридцать градусов, на носках — на восемь: об этом и надо сказать.
    #[test]
    fn a_side_that_hardly_leans_is_told_about() {
        let mut phone = Phone::new(Sport::Board, Side::Left);
        phone.go(0);
        let (mut said, mut before) = (Vec::new(), 0.0);
        for step in 0..100 * 90 {
            let phase = (step as f32 / 100.0 * std::f32::consts::PI / 1.5).sin(); // дуги по полторы секунды
            let lean = phase * if phase > 0.0 { 30.0 } else { 8.0 };
            let gyro = [(lean - before) * 100.0, 40.0 * phase, 0.0].map(f32::to_radians);
            before = lean;
            let at_us = 5_000_000 + i64::from(step) * 10_000;
            phone.moved(Place::Chest, at_us, gyro, [0.0, rough(step), 0.0]);
            if step % 10 == 0 {
                let told =
                    phone.run(at_us).into_iter().map(|line| serde_json::from_str::<serde_json::Value>(&line).unwrap());
                said.extend(told.filter(|event| event["is"] == "say"));
            }
        }
        assert!(!said.is_empty() && said.iter().all(|event| event["say"] == "На носках ложись смелее."), "{said:?}");
        let total = phone.sum_up().concat();
        println!("{total}");
        assert!(total.contains(" Завал на носках — "), "{total}");
    }

    /// Телефон в нагрудном кармане: едет по этим отрезкам, с и до, остальное время стоит или сидит. Высота, м, — если барометр есть.
    fn ridden(
        rides: &[(f32, f32)],
        until: f32,
        metres: impl Fn(f32) -> Option<f32>,
    ) -> (Phone, Vec<(f32, serde_json::Value)>) {
        let mut phone = Phone::new(Sport::Board, Side::Left);
        phone.go(0);
        rode(phone, rides, until, metres)
    }

    /// То же с телефоном, который уже что-то знает.
    fn rode(
        mut phone: Phone,
        rides: &[(f32, f32)],
        until: f32,
        metres: impl Fn(f32) -> Option<f32>,
    ) -> (Phone, Vec<(f32, serde_json::Value)>) {
        let mut told = Vec::new();
        for step in 0..(until * 100.0) as i32 {
            let second = step as f32 / 100.0;
            let at_us = 5_000_000 + i64::from(step) * 10_000;
            let rides = rides.iter().any(|(from, to)| (*from..*to).contains(&second));
            let (gyro, pull) = if rides { (swerve(second, 50.0), rough(step)) } else { ([0.0; 3], G) };
            phone.moved(Place::Chest, at_us, gyro, [0.0, pull, 0.0]);
            if step % 20 == 0 {
                if let Some(metres) = metres(second) {
                    phone.pressed(at_us, 1013.25 * (1.0 - metres / 44_330.0).powf(1.0 / 0.1903));
                }
                told.extend(phone.run(at_us).iter().map(|line| (second, serde_json::from_str(line).unwrap())));
            }
        }
        (phone, told)
    }

    fn only<'a>(told: &'a [(f32, serde_json::Value)], is: &str) -> Vec<(f32, &'a serde_json::Value)> {
        told.iter().filter(|(_, event)| event["is"] == is).map(|(second, event)| (*second, event)).collect()
    }

    /// Отдышался посреди горы — спуск всё тот же. Долго не едет — он на подъёмнике, и дальше уже второй.
    #[test]
    fn a_descent_lasts_from_lift_to_lift() {
        let rides = [(10.0, 50.0), (90.0, 130.0), (250.0, 290.0), (700.0, 740.0)];
        let (phone, told) = ridden(&rides, 1000.0, |_| None);
        let (runs, descents) = (only(&told, "run"), only(&told, "descent"));
        assert_eq!(runs.len(), 4, "{runs:?}");
        assert_eq!(descents.len(), 2, "{descents:?}");
        let [(first_at, first), (_, second)] = descents[..] else { unreachable!() };
        println!("{first_at}: {}\n{}", first["say"], second["say"]);
        assert!((520.0..540.0).contains(&first_at), "{first_at}");
        assert_eq!((&first["turns"], &first["aloud"]), (&60.into(), &true.into()));
        assert!(first["say"].as_str().unwrap().starts_with("Первый спуск: 60 поворотов"), "{first}"); // по двадцать на отрезок
        assert!(first["say"].as_str().unwrap().contains(" за 5 минут. На пятках дуга "), "{first}");
        // на остановке — коротко, весь разбор — на подъёмнике
        assert_eq!((&second["turns"], &second["aloud"]), (&20.into(), &true.into()));
        assert_eq!(runs[3].1["say"], "Двадцать поворотов.");
        assert!(phone.sum_up().is_empty());
    }

    /// «Стоп» между спусками, и запись новая, — а сравнить всё равно есть с чем: прошлый ядру напомнили.
    #[test]
    fn the_last_descent_survives_the_stop() {
        let (_, told) = ridden(&[(10.0, 90.0)], 400.0, |_| None);
        let first = only(&told, "descent")[0].1;
        let kept: Vec<u16> = first["kept"].as_array().unwrap().iter().map(|one| one.as_u64().unwrap() as u16).collect();
        assert_eq!(kept.len(), 2 * RULES);
        let arcs = kept.chunks(2).max_by_key(|pair| pair[0]).unwrap();
        assert!(arcs[0] >= 15 && arcs[0] == arcs[1], "{kept:?}"); // дуги ровные: о них и говорить нечего
        assert!(!first["say"].as_str().unwrap().contains(" из десяти"), "{first}");
        let worse: Vec<_> = kept.chunks(2).flat_map(|pair| [pair[0], pair[1] / 3]).collect();
        let mut phone = Phone::new(Sport::Board, Side::Left);
        phone.go(0);
        phone.before(&kept[..1]); // обрезанное не роняет
        phone.before(&worse);
        let (_, told) = rode(phone, &[(10.0, 90.0)], 400.0, |_| None);
        let said = only(&told, "descent")[0].1["say"].as_str().unwrap();
        println!("{said}");
        assert!(said.ends_with(" из десяти, а было три."), "{said}");
    }

    /// «Стоп» посреди второго отрезка: его самого — молча, в счёт дня, а вслух — весь спуск, и номер у него за день, а не за запись.
    #[test]
    fn stopped_by_hand_the_whole_descent_is_told() {
        let (mut phone, told) = ridden(&[(10.0, 50.0), (90.0, 130.0)], 131.0, |_| None);
        let runs = only(&told, "run");
        assert_eq!(runs.len(), 1);
        assert_eq!(
            (&runs[0].1["aloud"], &runs[0].1["sure"], &runs[0].1["turns"]),
            (&true.into(), &true.into(), &20.into())
        );
        phone.already(6);
        let lines: Vec<serde_json::Value> =
            phone.sum_up().iter().map(|line| serde_json::from_str(line).unwrap()).collect();
        println!("{lines:?}");
        let [piece, whole] = &lines[..] else { panic!("{lines:?}") };
        assert_eq!((&piece["is"], &piece["aloud"], &piece["sure"]), (&"run".into(), &false.into(), &true.into()));
        assert_eq!((&whole["is"], &whole["aloud"]), (&"descent".into(), &true.into()));
        let count = |event: &serde_json::Value| event["turns"].as_u64().unwrap();
        assert_eq!(count(whole), 20 + count(piece));
        assert_eq!((&whole["from_us"], &whole["to_us"]), (&runs[0].1["from_us"], &piece["to_us"]));
        assert!(whole["say"].as_str().unwrap().starts_with("Седьмой спуск: "), "{whole}");
    }

    /// Прыгнул и едет — сказать, а дольше прошлого — так и сказать. Упал после прыжка или прыгает стоя, сбить с доски снег, — промолчать.
    #[test]
    fn a_jump_counts_only_when_he_rides_on() {
        let told = |rides_s: f32, jumps: &[(f32, f32)]| {
            let mut phone = Phone::new(Sport::Ski, Side::Left);
            phone.go(0);
            let mut events = Vec::new();
            for step in 0..100 * 90 {
                let second = step as f32 / 100.0;
                let at_us = 5_000_000 + i64::from(step) * 10_000;
                let rides = (10.0..rides_s).contains(&second);
                let pull = jumps.iter().find_map(|&(from, aloft)| match second - from {
                    since if (-0.2..0.0).contains(&since) => Some(2.2 * G),
                    since if (0.0..aloft).contains(&since) => Some(0.25 * G),
                    since if (aloft..aloft + 0.08).contains(&since) => Some(4.0 * G),
                    _ => None,
                });
                let gyro = if rides { swerve(second, 50.0) } else { [0.0; 3] };
                let pull = pull.unwrap_or(if rides { rough(step) } else { G });
                phone.moved(Place::Chest, at_us, gyro, [0.0, pull, 0.0]);
                if step % 20 == 0 {
                    let lines = phone.run(at_us);
                    events.extend(lines.iter().map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap()));
                }
            }
            let jumped: Vec<_> = events.iter().filter(|event| event["is"] == "jump").cloned().collect();
            (jumped, events.iter().rfind(|event| event["is"] == "run").map(|run| run["rows"][0].clone()))
        };
        let (jumped, row) = told(70.0, &[(30.0, 0.8), (40.0, 0.5), (50.0, 1.2)]);
        println!("{jumped:?}");
        let said = jumped.iter().map(|event| event["say"].as_str().unwrap().split_once(' ').unwrap().0);
        assert_eq!(said.collect::<Vec<_>>(), ["Прыжок!", "Прыжок!", "Рекорд!"]);
        assert!((jumped[0]["seconds"].as_f64().unwrap() - 0.8).abs() < 0.15, "{jumped:?}");
        assert!(row.unwrap().as_str().unwrap().starts_with("прыжки: 3, самый долгий 1,"));
        assert!(told(30.9, &[(30.0, 0.8)]).0.is_empty()); // приземлился и лежит
        assert!(told(10.0, &[(30.0, 0.8), (40.0, 0.8)]).0.is_empty()); // стоит
    }

    /// Двадцать секунд он ещё и машет руками, и куда клонится телефон, не понять. Перестал — видно, и прежние дуги не пропали. А кто не
    /// заваливается вовсе, тот не едет, а толкается ногой.
    #[test]
    fn arcs_ridden_before_the_lean_is_known_are_not_lost() {
        let told = |leans: f32, waves_s: f32| {
            let mut phone = Phone::new(Sport::Board, Side::Left);
            phone.go(0);
            let mut runs = Vec::new();
            for step in 0..100 * 80 {
                let second = step as f32 / 100.0;
                let [lean, yaw, _] = if (6.0..66.0).contains(&second) { swerve(second - 6.0, 50.0) } else { [0.0; 3] };
                let waves = if (6.0..6.0 + waves_s).contains(&second) { 2.4 * (second * 5.0).cos() } else { 0.0 };
                let at_us = 5_000_000 + i64::from(step) * 10_000;
                let pull = if second < 66.0 { rough(step) } else { G };
                phone.moved(Place::Chest, at_us, [leans * lean, yaw, waves], [0.0, pull, 0.0]);
                if step % 10 == 0 {
                    let lines = phone.run(at_us);
                    let events = lines.iter().map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap());
                    runs.extend(events.filter(|event| event["is"] == "run"));
                }
            }
            runs
        };
        let runs = told(1.0, 20.0);
        println!("{runs:?}");
        assert_eq!(runs.len(), 1);
        assert!(runs[0]["say"].as_str().unwrap().starts_with("Тридцать поворотов."), "{runs:?}");
        assert!(told(0.0, 60.0).is_empty());
    }

    /// С барометром ждать незачем: короткий бугель поднял на двадцать метров — спуск кончился.
    #[test]
    fn a_barometer_sees_the_lift_at_once() {
        let metres = |second: f32| {
            let down = (second - 8.0).clamp(0.0, 42.0) + (second - 158.0).clamp(0.0, 42.0);
            Some(900.0 - 1.5 * down + 1.5 * (second - 60.0).clamp(0.0, 42.0) + 0.2 * (second * 1.3).sin())
        };
        let (_, told) = ridden(&[(10.0, 50.0), (160.0, 200.0)], 215.0, metres);
        let descents = only(&told, "descent");
        assert_eq!(descents.len(), 1, "{descents:?}");
        assert!((70.0..80.0).contains(&descents[0].0), "{descents:?}");
    }

    /// Мягкий снег трясёт вчетверо слабее укатанного и медленно. Едет ли человек, слышно не сразу, а со спутников видно с первых дуг; учить там не по
    /// чему, и тренер молчит. Повезли в гору — спуск кончился, четырёх минут ждать незачем. А машина под гору гудит часто: это не спуск.
    #[test]
    fn soft_snow_is_a_ride_and_a_car_is_not() {
        let ride = |shakes_a_second: f32, sky: bool| {
            let mut phone = Phone::new(Sport::Board, Side::Left);
            phone.go(0);
            let mut told = Vec::new();
            for step in 0..100 * 120 {
                let second = step as f32 / 100.0;
                let at_us = 5_000_000 + i64::from(step) * 10_000;
                let rides = (6.0..50.0).contains(&second);
                let gyro = if rides { swerve(second - 6.0, 50.0) } else { [0.0; 3] };
                let phase = second * shakes_a_second * std::f32::consts::PI + 2.0 * (second * 0.7).sin();
                let noise = 0.01 * (rough(step) / G - 1.0); // датчик шумит и в тишине
                let shakes = noise + if rides { 0.065 * phase.sin() } else { 0.0 };
                phone.moved(Place::Chest, at_us, gyro, [0.0, G * (1.0 + shakes), 0.0]);
                if sky && step % 100 == 0 {
                    let metres = 2200.0 - 1.5 * (second - 6.0).clamp(0.0, 44.0) + 1.5 * (second - 70.0).max(0.0);
                    let speed = if rides { 6.0 } else { 4.6 * f32::from(u8::from(second > 70.0)) };
                    phone.placed(at_us, metres, 9.0, speed);
                }
                if step % 20 == 0 {
                    told.extend(phone.run(at_us).iter().map(|line| (second, serde_json::from_str(line).unwrap())));
                }
            }
            told
        };
        let (snow, car) = (13.0, 26.0);
        let told = ride(snow, true);
        let (runs, descents) = (only(&told, "run"), only(&told, "descent"));
        println!("{runs:?}\n{descents:?}");
        assert!(only(&told, "say").is_empty(), "{told:?}");
        assert_eq!((runs.len(), descents.len()), (1, 1));
        assert!(runs[0].1["say"].as_str().unwrap().starts_with("Двадцать два поворота, вниз на 6"), "{runs:?}");
        assert!((80.0..100.0).contains(&descents[0].0), "{descents:?}");
        let blind = ride(snow, false);
        let turns = only(&blind, "run").iter().map(|(_, run)| run["turns"].as_u64().unwrap()).sum::<u64>();
        assert!((8..22).contains(&turns), "{blind:?}");
        assert!(only(&ride(car, true), "run").is_empty());
    }

    /// От подъёмника до склона толкаются ногой, и по мягкому снегу это звучит почти как езда, только тело качается как попало. Спутники слышны —
    /// видно, что он еле движется: не спуск. Не слышны — верим снегу.
    #[test]
    fn pushing_along_on_soft_snow_is_not_a_descent() {
        let runs = |sky: bool| {
            let mut phone = Phone::new(Sport::Board, Side::Left);
            phone.go(0);
            let mut told = Vec::new();
            for step in 0..100 * 90 {
                let second = step as f32 / 100.0;
                let at_us = 5_000_000 + i64::from(step) * 10_000;
                let pushes = (6.0..66.0).contains(&second);
                let [_, yaw, _] = if pushes { swerve(second - 6.0, 50.0) } else { [0.0; 3] };
                let phase = second * 13.0 * std::f32::consts::PI + 2.0 * (second * 0.7).sin();
                let shakes = 0.01 * (rough(step) / G - 1.0) + if pushes { 0.065 * phase.sin() } else { 0.0 };
                let sways = if pushes { 2.4 * (second * 5.0).cos() } else { 0.0 };
                phone.moved(Place::Chest, at_us, [0.0, yaw, sways], [0.0, G * (1.0 + shakes), 0.0]);
                if sky && step % 100 == 0 {
                    phone.placed(at_us, 2200.0 - 0.05 * second, 5.0, if pushes { 1.5 } else { 0.0 });
                }
                if step % 20 == 0 {
                    told.extend(phone.run(at_us).iter().map(|line| (second, serde_json::from_str(line).unwrap())));
                }
            }
            only(&told, "run").len()
        };
        assert_eq!((runs(true), runs(false)), (0, 1));
    }

    /// Телефон в нагрудном кармане: сперва человека тянет в гору бугель, и он виляет по той же лыжне, потом едет вниз.
    #[test]
    fn swerving_behind_a_drag_lift_is_not_a_run() {
        let mut phone = Phone::new(Sport::Board, Side::Left);
        phone.go(0);
        let mut told = Vec::new();
        for step in 0..100 * 100 {
            let second = step as f32 / 100.0;
            let at_us = 5_000_000 + i64::from(step) * 10_000;
            // повороты по 2 с: с пятой по сороковую секунду — за бугелем, с пятидесятой по восьмидесятую — на склоне
            let turns = (5.0..41.0).contains(&second) || (50.0..82.0).contains(&second);
            let gyro = if turns { swerve(second, 60.0) } else { [0.0; 3] };
            phone.moved(Place::Chest, at_us, gyro, [0.0, rough(step), 0.0]);
            if step % 20 == 0 {
                let climbed = 1.5 * second.min(44.0);
                let metres = 1900.0 + climbed - 1.5 * (second - 48.0).clamp(0.0, 36.0) + 0.2 * (second * 1.7).sin();
                phone.pressed(at_us, 1013.25 * (1.0 - metres / 44_330.0).powf(1.0 / 0.1903));
                told.extend(phone.run(at_us).into_iter().map(|line| (second, line)));
            }
        }
        assert!(told.iter().all(|(second, _)| *second > 50.0), "{told:?}");
        let last: serde_json::Value = serde_json::from_str(&told.last().unwrap().1).unwrap();
        let said = last["say"].as_str().unwrap();
        println!("{said}");
        assert!(
            said.starts_with("Шестнадцать поворотов, вниз на ") || said.starts_with("Пятнадцать поворотов, вниз на ")
        );
    }

    /// Телефон в кармане штанов: минуту лежал на столе, лёг в карман, человек присел шесть раз — два из них мелко.
    #[test]
    fn a_phone_in_the_trousers_counts_squats() {
        let mut phone = Phone::new(Sport::Squat, Side::Left);
        phone.go(0);
        // угол бедра от стойки в каждую секунду; до двадцатой телефон на столе и в руках
        let thigh = |second: f32| -> f32 {
            if second < 20.0 {
                return -90.0 * ((20.0 - second) / 1.5).clamp(0.0, 1.0); // лежит плашмя, потом его кладут в карман
            }
            let into = second - 26.0;
            if !(0.0..18.0).contains(&into) {
                return 0.0;
            }
            let depth = if (into / 3.0) as u32 % 3 == 2 { 62.0 } else { 95.0 };
            depth * (0.5 - 0.5 * (into / 3.0 * std::f32::consts::TAU).cos())
        };
        let (mut said, mut counts) = (Vec::new(), Vec::new());
        for step in 0..50 * 50 {
            let second = step as f32 / 50.0;
            let at_us = 3_000_000 + i64::from(step) * 20_000;
            // в кармане телефон торчком, верх — его ось y, а бедро качает его вокруг оси x
            let (now, soon) = (thigh(second).to_radians(), thigh(second + 0.02).to_radians());
            let gyro = [(soon - now) / 0.02, 0.0, 0.0];
            let accel = [0.0, G * now.cos(), -G * now.sin()];
            phone.moved(Place::RightThigh, at_us, gyro, accel);
            if step % 5 == 0 {
                for line in phone.run(at_us) {
                    let event: serde_json::Value = serde_json::from_str(&line).unwrap();
                    if event["is"] == "rep" {
                        counts.push(event["count"].as_u64().unwrap());
                    }
                    said.push((second, event["say"].as_str().unwrap_or("").to_owned()));
                }
            }
        }
        println!("{said:?}");
        assert_eq!(counts, [1, 2, 3, 4, 5, 6]);
        assert_eq!(said[0].1, "Можно приседать.");
        assert!((21.0..26.0).contains(&said[0].0), "{said:?}");
        let summary: serde_json::Value = serde_json::from_str(&phone.sum_up().concat()).unwrap();
        assert_eq!(summary["say"], "Шесть приседаний. Мельче остальных — 2 из 6.");
    }

    #[test]
    fn saved_mounts_come_back() {
        let mut phone = Phone::new(Sport::Ski, Side::Left);
        phone.trainer.wear(Place::LeftShank, Mount::STRAIGHT);
        let saved = phone.mounts();
        assert_eq!(saved.len(), 9 * PLACES);
        let mut other = Phone::new(Sport::Ski, Side::Left);
        other.wear(&saved);
        assert_eq!(other.trainer.mounts(), phone.trainer.mounts());
        other.wear(&[0.5; 9 * PLACES]); // мусор из памяти — не посадка
        assert_eq!(other.trainer.mounts(), phone.trainer.mounts());
    }
}
