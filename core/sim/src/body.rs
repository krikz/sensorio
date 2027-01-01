//! Движение тела — и что чувствует пристёгнутый к нему датчик.

use sensorio_motion::body::Place;
use sensorio_motion::packet::Sample;

use crate::{vec3, Dice};

/// Движение считаем так часто: в десять раз чаще датчика, иначе не видно тряски.
pub const FINE_HZ: f64 = 1040.0;
const G: f64 = 9.80665;

/// Углы тела в один момент, °: наклоны вперёд (назад — минус), крен вправо, поднятые руки.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Angles {
    pub shank: [f64; 2],
    /// Доска: к носкам — плюс. И насколько она завалена вправо от человека: впереди левая нога — нос слева, и на склоне это минус.
    pub board: f64,
    pub tip: f64,
    pub thigh: [f64; 2],
    pub pelvis: f64,
    pub chest: f64,
    pub arm: [f64; 2],
    pub right: f64,
    /// Насколько каждая нога завалена вправо сильнее спины: на лыжах ложатся ноги, а плечи — почти нет.
    pub legs: [f64; 2],
    /// Поворот на месте, °/с, влево — плюс.
    pub yaw: f64,
    /// Скорость вперёд и влево, м/с: в повороте тянет наружу. Доска под человеком едет боком, лыжи — прямо.
    pub speed: [f64; 2],
    /// Насколько трясёт, 0…1.
    pub shake: f64,
}

impl Angles {
    pub fn knee(&self, side: usize) -> f64 {
        self.shank[side] - self.thigh[side]
    }

    /// Между двумя позами: `share` 0 — эта, 1 — `other`.
    pub fn towards(self, other: Angles, share: f64) -> Angles {
        let mix = |a: f64, b: f64| a + (b - a) * share;
        let pair = |a: [f64; 2], b: [f64; 2]| [mix(a[0], b[0]), mix(a[1], b[1])];
        Angles {
            shank: pair(self.shank, other.shank),
            board: mix(self.board, other.board),
            tip: mix(self.tip, other.tip),
            thigh: pair(self.thigh, other.thigh),
            pelvis: mix(self.pelvis, other.pelvis),
            chest: mix(self.chest, other.chest),
            arm: pair(self.arm, other.arm),
            right: mix(self.right, other.right),
            legs: pair(self.legs, other.legs),
            yaw: mix(self.yaw, other.yaw),
            speed: pair(self.speed, other.speed),
            shake: mix(self.shake, other.shake),
        }
    }

    fn forward(&self, place: Place) -> f64 {
        match place {
            Place::Pelvis => self.pelvis,
            Place::Chest => self.chest,
            Place::LeftShank => self.shank[0],
            Place::RightShank => self.shank[1],
            Place::LeftThigh => self.thigh[0],
            Place::RightThigh => self.thigh[1],
            Place::LeftArm => -self.arm[0],
            Place::RightArm => -self.arm[1],
            Place::Board => self.board,
        }
    }

    /// Крен вправо: руки висят сами по себе.
    fn aside(&self, place: Place) -> f64 {
        match place {
            Place::LeftArm | Place::RightArm => 0.0,
            Place::LeftShank | Place::LeftThigh => self.right + self.legs[0],
            Place::RightShank | Place::RightThigh => self.right + self.legs[1],
            Place::Pelvis | Place::Chest => self.right,
            Place::Board => self.tip,
        }
    }

    /// Где датчик над доской, м: вдоль костей, снизу вверх.
    fn stand(&self, place: Place) -> [f64; 3] {
        let side = usize::from(matches!(place, Place::RightShank | Place::RightThigh));
        let leg = |angle: f64, length: f64| turn(self.right + self.legs[side], angle, [0.0, 0.0, length]);
        let back = |angle: f64, length: f64| turn(self.right, angle, [0.0, 0.0, length]);
        let add = |a: [f64; 3], b: [f64; 3]| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
        let shin = |length| leg(self.shank[side], length);
        let hip = || add(shin(0.45), leg(self.thigh[side], 0.45));
        match place {
            Place::Board => [0.0; 3],
            Place::LeftShank | Place::RightShank => shin(0.25),
            Place::LeftThigh | Place::RightThigh => add(shin(0.45), leg(self.thigh[side], 0.25)),
            Place::Pelvis => add(hip(), back(self.pelvis, 0.05)),
            _ => add(hip(), back(self.chest, 0.4)),
        }
    }
}

/// Повернуть: сперва наклон вперёд, потом крен вправо, °.
fn turn(aside: f64, forward: f64, v: [f64; 3]) -> [f64; 3] {
    let (sin, cos) = forward.to_radians().sin_cos();
    let v = [v[0] * cos + v[2] * sin, v[1], -v[0] * sin + v[2] * cos];
    let (sin, cos) = aside.to_radians().sin_cos();
    [v[0], v[1] * cos - v[2] * sin, v[1] * sin + v[2] * cos]
}

type Matrix = [[f64; 3]; 3];

fn matrix(course: f64, aside: f64, forward: f64) -> Matrix {
    let (sin, cos) = course.to_radians().sin_cos();
    let columns = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|axis| {
        let v = turn(aside, forward, axis);
        [v[0] * cos - v[1] * sin, v[0] * sin + v[1] * cos, v[2]]
    });
    std::array::from_fn(|row| std::array::from_fn(|column| columns[column][row]))
}

fn product(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|row| std::array::from_fn(|column| (0..3).map(|k| a[row][k] * b[k][column]).sum()))
}

fn transposed(a: &Matrix) -> Matrix {
    std::array::from_fn(|row| std::array::from_fn(|column| a[column][row]))
}

fn apply(a: &Matrix, v: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|row| (0..3).map(|k| a[row][k] * v[k]).sum())
}

/// Чем датчик грешит. По умолчанию — паспорт LSM6DS3 после замера нуля и обычный ремешок поверх штанов.
#[derive(Clone, Copy, Debug)]
pub struct Flaws {
    /// Ноль гироскопа с завода и насколько он уползает за минуту на морозе, °/с.
    pub zero: f64,
    pub creep: f64,
    /// Ошибка масштаба: доли.
    pub scale: f64,
    /// Шум гироскопа, °/с, и акселерометра, g, на отсчёт; ноль акселерометра, g.
    pub gyro_noise: f64,
    pub accel_noise: f64,
    pub accel_zero: f64,
    /// Мышца шевелит датчик: на столько градусов при согнутом под прямым углом колене.
    pub muscle: f64,
    /// На доску датчик приклеен криво: стрелка мимо носа на столько градусов.
    pub askew: f64,
}

impl Default for Flaws {
    fn default() -> Self {
        Flaws {
            zero: 8.0,
            creep: 0.3,
            scale: 0.01,
            gyro_noise: 0.07,
            accel_noise: 0.002,
            accel_zero: 0.03,
            muscle: 4.0,
            askew: 8.0,
        }
    }
}

/// Поездка: углы тела во времени, `FINE_HZ` раз в секунду.
pub struct Ride {
    pub angles: Vec<Angles>,
    course: Vec<f64>,
}

impl Ride {
    pub fn new(seconds: f64, at: impl Fn(f64) -> Angles) -> Self {
        let angles: Vec<Angles> = (0..(seconds * FINE_HZ) as usize).map(|step| at(step as f64 / FINE_HZ)).collect();
        let course = angles
            .iter()
            .scan(0.0, |course, now| {
                *course += now.yaw / FINE_HZ;
                Some(*course)
            })
            .collect();
        Ride { angles, course }
    }

    pub fn at(&self, second: f64) -> &Angles {
        &self.angles[((second * FINE_HZ) as usize).min(self.angles.len() - 1)]
    }

    /// Что показал бы датчик на этом месте, `rate_hz` раз в секунду. Пристёгнут он как попало, а к доске приклеен на глаз, стрелкой к носу;
    /// `nose` — куда тот смотрит: влево — 90°, вправо — -90.
    pub fn felt(&self, place: Place, nose: f64, rate_hz: f64, flaws: Flaws, dice: &mut Dice) -> Vec<Sample> {
        let worn = if place == Place::Board {
            matrix(nose + flaws.askew * dice.upto(1.0).signum(), dice.upto(3.0), dice.upto(3.0))
        } else {
            matrix(dice.upto(180.0), dice.upto(80.0), dice.upto(180.0))
        };
        let soft = [dice.upto(1.0), dice.upto(1.0)];
        let shakes: Vec<(f64, f64, f64)> =
            (0..12).map(|_| (6.0 + dice.even() * 16.0, dice.upto(3.1), dice.upto(1.0))).collect();
        let height = match place {
            Place::LeftShank | Place::RightShank | Place::Board => 1.0,
            Place::LeftThigh | Place::RightThigh => 0.5,
            _ => 0.25,
        };
        // тряска: углом (градус у голени) и толчками (до двух g у голени) — тем слабее, чем выше
        let wobble = |t: f64, shift: f64| -> f64 {
            shakes
                .iter()
                .map(|(hz, phase, size)| size * (std::f64::consts::TAU * hz * t + phase + shift).sin())
                .sum::<f64>()
                * 0.4
        };
        let poses: Vec<Matrix> = (0..self.angles.len())
            .map(|step| {
                let (now, t) = (&self.angles[step], step as f64 / FINE_HZ);
                let shaken = now.shake * height;
                let soft_by = if place == Place::Board { 0.0 } else { flaws.muscle };
                let bent = (now.knee(0) + now.knee(1)) / 2.0 / 90.0 * soft_by;
                let bone = matrix(
                    self.course[step],
                    now.aside(place) + shaken * wobble(t, 1.0),
                    now.forward(place) + shaken * wobble(t, 0.0),
                );
                product(&product(&bone, &matrix(0.0, soft[0] * bent, soft[1] * bent)), &worn)
            })
            .collect();
        let world = |step: usize, v: [f64; 3]| {
            let (sin, cos) = self.course[step].to_radians().sin_cos();
            [v[0] * cos - v[1] * sin, v[0] * sin + v[1] * cos, v[2]]
        };
        let places: Vec<[f64; 3]> =
            (0..self.angles.len()).map(|step| world(step, self.angles[step].stand(place))).collect();
        let push = |step: usize| -> [f64; 3] {
            let (now, t) = (&self.angles[step], step as f64 / FINE_HZ);
            let spin = now.yaw.to_radians();
            let centre = world(step, [-spin * now.speed[1], spin * now.speed[0], 0.0]);
            let jolt = now.shake * height * G * 1.2;
            std::array::from_fn(|axis| {
                let (before, here, after) =
                    (places[step.max(1) - 1][axis], places[step][axis], places[(step + 1).min(places.len() - 1)][axis]);
                let moved = (after - 2.0 * here + before) * FINE_HZ * FINE_HZ;
                centre[axis] + moved + jolt * wobble(t, 2.0 + axis as f64) + if axis == 2 { G } else { 0.0 }
            })
        };
        let (zero, scale): ([f64; 3], [f64; 3]) =
            (std::array::from_fn(|_| dice.upto(flaws.zero)), std::array::from_fn(|_| 1.0 + dice.upto(flaws.scale)));
        let (creep, leaning): ([f64; 3], [f64; 3]) =
            (std::array::from_fn(|_| dice.upto(flaws.creep)), std::array::from_fn(|_| dice.upto(flaws.accel_zero)));
        let every = FINE_HZ / rate_hz;
        let count = ((self.angles.len() - 2) as f64 / every) as usize;
        let clip = |value: f64, most: f64| value.clamp(-most, most);
        (0..count)
            .map(|number| {
                let (from, to) = ((number as f64 * every) as usize, ((number + 1) as f64 * every) as usize);
                let mut spin = [0.0; 3];
                let mut force = [0.0; 3];
                for step in from..to {
                    let change = product(&transposed(&poses[step]), &poses[step + 1]);
                    let felt = apply(&transposed(&poses[step]), push(step));
                    let turned =
                        [change[2][1] - change[1][2], change[0][2] - change[2][0], change[1][0] - change[0][1]];
                    for axis in 0..3 {
                        spin[axis] += turned[axis] / 2.0 * FINE_HZ / (to - from) as f64;
                        force[axis] += felt[axis] / G / (to - from) as f64;
                    }
                }
                let minutes = number as f64 / rate_hz / 60.0;
                Sample {
                    gyro: vec3(std::array::from_fn(|axis| {
                        let true_dps = spin[axis].to_degrees() * scale[axis];
                        clip(true_dps + zero[axis] + creep[axis] * minutes + flaws.gyro_noise * dice.bell(), 2000.0)
                            .to_radians()
                    })),
                    accel: vec3(std::array::from_fn(|axis| {
                        clip(force[axis] + leaning[axis] + flaws.accel_noise * dice.bell(), 16.0)
                    })),
                }
            })
            .collect()
    }
}
