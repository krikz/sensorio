//! События — словами и строками JSON.

use sensorio_motion::body::{Misfit, Place, Side};
use sensorio_motion::coach::{Drill, Mark, Marks, Sport};
use sensorio_motion::kind::Kind;
use sensorio_motion::trainer::{Arcs, Event, Mean, Run};

/// Как зовут повороты: на доске — по канту, на лыжах — по стороне.
fn side_name(side: Side, sport: Sport, front: Side) -> &'static str {
    match (sport, side == front, side) {
        (Sport::Board, true, _) => "пятки",
        (Sport::Board, false, _) => "носки",
        (_, _, Side::Left) => "влево",
        (_, _, Side::Right) => "вправо",
    }
}

/// Где датчик: «Не слышу датчик на левой голени».
fn on(place: Place) -> &'static str {
    match place {
        Place::Pelvis => "на тазу",
        Place::LeftThigh => "на левом бедре",
        Place::LeftShank => "на левой голени",
        Place::RightThigh => "на правом бедре",
        Place::RightShank => "на правой голени",
        Place::Chest => "на груди",
        Place::LeftArm => "на левой руке",
        Place::RightArm => "на правой руке",
        Place::Board => "на доске",
    }
}

fn number(value: Option<f32>) -> String {
    value.map_or("null".into(), |value| format!("{value:.0}"))
}

fn marks_json(marks: &Marks) -> String {
    let named = [
        ("knee", Mark::Knee),
        ("waist", Mark::Waist),
        ("back", Mark::Back),
        ("arm", Mark::Arm),
        ("weight", Mark::Weight),
        ("thigh", Mark::Thigh),
        ("arc", Mark::Arc),
        ("rough", Mark::Rough),
        ("lean", Mark::Lean),
        ("angle", Mark::Angle),
    ];
    let rows = named.map(|(name, mark)| format!("\"{name}\":{}", number(marks[mark as usize])));
    format!("{{{}}}", rows.join(","))
}

/// Каким вышел поворот: тело и путь, °, ширина дуги, м, колено на смене канта, °, на сколько секунд позже тела сменился кант и ходил ли таз
/// восьмёркой, °.
fn kind_json(kind: &Kind) -> String {
    let late = kind.late.map_or("null".into(), |late| format!("{late:.2}"));
    let eight = kind.eight.map_or("null".into(), |eight| format!("{eight:.1}"));
    let (body, path, radius, bend) = (number(kind.body), number(kind.path), number(kind.radius), number(kind.bend));
    format!("{{\"body\":{body},\"path\":{path},\"radius\":{radius},\"bend\":{bend},\"late\":{late},\"eight\":{eight}}}")
}

/// Событие — строкой JSON.
pub fn json(event: &Event, sport: Sport, front: Side) -> String {
    match event {
        Event::Say(words) => format!("{{\"is\":\"say\",\"say\":\"{words}\"}}"),
        // когда кончился — по часам телефона: о первых поворотах спуска ядро говорит задним числом
        Event::Turn(turn, marks) => format!(
            "{{\"is\":\"turn\",\"side\":\"{}\",\"left\":{},\"to_us\":{},\"seconds\":{:.1},\"most\":{:.0},\"good\":{},\"marks\":{},\"kind\":{}}}",
            side_name(turn.side, sport, front),
            turn.side == Side::Left,
            turn.to_us,
            turn.seconds(),
            turn.most,
            turn.good.map_or("null".into(), |good| good.to_string()),
            marks_json(marks),
            kind_json(&turn.kind)
        ),
        Event::Rep(count, marks) => {
            let say = if *count == 1 { "Раз".into() } else { in_words(u32::from(*count)) };
            format!("{{\"is\":\"rep\",\"count\":{count},\"say\":\"{say}\",\"marks\":{}}}", marks_json(marks))
        }
        Event::Jump(seconds, record) => {
            let say = jumped(*seconds, *record);
            format!("{{\"is\":\"jump\",\"seconds\":{seconds:.1},\"record\":{record},\"say\":\"{say}\"}}")
        }
        Event::Run(run) => ridden("run", run, &spoken(run, sport), (true, true), sport, front),
        Event::Descent(number, run, past) => {
            let say = descended(*number, run, sport, front) + &compared(run, past.as_ref(), sport) + weaker(run);
            ridden("descent", run, &say, (true, true), sport, front)
        }
        Event::Misfit(place, why) => {
            let why = match why {
                Misfit::Restless => "не постоял ровно",
                Misfit::Shallow => "присел мелко",
                Misfit::Crooked => "присел вкривь",
            };
            format!("{{\"is\":\"misfit\",\"place\":{},\"why\":\"{}: {why}\"}}", *place as u8, place.name())
        }
        Event::Fitted { without } => {
            let names: Vec<_> =
                Place::ALL.iter().filter(|&&place| without[place as usize]).map(|place| place.name()).collect();
            format!("{{\"is\":\"fitted\",\"without\":\"{}\"}}", names.join(", "))
        }
        Event::Gone(place) => {
            format!("{{\"is\":\"gone\",\"place\":{},\"say\":\"Не слышу датчик {}.\"}}", *place as u8, on(*place))
        }
        Event::Back(place) => {
            format!("{{\"is\":\"back\",\"place\":{},\"say\":\"Датчик на связи.\"}}", *place as u8)
        }
    }
}

/// Отрезок или спуск: что о нём сказать, строки на экран, когда он был и сколько в нём поворотов. `aloud` — говорить ли вслух, `sure` — точно
/// ли это спуск: он ли ехал или потоптался на месте. `kept` — по два числа на правило, сколько раз смотрели и сколько вышло: вернуть перед
/// следующим спуском, [`crate::Phone::before`].
pub fn ridden(is: &str, run: &Run, say: &str, (aloud, sure): (bool, bool), sport: Sport, front: Side) -> String {
    let (from_us, to_us, turns) = (run.from_us, run.to_us, run.turns());
    let kept: Vec<_> = run.kept.iter().map(|(seen, good)| format!("{seen},{good}")).collect();
    format!(
        "{{\"is\":\"{is}\",\"aloud\":{aloud},\"sure\":{sure},\"from_us\":{from_us},\"to_us\":{to_us},\"turns\":{turns},\
         \"say\":\"{say}\",\"rows\":[{}],\"kept\":[{}]}}",
        shown(run, sport, front),
        kept.join(",")
    )
}

/// «Один поворот, два поворота, пять поворотов».
fn counted<'a>(count: u32, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    match (count % 100, count % 10) {
        (11..=14, _) => many,
        (_, 1) => one,
        (_, 2..=4) => few,
        _ => many,
    }
}

/// Число словами, с большой буквы: голос читает «12» по-разному, а «двенадцать» — всегда верно. После тридцати — цифрами.
fn in_words(count: u32) -> String {
    const WORDS: [&str; 20] = [
        "Ноль",
        "Один",
        "Два",
        "Три",
        "Четыре",
        "Пять",
        "Шесть",
        "Семь",
        "Восемь",
        "Девять",
        "Десять",
        "Одиннадцать",
        "Двенадцать",
        "Тринадцать",
        "Четырнадцать",
        "Пятнадцать",
        "Шестнадцать",
        "Семнадцать",
        "Восемнадцать",
        "Девятнадцать",
    ];
    match count {
        0..=19 => WORDS[count as usize].into(),
        20 => "Двадцать".into(),
        21..=29 => format!("Двадцать {}", WORDS[count as usize - 20].to_lowercase()),
        30 => "Тридцать".into(),
        _ => count.to_string(),
    }
}

/// Сколько летел, от полусекунды до полутора, — словами: так это говорят, и так верно прочтёт любой голос.
const ALOFT: [&str; 11] = [
    "Полсекунды",
    "Шесть десятых секунды",
    "Семь десятых секунды",
    "Восемь десятых секунды",
    "Почти секунда",
    "Секунда",
    "Секунда и одна десятая",
    "Секунда и две десятых",
    "Секунда и три десятых",
    "Секунда и четыре десятых",
    "Полторы секунды",
];

/// «Прыжок! Восемь десятых секунды в воздухе.»
fn jumped(seconds: f32, record: bool) -> String {
    let tenths = (seconds * 10.0).round() as usize;
    let long = ALOFT.get(tenths.saturating_sub(5)).map_or_else(|| lasted(seconds), |words| (*words).into());
    format!("{} {long} в воздухе.", if record { "Рекорд!" } else { "Прыжок!" })
}

/// Сколько длится дуга в среднем.
fn seconds(arcs: Arcs) -> String {
    lasted(arcs.seconds / f32::from(arcs.count.max(1)))
}

/// «2,1 секунды»: дробное число всегда просит этой формы.
fn lasted(seconds: f32) -> String {
    let tenths = (seconds * 10.0).round() as u32;
    if tenths.is_multiple_of(10) {
        let whole = tenths / 10;
        format!("{whole} {}", counted(whole, "секунда", "секунды", "секунд"))
    } else {
        format!("{},{} секунды", tenths / 10, tenths % 10)
    }
}

/// Во сколько раз в этих дугах трясёт сильнее, чем в тех, — если заметно и дуг хватает, чтобы судить.
fn rougher(these: Arcs, those: Arcs) -> Option<&'static str> {
    match these.rough.over(5)? / those.rough.over(5)?.max(1e-3) {
        2.5.. => Some("намного"),
        1.8.. => Some("вдвое"),
        1.4.. => Some("в полтора раза"),
        _ => None,
    }
}

/// Метры; после сотни — до десятков: точнее не знают ни спутники, ни барометр, да и слушать короче.
fn tidy(metres: f32) -> u32 {
    if metres < 100.0 {
        metres.round() as u32
    } else {
        (metres / 10.0).round() as u32 * 10
    }
}

/// «Двенадцать поворотов, вниз на 40 метров».
fn turned(run: &Run) -> String {
    let count = u32::from(run.turns());
    let mut said = format!("{} {}", in_words(count), counted(count, "поворот", "поворота", "поворотов"));
    if let Some(metres) = run.drop_m().map(tidy).filter(|metres| *metres > 1) {
        said += &format!(", вниз на {metres} {}", counted(metres, "метр", "метра", "метров"));
    }
    said
}

/// Который: «Второй». После двадцатого — цифрами.
fn nth(number: u16) -> String {
    const WORDS: [&str; 20] = [
        "Первый",
        "Второй",
        "Третий",
        "Четвёртый",
        "Пятый",
        "Шестой",
        "Седьмой",
        "Восьмой",
        "Девятый",
        "Десятый",
        "Одиннадцатый",
        "Двенадцатый",
        "Тринадцатый",
        "Четырнадцатый",
        "Пятнадцатый",
        "Шестнадцатый",
        "Семнадцатый",
        "Восемнадцатый",
        "Девятнадцатый",
        "Двадцатый",
    ];
    WORDS.get(usize::from(number) - 1).map_or_else(|| format!("{number}-й"), |word| (*word).into())
}

/// Итог всего спуска — сказать на подъёмнике: «Второй спуск: 169 поворотов за 7 минут».
pub fn descended(number: u16, run: &Run, sport: Sport, front: Side) -> String {
    let minutes = ((run.to_us - run.from_us) as f32 / 60e6).round() as u32;
    let lasted = match minutes {
        0 => String::new(),
        1 => " за минуту".into(),
        _ => format!(" за {minutes} {}", counted(minutes, "минуту", "минуты", "минут")),
    };
    format!("{} спуск: {}{lasted}.{}", nth(number), turned(run).to_lowercase(), details(run, sport, front))
}

/// Итог отрезка — сказать в наушник на остановке: сколько поворотов и одно, что выходит хуже всего. Остальное — на экране, а вслух — в конце спуска:
/// на подъёмнике есть когда слушать.
pub fn spoken(run: &Run, sport: Sport) -> String {
    if sport == Sport::Squat {
        return set(run);
    }
    // что оттачивал — говорим всегда: за тем и ехал
    let worst = worst(run, sport).filter(|(_, kept)| run.drill.is_some() || !fine(*kept));
    let weak = worst.map_or_else(|| blind(run).into(), |(at, kept)| came(run.name(sport, at), kept));
    format!("{}.{weak}{}", turned(run), weaker(run))
}

/// С какой стороны то, что он оттачивает, выходит реже, — если заметно и дуг хватает, чтобы судить.
fn weaker(run: &Run) -> &'static str {
    let [heels, toes] =
        [1, 2].map(|at| run.kept[at]).map(|(seen, good)| (seen >= ENOUGH).then(|| f32::from(good) / f32::from(seen)));
    match heels.zip(toes).filter(|_| run.drill.is_some()) {
        Some((heels, toes)) if heels + 0.2 <= toes => " На пятках реже.",
        Some((heels, toes)) if toes + 0.2 <= heels => " На носках реже.",
        _ => "",
    }
}

/// « Разгрузка вверх — 9 из 12.»
fn came(name: &str, (seen, good): (u16, u16)) -> String {
    format!(" {} — {good} из {seen}.", capital(name))
}

/// Оттачивал, дуг хватает, а судить не по чему: почему.
fn blind(run: &Run) -> &'static str {
    match run.drill.filter(|_| run.kept[0].0 == 0 && run.turns() >= LINKED) {
        Some(Drill::Eight | Drill::Up | Drill::Down) => " Ног не вижу: телефон — в карман штанов.",
        Some(Drill::Carve) => " Пути не вижу: спутников не слышно.",
        Some(Drill::CarveUp | Drill::CarveDown) => " Не вижу ног или пути: нужны карман штанов и спутники.",
        Some(Drill::Heels | Drill::Lay) | None => "",
    }
}

fn capital(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect()
}

/// Над чем работать — и стало ли лучше, чем в прошлом спуске. «Из десяти»: на слух так проще, чем «29 из 61, а было 28 из 58».
fn compared(run: &Run, past: Option<&Run>, sport: Sport) -> String {
    let Some((at, kept)) = worst(run, sport) else { return blind(run).into() };
    let name = run.name(sport, at);
    let past = past.filter(|past| past.drill == run.drill).map(|past| past.kept[at]);
    let past = past.filter(|(seen, _)| *seen >= ENOUGH && kept.0 >= ENOUGH);
    let of_ten = |(seen, good): (u16, u16)| (10.0 * f32::from(good) / f32::from(seen)).round() as u32;
    let words = |(seen, good)| in_words(of_ten((seen, good))).to_lowercase();
    match (past, kept) {
        (Some(past), _) if run.drill.is_none() && fine(past) && fine(kept) => String::new(),
        (Some(past), _) if of_ten(past) == of_ten(kept) => {
            format!(" {} — {} из десяти, как и в прошлый раз.", capital(name), words(kept))
        }
        (Some(past), _) => format!(" {} — {} из десяти, а было {}.", capital(name), words(kept), words(past)),
        (None, _) if run.drill.is_some() => came(name, kept),
        (None, (seen, good)) if good * 2 < seen => {
            format!(" Над чем работать: {name} — вышло {good} из {seen}.")
        }
        _ => String::new(),
    }
}

/// Какие дуги и где трясёт.
fn details(run: &Run, sport: Sport, front: Side) -> String {
    let mut said = String::new();
    if run.jumps > 0 {
        let (count, longest) = (u32::from(run.jumps), lasted(run.air_s));
        let words = counted(count, "прыжок", "прыжка", "прыжков");
        let best = if count == 1 {
            format!("{longest} в воздухе")
        } else {
            format!("самый долгий — {longest}")
        };
        said += &format!(" {} {words}, {best}.", in_words(count));
    }
    if run.left.count > 0 && run.right.count > 0 {
        let first = if sport == Sport::Board { front } else { Side::Left };
        let arcs = |side: Side| if side == Side::Left { run.left } else { run.right };
        let name = |side| match side_name(side, sport, front) {
            "пятки" => ("На пятках", "на пятках"),
            "носки" => ("На носках", "на носках"),
            "влево" => ("Влево", "влево"),
            _ => ("Вправо", "вправо"),
        };
        said += &format!(
            " {} дуга {}, {} — {}.",
            name(first).0,
            seconds(arcs(first)),
            name(first.other()).1,
            seconds(arcs(first.other()))
        );
        let edges = arcs(first).edge.get().zip(arcs(first.other()).edge.get());
        if let Some((one, other)) = edges {
            said += &format!(" Кант {} {one:.0}°, {} {other:.0}°.", name(first).1, name(first.other()).1);
        }
        let rough = [first, first.other()]
            .into_iter()
            .find_map(|side| rougher(arcs(side), arcs(side.other())).map(|times| (name(side).0, times)));
        // длинного итога на ветру не дослушать: либо тряска, либо завал — на экране всё
        if let Some((side, times)) = rough {
            said += &format!(" {side} трясёт {times} сильнее.");
        } else if let Some((one, other)) = arcs(first).lean.get().zip(arcs(first.other()).lean.get()) {
            let other = other.round() as u32;
            said += &format!(" Завал {one:.0} и {other} {}.", counted(other, "градус", "градуса", "градусов"));
        }
    }
    said
}

/// Девять раз из десяти — уже хорошо, и говорить об этом незачем. А сравнивать спуски можно, когда смотрели хотя бы столько раз.
fn fine((seen, good): (u16, u16)) -> bool {
    f32::from(good) >= 0.9 * f32::from(seen)
}

const ENOUGH: u16 = 8;

/// Правило, которое выходит реже всех: какое по счёту, сколько раз смотрели и сколько вышло.
fn worst(run: &Run, sport: Sport) -> Option<(usize, (u16, u16))> {
    let kept = run.kept.into_iter().take(if run.drill.is_some() { 1 } else { sport.rules().len() });
    let looked = kept.enumerate().filter(|(_, (seen, _))| *seen >= 3);
    looked.min_by_key(|(_, (seen, good))| u32::from(*good) * 100 / u32::from(*seen))
}

/// Итог подхода: сколько присел и сколько раз — до низа. Телефон в кармане низа не знает, и сравнивает приседания между собой.
fn set(run: &Run) -> String {
    let count = u32::from(run.reps);
    let number = match count {
        1 => "Одно".into(),
        21 => "Двадцать одно".into(),
        _ => in_words(count),
    };
    let mut said = format!("{number} {}.", counted(count, "приседание", "приседания", "приседаний"));
    let deep = Sport::Squat.rules().iter().position(|rule| rule.mark == Mark::Thigh);
    let least = if run.by_phone { 3 } else { 1 };
    if let Some((seen, good)) = deep.map(|place| run.kept[place]).filter(|(seen, _)| *seen >= least) {
        said += &match (run.by_phone, good == seen) {
            (true, true) => " Все одной глубины.".into(),
            (true, false) => format!(" Мельче остальных — {} из {seen}.", seen - good),
            (false, true) => " Все до низа.".into(),
            (false, false) => format!(" До низа — {good} из {seen}."),
        };
    }
    said
}

/// Столько поворотов подряд — уже связка, которой можно похвастать.
const LINKED: u16 = 10;

/// Строки итога на экран — в JSON.
fn shown(run: &Run, sport: Sport, front: Side) -> String {
    let linked = (run.chain >= LINKED).then(|| format!("подряд, без передышки: {}", run.chain));
    let jumps =
        (run.jumps > 0).then(|| format!("прыжки: {}, самый долгий {:.1} с", run.jumps, run.air_s).replace('.', ","));
    let rows = jumps.into_iter().chain(linked).chain(rows(run, sport)).chain(leans(run, sport, front));
    rows.map(|row| format!("\"{row}\"")).collect::<Vec<_>>().join(",")
}

type Of = fn(&Arcs) -> Mean;

/// Градусы каждой стороны — строками на экран: завал, а с датчиком на доске — кант и ангуляция.
fn leans(run: &Run, sport: Sport, front: Side) -> impl Iterator<Item = String> {
    let first = if sport == Sport::Board { front } else { Side::Left };
    let sides = [first, first.other()].map(|side| {
        let words = match side_name(side, sport, front) {
            "пятки" => "на пятках",
            "носки" => "на носках",
            side => side,
        };
        (words, if side == Side::Left { run.left } else { run.right })
    });
    let kinds: [(&str, Of); 3] =
        [("завал", |arcs| arcs.lean), ("кант", |arcs| arcs.edge), ("ангуляция", |arcs| arcs.angle)];
    kinds.into_iter().flat_map(move |(kind, of)| {
        sides.into_iter().filter_map(move |(side, arcs)| Some(format!("{kind} {side}: {:.0}°", of(&arcs).get()?)))
    })
}

/// Итог по правилам — строками на экран. Оттачивал одно — оно и порознь, на пятках и на носках.
fn rows(run: &Run, sport: Sport) -> impl Iterator<Item = String> + '_ {
    let rules = sport.rules().iter().enumerate();
    // завал — градусами, ниже
    let shown = rules.filter(|(_, rule)| run.drill.is_some() || rule.mark != Mark::LeanShare).map(|(at, _)| at);
    let apart = run.drill.is_none() || run.kept[1].0 > 0 && run.kept[2].0 > 0;
    shown.filter(move |at| run.kept[*at].0 > 0 && (*at == 0 || apart)).map(move |at| {
        let (seen, good) = run.kept[at];
        format!("{}: {good} из {seen}", run.name(sport, at))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sensorio_motion::body::PLACES;
    use sensorio_motion::coach::BOARD;

    fn arcs(count: u16, seconds: f32) -> Arcs {
        Arcs { count, seconds, ..Arcs::default() }
    }

    fn mean(value: f32) -> Mean {
        many(value, 1)
    }

    fn many(value: f32, times: u16) -> Mean {
        let mut mean = Mean::default();
        (0..times).for_each(|_| mean.add(Some(value)));
        mean
    }

    fn run() -> Run {
        let mut run = Run { left: arcs(7, 14.7), right: arcs(7, 9.8), ..Run::default() };
        run.kept[0] = (7, 2);
        run.kept[1] = (14, 13);
        run
    }

    #[test]
    fn a_run_is_told_in_plain_words() {
        assert_eq!(spoken(&run(), Sport::Board), "Четырнадцать поворотов. Колени на пятках — 2 из 7.");
        let brief = Run {
            left: Arcs { rough: mean(0.9), ..arcs(2, 4.0) },
            right: Arcs { rough: mean(0.1), ..arcs(1, 1.0) },
            ..Run::default()
        };
        assert_eq!(spoken(&brief, Sport::Ski), "Три поворота.");
        assert_eq!(details(&brief, Sport::Ski, Side::Left), " Влево дуга 2 секунды, вправо — 1 секунда.");
    }

    #[test]
    fn a_whole_descent_is_told_by_its_number() {
        let run = Run { from_us: 5_000_000, to_us: 413_000_000, ..run() };
        assert_eq!(
            descended(2, &run, Sport::Board, Side::Left),
            "Второй спуск: четырнадцать поворотов за 7 минут. На пятках дуга 2,1 секунды, на носках — 1,4 секунды."
        );
        assert_eq!([tidy(-3.0), tidy(61.2), tidy(99.6), tidy(588.0)], [0, 61, 100, 590]);
        let (from_m, to_m) = (Some(1261.2), Some(1200.0));
        let brief = Run { from_us: 0, to_us: 20_000_000, from_m, to_m, ..Run::default() };
        let told = [1, 20, 21].map(|number| descended(number, &brief, Sport::Board, Side::Left));
        assert_eq!(
            told,
            ["Первый спуск", "Двадцатый спуск", "21-й спуск"]
                .map(|one| format!("{one}: ноль поворотов, вниз на 61 метр."))
        );
    }

    /// Сравнить не с чем — скажет, над чем работать; есть с чем — стало ли лучше.
    #[test]
    fn a_descent_is_compared_with_the_last_one() {
        let soft = BOARD.iter().position(|rule| rule.name == "мягкий вход на пятки").unwrap();
        let with = |kept| {
            let mut run = Run { left: arcs(70, 140.0), ..Run::default() };
            run.kept[soft] = kept;
            run
        };
        let told = |kept, past: Option<_>| compared(&with(kept), past.map(with).as_ref(), Sport::Board);
        assert_eq!(told((58, 28), None), " Над чем работать: мягкий вход на пятки — вышло 28 из 58.");
        assert_eq!(told((44, 30), None), "");
        assert_eq!(told((61, 37), Some((58, 28))), " Мягкий вход на пятки — шесть из десяти, а было пять.");
        assert_eq!(told((61, 29), Some((58, 28))), " Мягкий вход на пятки — пять из десяти, как и в прошлый раз.");
        assert_eq!(told((61, 58), Some((58, 41))), " Мягкий вход на пятки — десять из десяти, а было семь.");
        assert_eq!(told((61, 58), Some((58, 56))), "");
        assert_eq!(told((61, 37), Some((5, 1))), ""); // прошлый был совсем короткий
    }

    /// Что оттачивал — скажет всегда: и хорошо вышло, и плохо, и сравнить не с чем. А со спуском, где оттачивал другое, не сравнит.
    #[test]
    fn a_drill_is_always_told() {
        let with = |drill, kept| {
            let mut run = Run { left: arcs(30, 60.0), right: arcs(30, 60.0), drill, ..Run::default() };
            run.kept[0] = kept;
            run
        };
        let (up, down) = (Some(Drill::Up), Some(Drill::Down));
        assert_eq!(spoken(&with(up, (60, 58)), Sport::Board), "60 поворотов. Разгрузка вверх — 58 из 60.");
        let told = |now: Run, past: Option<Run>| compared(&now, past.as_ref(), Sport::Board);
        assert_eq!(told(with(up, (60, 41)), None), " Разгрузка вверх — 41 из 60.");
        assert_eq!(told(with(up, (60, 41)), Some(with(down, (60, 30)))), " Разгрузка вверх — 41 из 60.");
        assert_eq!(
            told(with(up, (60, 41)), Some(with(up, (60, 30)))),
            " Разгрузка вверх — семь из десяти, а было пять."
        );
        assert_eq!(
            told(with(down, (60, 58)), Some(with(down, (60, 59)))),
            " Разгрузка вниз — десять из десяти, как и в прошлый раз."
        );
        assert_eq!(
            spoken(&with(Some(Drill::Carve), (0, 0)), Sport::Board),
            "60 поворотов. Пути не вижу: спутников не слышно."
        );
        assert_eq!(rows(&with(up, (60, 41)), Sport::Board).collect::<Vec<_>>(), ["разгрузка вверх: 41 из 60"]);
    }

    /// Одной стороне даётся хуже — скажет, какой; поровну или дуг мало — промолчит.
    #[test]
    fn the_weaker_side_of_a_drill_is_named() {
        let with = |heels: (u16, u16), toes: (u16, u16)| {
            let mut run =
                Run { left: arcs(30, 60.0), right: arcs(30, 60.0), drill: Some(Drill::Eight), ..Run::default() };
            (run.kept[0], run.kept[1], run.kept[2]) = ((heels.0 + toes.0, heels.1 + toes.1), heels, toes);
            run
        };
        let uneven = with((30, 9), (30, 21));
        assert_eq!(spoken(&uneven, Sport::Board), "60 поворотов. Таз восьмёркой — 30 из 60. На пятках реже.");
        assert_eq!(
            rows(&uneven, Sport::Board).collect::<Vec<_>>(),
            ["таз восьмёркой: 30 из 60", "на пятках: 9 из 30", "на носках: 21 из 30"]
        );
        let told = json(&Event::Descent(1, uneven, Some(uneven)), Sport::Board, Side::Left);
        assert!(told.contains(" Таз восьмёркой — пять из десяти, как и в прошлый раз. На пятках реже."), "{told}");
        assert_eq!(weaker(&with((30, 21), (30, 9))), " На носках реже.");
        assert_eq!(weaker(&with((30, 15), (30, 19))), "");
        assert_eq!(weaker(&with((7, 0), (30, 30))), "");
        assert_eq!(weaker(&Run { drill: None, ..uneven }), "");
    }

    #[test]
    fn a_jump_is_told_in_words() {
        let told = [0.47, 0.8, 1.02, 1.5, 1.74].map(|seconds| jumped(seconds, false));
        assert_eq!(
            told,
            ["Полсекунды", "Восемь десятых секунды", "Секунда", "Полторы секунды", "1,7 секунды"]
                .map(|long| format!("Прыжок! {long} в воздухе."))
        );
        assert_eq!(jumped(0.9, true), "Рекорд! Почти секунда в воздухе.");
        let once = Run { jumps: 1, air_s: 0.83, ..run() };
        assert!(details(&once, Sport::Ski, Side::Left).starts_with(" Один прыжок, 0,8 секунды в воздухе. Влево дуга"));
        let thrice = Run { jumps: 3, air_s: 1.0, ..run() };
        let said = descended(1, &thrice, Sport::Board, Side::Left);
        assert!(said.contains(" поворотов. Три прыжка, самый долгий — 1 секунда. На пятках"), "{said}");
        assert!(shown(&thrice, Sport::Board, Side::Left).starts_with("\"прыжки: 3, самый долгий 1,0 с\","));
        let linked = Run { chain: 88, ..thrice };
        assert!(shown(&linked, Sport::Board, Side::Left).contains(" с\",\"подряд, без передышки: 88\""));
    }

    #[test]
    fn a_sensor_on_the_board_tells_the_edge() {
        let on = |edge, angle| Arcs { edge: mean(edge), angle: mean(angle), ..arcs(7, 10.5) };
        let run = Run { left: on(41.0, 3.8), right: on(46.0, 11.0), ..Run::default() };
        let told = details(&run, Sport::Board, Side::Left);
        assert!(told.ends_with(" на носках — 1,5 секунды. Кант на пятках 41°, на носках 46°."), "{told}");
        assert_eq!(
            leans(&run, Sport::Board, Side::Left).collect::<Vec<_>>(),
            ["кант на пятках: 41°", "кант на носках: 46°", "ангуляция на пятках: 4°", "ангуляция на носках: 11°"]
        );
    }

    #[test]
    fn a_rough_side_is_named() {
        let told = [1.8, 2.2, 2.8, 4.0].map(|rough| {
            let rows = [rough, 1.4].map(|rough| Arcs { rough: many(rough, 7), ..arcs(7, 10.5) });
            details(&Run { left: rows[0], right: rows[1], ..Run::default() }, Sport::Board, Side::Left)
        });
        let plain = " На пятках дуга 1,5 секунды, на носках — 1,5 секунды.";
        assert_eq!(told[0], plain);
        assert_eq!(told[1], format!("{plain} На пятках трясёт в полтора раза сильнее."));
        assert_eq!(told[2], format!("{plain} На пятках трясёт вдвое сильнее."));
        assert_eq!(told[3], format!("{plain} На пятках трясёт намного сильнее."));
    }

    #[test]
    fn the_lean_is_told_heels_first() {
        let mut run = run();
        (run.left.lean, run.right.lean) = (mean(31.6), mean(27.2));
        let told = |sport, front| leans(&run, sport, front).collect::<Vec<_>>();
        assert_eq!(told(Sport::Board, Side::Left), ["завал на пятках: 32°", "завал на носках: 27°"]);
        assert_eq!(told(Sport::Board, Side::Right), ["завал на пятках: 27°", "завал на носках: 32°"]);
        assert_eq!(told(Sport::Ski, Side::Left), ["завал влево: 32°", "завал вправо: 27°"]);
        let said = details(&run, Sport::Board, Side::Right);
        assert!(said.contains("на носках — 2,1 секунды. Завал 27 и 32 градуса."), "{said}");
    }

    #[test]
    fn a_set_of_squats_is_told_too() {
        let mut run = Run { reps: 12, ..Run::default() };
        run.kept[1] = (12, 12);
        assert_eq!(spoken(&run, Sport::Squat), "Двенадцать приседаний. Все до низа.");
        run.kept[1] = (12, 9);
        assert_eq!(spoken(&run, Sport::Squat), "Двенадцать приседаний. До низа — 9 из 12.");
        run.by_phone = true;
        assert_eq!(spoken(&run, Sport::Squat), "Двенадцать приседаний. Мельче остальных — 3 из 12.");
        run.kept[1] = (12, 12);
        assert_eq!(spoken(&run, Sport::Squat), "Двенадцать приседаний. Все одной глубины.");
        let told = [1, 11, 21].map(|reps| spoken(&Run { reps, ..Run::default() }, Sport::Squat));
        assert_eq!(told, ["Одно приседание.", "Одиннадцать приседаний.", "Двадцать одно приседание."]);
        assert!(json(&Event::Rep(1, Default::default()), Sport::Squat, Side::Left).contains("\"say\":\"Раз\""));
        assert!(
            json(&Event::Rep(22, Default::default()), Sport::Squat, Side::Left).contains("\"say\":\"Двадцать два\"")
        );
    }

    #[test]
    fn counting_is_russian() {
        let named = [1, 2, 5, 11, 12, 21, 24, 111, 122].map(|count| counted(count, "поворот", "поворота", "поворотов"));
        assert_eq!(
            named,
            [
                "поворот",
                "поворота",
                "поворотов",
                "поворотов",
                "поворотов",
                "поворот",
                "поворота",
                "поворотов",
                "поворота"
            ]
        );
        assert_eq!([in_words(20), in_words(21), in_words(34)], ["Двадцать", "Двадцать один", "34"]);
    }

    #[test]
    fn every_event_is_json() {
        for event in [
            Event::Say("Ниже."),
            Event::Jump(0.8, true),
            Event::Run(run()),
            Event::Descent(2, run(), None),
            Event::Fitted { without: [true; PLACES] },
            Event::Gone(Place::LeftArm),
            Event::Back(Place::LeftArm),
            Event::Misfit(Place::Pelvis, Misfit::Shallow),
        ] {
            serde_json::from_str::<serde_json::Value>(&json(&event, Sport::Board, Side::Left)).unwrap();
        }
    }
}
