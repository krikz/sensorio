//! Тело: где какой датчик, как он сидит на ноге и под какими углами стоят ноги.
//!
//! Датчик пристёгнут как попало, и компаса в нём нет. Поэтому прежде — примерка: постоять прямо (куда у датчика верх) и
//! присесть (вокруг какой оси сгибается нога). Дальше хватает того, куда в осях датчика смотрит верх. Колено — шарнир, ось
//! у бедра и голени общая, и угол между ними — разность их наклонов вокруг неё: куда человек едет, знать не нужно, и уход
//! гироскопа по курсу углам не мешает.

use crate::math::{degrees, radians, Quat, Vec3};

/// Где датчик. Телефон в кармане — тоже датчик: на груди или на бедре. А последний — и не на теле вовсе: на доске, между креплениями.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Place {
    Pelvis,
    LeftThigh,
    LeftShank,
    RightThigh,
    RightShank,
    Chest,
    LeftArm,
    RightArm,
    Board,
}

pub const PLACES: usize = 9;

impl Place {
    pub const ALL: [Place; PLACES] = [
        Place::Pelvis,
        Place::LeftThigh,
        Place::LeftShank,
        Place::RightThigh,
        Place::RightShank,
        Place::Chest,
        Place::LeftArm,
        Place::RightArm,
        Place::Board,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Place::Pelvis => "таз",
            Place::LeftThigh => "левое бедро",
            Place::LeftShank => "левая голень",
            Place::RightThigh => "правое бедро",
            Place::RightShank => "правая голень",
            Place::Chest => "грудь",
            Place::LeftArm => "левая рука",
            Place::RightArm => "правая рука",
            Place::Board => "доска",
        }
    }

    /// Куда уходит верх этой кости, когда человек приседает: вперёд — 1, назад — -1. Рукам и доске приседание ничего не скажет.
    pub(crate) fn squats(self) -> f32 {
        match self {
            Place::LeftThigh | Place::RightThigh => -1.0,
            Place::LeftArm | Place::RightArm | Place::Board => 0.0,
            _ => 1.0,
        }
    }

    /// На сколько градусов кость обязана наклониться в приседе, чтобы ось была видна.
    fn deep_enough(self) -> f32 {
        match self {
            Place::LeftThigh | Place::RightThigh => 35.0,
            Place::LeftArm | Place::RightArm | Place::Board => 0.0,
            _ => 10.0,
        }
    }
}

/// Нога: левая или правая.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

/// Наклон кости от того, как она стояла на примерке, °.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lean {
    /// Вперёд, вокруг оси шарнира.
    pub forward: f32,
    /// Вправо.
    pub right: f32,
    /// Всего, куда бы ни было.
    pub total: f32,
}

impl Lean {
    /// Насколько эта кость наклонена вперёд сильнее той, °. Датчики знают только отвес, а вбок кости завалены по-разному, и
    /// один и тот же уклон каждая видит под своим углом, — поэтому та сперва ставится с нашим креном.
    fn beyond(self, other: Lean) -> f32 {
        let ahead = libm::sinf(radians(other.forward)) * libm::cosf(radians(other.right));
        let upright = libm::cosf(radians(self.right));
        let along = libm::sqrtf((upright * upright - ahead * ahead).max(0.0));
        self.forward - degrees(libm::atan2f(ahead, along))
    }
}

/// Как датчик сидит: оси тела в осях датчика.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mount {
    forward: Vec3,
    left: Vec3,
    up: Vec3,
}

impl Mount {
    /// Датчик стоит ровно по осям тела.
    pub const STRAIGHT: Mount =
        Mount { forward: Vec3::new(1.0, 0.0, 0.0), left: Vec3::new(0.0, 1.0, 0.0), up: Vec3::UP };

    /// Девять чисел — сохранить.
    pub fn to_array(self) -> [f32; 9] {
        let [f, l, u] = [self.forward, self.left, self.up];
        [f.x, f.y, f.z, l.x, l.y, l.z, u.x, u.y, u.z]
    }

    /// Из сохранённых; не три единичные перпендикулярные оси — `None`.
    pub fn from_array(row: [f32; 9]) -> Option<Mount> {
        let axis = |at: usize| Vec3::new(row[at], row[at + 1], row[at + 2]);
        let mount = Mount { forward: axis(0), left: axis(3), up: axis(6) };
        let whole = (mount.forward.cross(mount.left) - mount.up).norm() < 0.01 && (mount.up.norm() - 1.0).abs() < 0.01;
        whole.then_some(mount)
    }

    pub fn lean(&self, turn: Quat) -> Lean {
        let up = turn.up();
        let (ahead, aside, along) = (up.dot(self.forward), up.dot(self.left), up.dot(self.up));
        Lean {
            forward: degrees(libm::atan2f(-ahead, along)),
            right: degrees(libm::asinf(aside.clamp(-1.0, 1.0))),
            total: degrees(libm::acosf(along.clamp(-1.0, 1.0))),
        }
    }
}

/// Почему примерка не вышла.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Misfit {
    /// Не постоял ровно.
    Restless,
    /// Присел слишком мелко.
    Shallow,
    /// Приседал вкривь: ось гуляет.
    Crooked,
}

/// Наклон меньше этого в приседе ничего не говорит об оси, °.
const SLIGHT: f32 = 8.0;
/// Насколько повороты обязаны сходиться к одной оси: 1 — ровно вокруг неё.
const STEADY: f32 = 0.9;

/// Примерка одного датчика.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fitting {
    stood: Vec3,
    axis: Vec3,
    turned: f32,
    deepest: f32,
}

impl Fitting {
    /// Человек стоит прямо.
    pub fn stand(&mut self, turn: Quat) {
        self.stood = self.stood + turn.up();
    }

    /// Человек приседает.
    pub fn squat(&mut self, turn: Quat) {
        let Some(stood) = self.stood.unit() else { return };
        let up = turn.up();
        let angle = degrees(libm::acosf(up.dot(stood).clamp(-1.0, 1.0)));
        self.deepest = self.deepest.max(angle);
        if angle > SLIGHT {
            let axis = up.cross(stood); // длина — синус угла: чем глубже присел, тем больше веры
            self.axis = self.axis + axis;
            self.turned += axis.norm();
        }
    }

    /// Наклон от стойки, ° — по нему считают приседания.
    pub fn tilt(&self, turn: Quat) -> f32 {
        self.stood.unit().map_or(0.0, |stood| degrees(libm::acosf(turn.up().dot(stood).clamp(-1.0, 1.0))))
    }

    /// Приседания — заново, стойка прежняя.
    pub fn again(&mut self) {
        *self = Fitting { stood: self.stood, ..Fitting::default() };
    }

    /// Датчик на доске: приседание её не шевелит, и куда он повёрнут, видно только по стрелке — она, ось `x`, смотрит к носу. Оси —
    /// человека: вперёд — к носкам.
    pub fn board(&self, front: Side) -> Result<Mount, Misfit> {
        let up = self.stood.unit().ok_or(Misfit::Restless)?;
        let arrow = Vec3::new(if front == Side::Left { 1.0 } else { -1.0 }, 0.0, 0.0);
        let left = (arrow - up * arrow.dot(up)).unit().ok_or(Misfit::Crooked)?;
        Ok(Mount { forward: left.cross(up), left, up })
    }

    pub fn mount(&self, place: Place) -> Result<Mount, Misfit> {
        let up = self.stood.unit().ok_or(Misfit::Restless)?;
        let way = place.squats();
        if way == 0.0 {
            let side = if up.x.abs() < 0.7 { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::new(0.0, 1.0, 0.0) };
            let left = up.cross(side).unit().ok_or(Misfit::Restless)?;
            return Ok(Mount { forward: left.cross(up), left, up });
        }
        if self.deepest < place.deep_enough() {
            return Err(Misfit::Shallow);
        }
        if self.axis.norm() < STEADY * self.turned {
            return Err(Misfit::Crooked);
        }
        let axis = self.axis * way;
        let left = (axis - up * axis.dot(up)).unit().ok_or(Misfit::Crooked)?;
        Ok(Mount { forward: left.cross(up), left, up })
    }
}

/// Куда смотрит нос доски на самом деле. Датчик клеят на глаз и ошибаются градусов на десять, а доска едет носом вниз: этот наклон
/// подмешивается к канту, одной стороне прибавляет, другой убавляет. Но с канта на кант доска ложится вокруг своей длинной оси, и быстрее
/// она никак не поворачивается, — по перекладкам ось и видно.
#[derive(Clone, Copy, Debug, Default)]
pub struct Nose {
    along: f32,
    across: f32,
    both: f32,
}

/// Перекладок хватает, чтобы судить, когда их набралось на столько (°/с)²·с: одна — тысяч пять. На столько градусов уже не ошибаются.
const ROLLED: f32 = 30_000.0;
const ASKEW: f32 = 25.0;

impl Nose {
    /// Датчик поворачивается так быстро, °/с, в своих осях. Набралось перекладок — вот посадка поточнее.
    pub fn next(&mut self, mount: &Mount, spin: Vec3, dt: f32) -> Option<Mount> {
        let (along, across) = (spin.dot(mount.left), spin.dot(mount.forward));
        self.along += along * along * dt;
        self.across += across * across * dt;
        self.both += along * across * dt;
        if self.along < ROLLED {
            return None;
        }
        let Nose { along, across, both } = core::mem::take(self);
        let off = 0.5 * libm::atan2f(2.0 * both, along - across);
        if degrees(off).abs() > ASKEW {
            return None;
        }
        let (sin, cos) = libm::sincosf(off);
        let left = mount.left * cos + mount.forward * sin;
        Some(Mount { forward: left.cross(mount.up), left, up: mount.up })
    }
}

/// Поза в один момент.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub at_us: i64,
    pub leans: [Option<Lean>; PLACES],
    /// Поворот на месте, °/с, влево — плюс.
    pub yaw: Option<f32>,
}

/// Лёжа на боку ось колена смотрит вверх, и угла вокруг неё не видно, °.
const ON_THE_SIDE: f32 = 70.0;
/// На сколько сантиметров бедро и спина уведут вес, если лягут плашмя: длина кости на долю массы, которую она несёт (Винтер,
/// 2009), у человека в 1,75 м. А стоит человек в ботинках не столбом: бедро отклонено назад на столько градусов.
const THIGH_CM: f32 = 34.0;
const BACK_CM: f32 = 21.0;
const THIGH_STANDS: f32 = 7.0;

impl Pose {
    pub fn lean(&self, place: Place) -> Option<Lean> {
        self.leans[place as usize].filter(|lean| lean.right.abs() < ON_THE_SIDE)
    }

    pub fn shank(&self, side: Side) -> Option<Lean> {
        self.lean(if side == Side::Left { Place::LeftShank } else { Place::RightShank })
    }

    pub fn thigh(&self, side: Side) -> Option<Lean> {
        self.lean(if side == Side::Left { Place::LeftThigh } else { Place::RightThigh })
    }

    /// Насколько согнуто колено, °: 0 — как на примерке.
    pub fn knee(&self, side: Side) -> Option<f32> {
        Some(self.shank(side)?.forward - self.thigh(side)?.forward)
    }

    /// Ангуляция: насколько доска стоит на канте круче, чем наклонены голени, °; к носкам — плюс. Ложиться в поворот целиком — ноль.
    pub fn angulation(&self) -> Option<f32> {
        Some(self.lean(Place::Board)?.forward - self.shins()?)
    }

    /// Наклон голеней вперёд, °.
    fn shins(&self) -> Option<f32> {
        mean(self.shank(Side::Left).map(|lean| lean.forward), self.shank(Side::Right).map(|lean| lean.forward))
    }

    /// Насколько человек сложился в поясе, °: таз согнут сильнее, чем колени. Присесть низко — не сложиться.
    pub fn waist(&self) -> Option<f32> {
        Some(self.lean(Place::Pelvis)?.forward - self.shins()?)
    }

    /// Спина: грудь, а нет там датчика — таз.
    fn trunk(&self) -> Option<Lean> {
        self.lean(Place::Chest).or(self.lean(Place::Pelvis))
    }

    /// Наклон спины вперёд, °.
    pub fn back(&self) -> Option<f32> {
        self.trunk().map(|lean| lean.forward)
    }

    /// Куда ушёл вес с середины стоп, см: вперёд — плюс. Меряется от голени, а не от отвеса: на склоне вперёд наклонено всё, а
    /// лыжный ботинок держит голень у лыжи всегда почти одинаково. С камерами на склоне расходится обычно на 4 см
    /// (`sim/tests/ski.rs`).
    pub fn weight(&self) -> Option<f32> {
        let (trunk, sin) = (self.trunk()?, |angle: f32| libm::sinf(radians(angle)));
        let over = |side: Side| self.shank(side).map(|shank| trunk.beyond(shank));
        let back = mean(over(Side::Left), over(Side::Right))?;
        let knee = mean(self.knee(Side::Left), self.knee(Side::Right))?;
        Some(THIGH_CM * (sin(THIGH_STANDS) - sin(THIGH_STANDS + knee)) + BACK_CM * sin(back))
    }

    /// Насколько поднята рука от бедра, °: 0 — висит, 90 — на уровне плеча.
    pub fn arm(&self, side: Side) -> Option<f32> {
        self.leans[if side == Side::Left { Place::LeftArm } else { Place::RightArm } as usize].map(|lean| lean.total)
    }
}

/// Среднее того, что есть: датчик может быть и на одной ноге.
pub fn mean(left: Option<f32>, right: Option<f32>) -> Option<f32> {
    match (left, right) {
        (Some(left), Some(right)) => Some((left + right) / 2.0),
        (one, other) => one.or(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::radians;

    const LEFT: Vec3 = Vec3::new(0.0, 1.0, 0.0);
    const AHEAD: Vec3 = Vec3::new(1.0, 0.0, 0.0);

    /// Датчик пристёгнут как попало и знает курс со своим сдвигом.
    fn worn(place: usize) -> (Quat, Quat) {
        let place = place as f32;
        let askew = Quat::about(Vec3::new(0.36, 0.48, 0.8), 1.3 + place) * Quat::about(AHEAD, place * 0.7);
        (askew, Quat::about(Vec3::UP, place * 2.1))
    }

    fn fitted(place: Place) -> (Mount, impl Fn(Quat) -> Quat) {
        let (askew, course) = worn(place as usize);
        let sees = move |bone: Quat| course * bone * askew;
        let mut fitting = Fitting::default();
        for _ in 0..100 {
            fitting.stand(sees(Quat::NONE));
        }
        for step in 0..300 {
            let depth = libm::sinf(step as f32 * 0.03).abs() * 60.0;
            fitting.squat(sees(Quat::about(LEFT, radians(depth * place.squats()))));
        }
        (fitting.mount(place).unwrap(), sees)
    }

    #[test]
    fn a_crooked_strap_does_not_matter() {
        for place in [Place::Pelvis, Place::LeftThigh, Place::RightShank] {
            let (mount, sees) = fitted(place);
            let lean = mount.lean(sees(Quat::about(LEFT, radians(33.0))));
            assert!((lean.forward - 33.0).abs() < 0.1 && lean.right.abs() < 0.1, "{place:?}: {lean:?}");
            let lean = mount.lean(sees(Quat::about(AHEAD, radians(20.0))));
            assert!((lean.right - 20.0).abs() < 0.1 && lean.forward.abs() < 0.1, "{place:?}: {lean:?}");
        }
    }

    #[test]
    fn the_knee_is_right_at_any_course_and_lean() {
        let (thigh, sees_thigh) = fitted(Place::LeftThigh);
        let (shank, sees_shank) = fitted(Place::LeftShank);
        for (course, aside, shin, knee) in
            [(0.0, 0.0, 0.0, 0.0), (77.0, 40.0, 25.0, 55.0), (-120.0, -50.0, -30.0, 90.0)]
        {
            let body = Quat::about(Vec3::UP, radians(course)) * Quat::about(AHEAD, radians(aside));
            let mut pose = Pose::default();
            pose.leans[Place::LeftShank as usize] =
                Some(shank.lean(sees_shank(body * Quat::about(LEFT, radians(shin)))));
            pose.leans[Place::LeftThigh as usize] =
                Some(thigh.lean(sees_thigh(body * Quat::about(LEFT, radians(shin - knee)))));
            let told = pose.knee(Side::Left).unwrap();
            assert!((told - knee).abs() < 0.2, "курс {course}, крен {aside}: {told} вместо {knee}");
        }
    }

    /// Поза одна, а склон и курс разные: вес там же. По отвесу он «уехал» бы вперёд вместе со склоном.
    #[test]
    fn the_weight_does_not_slide_down_the_slope() {
        let weigh = |slope: f32, heading: f32| {
            let ski = Quat::about(LEFT, radians(slope)) * Quat::about(Vec3::UP, radians(heading));
            let legs = ski * Quat::about(AHEAD, radians(50.0));
            let trunk = ski * Quat::about(AHEAD, radians(12.0)) * Quat::about(LEFT, radians(35.0));
            let mut pose = Pose::default();
            for (place, turn) in [
                (Place::Pelvis, trunk),
                (Place::LeftShank, legs),
                (Place::RightShank, legs),
                (Place::LeftThigh, legs * Quat::about(LEFT, radians(-50.0))),
                (Place::RightThigh, legs * Quat::about(LEFT, radians(-60.0))),
            ] {
                pose.leans[place as usize] = Some(Mount::STRAIGHT.lean(turn));
            }
            pose.weight().unwrap()
        };
        let flat = weigh(0.0, 0.0);
        assert!((flat - (34.0 * (0.122 - 0.883) + 21.0 * 0.574)).abs() < 0.1, "{flat}");
        for (slope, heading) in [(12.0, 0.0), (20.0, 0.0), (20.0, 40.0), (20.0, -40.0), (30.0, 10.0)] {
            let there = weigh(slope, heading);
            assert!((there - flat).abs() < 1.0, "склон {slope}, курс {heading}: {there} вместо {flat}");
        }
    }

    #[test]
    fn an_arm_needs_only_to_hang() {
        let (askew, course) = worn(6);
        let mut fitting = Fitting::default();
        assert_eq!(fitting.mount(Place::LeftArm), Err(Misfit::Restless));
        fitting.stand(course * askew);
        let mount = fitting.mount(Place::LeftArm).unwrap();
        let raised = mount.lean(course * Quat::about(Vec3::new(0.6, 0.8, 0.0), radians(85.0)) * askew);
        assert!((raised.total - 85.0).abs() < 0.1);
    }

    /// Датчик приклеен к доске на глаз, стрелкой к носу: на пятки, на носки и на хвост.
    #[test]
    fn a_board_knows_its_edges_by_the_arrow() {
        for (front, arrow) in [(Side::Left, 90.0), (Side::Right, -90.0)] {
            let glued = Quat::about(Vec3::UP, radians(arrow + 6.0)) * Quat::about(AHEAD, radians(4.0));
            let course = Quat::about(Vec3::UP, 1.9);
            let mut fitting = Fitting::default();
            assert_eq!(fitting.board(front), Err(Misfit::Restless));
            fitting.stand(course * glued);
            let mount = fitting.board(front).unwrap();
            for edge in [-50.0, 35.0] {
                let lean = mount.lean(course * Quat::about(LEFT, radians(edge)) * glued);
                assert!((lean.forward - edge).abs() < 2.0 && lean.right.abs() < 6.0, "{front:?}, {edge}: {lean:?}");
            }
            let mut pose = Pose::default();
            pose.leans[Place::Board as usize] = Some(mount.lean(course * Quat::about(LEFT, radians(50.0)) * glued));
            assert_eq!(pose.angulation(), None);
            pose.leans[Place::LeftShank as usize] = Some(Lean { forward: 35.0, ..Lean::default() });
            assert!((pose.angulation().unwrap() - 15.0).abs() < 2.0);
        }
    }

    #[test]
    fn a_shallow_or_a_crooked_squat_is_refused() {
        let mut fitting = Fitting::default();
        fitting.stand(Quat::NONE);
        fitting.squat(Quat::about(LEFT, radians(-20.0)));
        assert_eq!(fitting.mount(Place::LeftThigh), Err(Misfit::Shallow));
        fitting.squat(Quat::about(LEFT, radians(-50.0)));
        fitting.squat(Quat::about(AHEAD, radians(-50.0)));
        assert_eq!(fitting.mount(Place::LeftThigh), Err(Misfit::Crooked));
        fitting.again();
        fitting.squat(Quat::about(LEFT, radians(-50.0)));
        assert!(fitting.mount(Place::LeftThigh).is_ok());
    }
}
