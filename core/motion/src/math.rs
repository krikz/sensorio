//! Векторы и кватернионы — ровно столько, сколько нужно ядру.

use core::ops::{Add, Mul, Neg, Sub};

/// Вектор. В системе тела: `x` — вперёд (куда смотрят носки), `y` — влево, `z` — вверх.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const UP: Vec3 = Vec3::new(0.0, 0.0, 1.0);

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Vec3 { x, y, z }
    }

    pub fn dot(self, other: Vec3) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: Vec3) -> Vec3 {
        Vec3::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    pub fn norm(self) -> f32 {
        libm::sqrtf(self.dot(self))
    }

    /// Единичный вектор; у нулевого направления нет.
    pub fn unit(self) -> Option<Vec3> {
        let norm = self.norm();
        (norm > 1e-6).then(|| self * (1.0 / norm))
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, other: Vec3) -> Vec3 {
        Vec3::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }
}

impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, other: Vec3) -> Vec3 {
        Vec3::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Vec3;
    fn mul(self, by: f32) -> Vec3 {
        Vec3::new(self.x * by, self.y * by, self.z * by)
    }
}

impl Neg for Vec3 {
    type Output = Vec3;
    fn neg(self) -> Vec3 {
        self * -1.0
    }
}

/// Поворот. У датчика — из его осей в земные, где `z` смотрит вверх, а куда смотрит `x`, никто не знает: компаса нет.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub w: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Quat {
    pub const NONE: Quat = Quat { w: 1.0, x: 0.0, y: 0.0, z: 0.0 };

    pub fn new(w: f32, x: f32, y: f32, z: f32) -> Self {
        Quat { w, x, y, z }
    }

    /// Поворот вокруг единичного вектора на угол в радианах.
    pub fn about(axis: Vec3, angle: f32) -> Quat {
        let (sin, cos) = libm::sincosf(angle / 2.0);
        Quat::new(cos, axis.x * sin, axis.y * sin, axis.z * sin)
    }

    pub fn back(self) -> Quat {
        Quat::new(self.w, -self.x, -self.y, -self.z)
    }

    pub fn unit(self) -> Option<Quat> {
        let square = self.w * self.w + self.x * self.x + self.y * self.y + self.z * self.z;
        (square > 1e-6).then(|| {
            let by = 1.0 / libm::sqrtf(square);
            Quat::new(self.w * by, self.x * by, self.y * by, self.z * by)
        })
    }

    pub fn turn(self, v: Vec3) -> Vec3 {
        let own = Vec3::new(self.x, self.y, self.z);
        let twice = own.cross(v) * 2.0;
        v + twice * self.w + own.cross(twice)
    }

    /// Куда в осях датчика смотрит верх.
    pub fn up(self) -> Vec3 {
        self.back().turn(Vec3::UP)
    }

    /// Между двумя поворотами: `share` 0 — этот, 1 — `other`. Соседние отсчёты близки, поэтому без синусов.
    pub fn between(self, other: Quat, share: f32) -> Quat {
        let dot = self.w * other.w + self.x * other.x + self.y * other.y + self.z * other.z;
        let far = if dot < 0.0 { -share } else { share };
        let near = 1.0 - share;
        Quat::new(
            self.w * near + other.w * far,
            self.x * near + other.x * far,
            self.y * near + other.y * far,
            self.z * near + other.z * far,
        )
        .unit()
        .unwrap_or(self)
    }
}

impl Mul for Quat {
    type Output = Quat;
    /// Сначала `other`, потом этот.
    fn mul(self, other: Quat) -> Quat {
        Quat::new(
            self.w * other.w - self.x * other.x - self.y * other.y - self.z * other.z,
            self.w * other.x + self.x * other.w + self.y * other.z - self.z * other.y,
            self.w * other.y - self.x * other.z + self.y * other.w + self.z * other.x,
            self.w * other.z + self.x * other.y - self.y * other.x + self.z * other.w,
        )
    }
}

pub fn degrees(radians: f32) -> f32 {
    radians * (180.0 / core::f32::consts::PI)
}

pub fn radians(degrees: f32) -> f32 {
    degrees * (core::f32::consts::PI / 180.0)
}

/// Сглаживание первого порядка: `tau` — за сколько секунд доходит две трети пути.
#[derive(Clone, Copy, Debug, Default)]
pub struct Smooth {
    value: Option<f32>,
}

impl Smooth {
    pub fn next(&mut self, value: f32, dt: f32, tau: f32) -> f32 {
        let now = match self.value {
            Some(old) => old + (value - old) * (dt / (tau + dt)),
            None => value,
        };
        self.value = Some(now);
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).norm() < 1e-5
    }

    #[test]
    fn a_quarter_turn_about_the_left_axis_tips_the_top_forward() {
        let lean = Quat::about(Vec3::new(0.0, 1.0, 0.0), radians(90.0));
        assert!(close(lean.turn(Vec3::UP), Vec3::new(1.0, 0.0, 0.0)));
        assert!(close(lean.up(), Vec3::new(-1.0, 0.0, 0.0)));
    }

    #[test]
    fn product_turns_by_the_right_one_first() {
        let yaw = Quat::about(Vec3::UP, radians(90.0));
        let pitch = Quat::about(Vec3::new(0.0, 1.0, 0.0), radians(90.0));
        assert!(close((yaw * pitch).turn(Vec3::UP), yaw.turn(pitch.turn(Vec3::UP))));
        assert!(close((yaw * yaw.back()).turn(Vec3::new(1.0, 2.0, 3.0)), Vec3::new(1.0, 2.0, 3.0)));
    }

    #[test]
    fn between_takes_the_short_way() {
        let a = Quat::about(Vec3::UP, radians(10.0));
        let b = Quat::about(Vec3::UP, radians(30.0));
        let far = Quat::new(-b.w, -b.x, -b.y, -b.z);
        let half = a.between(far, 0.5).turn(Vec3::new(1.0, 0.0, 0.0));
        assert!((degrees(libm::atan2f(half.y, half.x)) - 20.0).abs() < 0.01);
    }
}
