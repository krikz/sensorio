//! Два настоящих спуска на доске, профи и опытного любителя: углы тела измерены (`tests/data/README.md`).

use sensorio_motion::body::Side;

use crate::session::{Setup, Story};
use crate::Angles;

pub struct Slalom {
    pub front: Side,
    /// Секунда и углы; повороты: сторона, начало и конец.
    rows: Vec<(f64, Angles)>,
    pub turns: Vec<(Side, f64, f64)>,
}

impl Slalom {
    /// Профи Кубка мира, впереди левая нога.
    pub fn pro() -> Self {
        Slalom::read(include_str!("../tests/data/slalom-pro.csv"), Side::Left)
    }

    /// Опытный любитель, впереди правая.
    pub fn amateur() -> Self {
        Slalom::read(include_str!("../tests/data/slalom-amateur.csv"), Side::Right)
    }

    fn read(text: &str, front: Side) -> Self {
        let mut slalom = Slalom { front, rows: Vec::new(), turns: Vec::new() };
        let numbers = |row: &str| row.split(',').filter_map(|value| value.parse().ok()).collect::<Vec<f64>>();
        for line in text.lines() {
            // на доске передняя нога и сторона поворота на пятках — одно
            let side = if line.starts_with("# пятки") { Some(front) } else { None };
            let side = side.or(line.starts_with("# носки").then(|| front.other()));
            match (side, &numbers(line)[..]) {
                (Some(side), &[from, to]) => slalom.turns.push((side, from, to)),
                (None, &[second, shin, knee, pelvis, chest, yaw, speed]) => {
                    // человек едет боком: к той ноге, что впереди
                    let aside = if front == Side::Left { speed } else { -speed };
                    let now = Angles {
                        shank: [shin; 2],
                        thigh: [shin - knee; 2],
                        pelvis,
                        chest,
                        arm: [30.0; 2],
                        yaw,
                        speed: [0.0, aside],
                        shake: 0.7,
                        ..Angles::default()
                    };
                    slalom.rows.push((second, now));
                }
                _ => {}
            }
        }
        slalom
    }

    /// Сколько он длится, с.
    pub fn seconds(&self) -> f64 {
        self.rows[self.rows.len() - 1].0
    }

    pub fn at(&self, second: f64) -> Angles {
        let after = self.rows.partition_point(|(time, _)| *time <= second).clamp(1, self.rows.len() - 1);
        let ((from, before), (to, next)) = (self.rows[after - 1], self.rows[after]);
        before.towards(next, ((second - from) / (to - from)).clamp(0.0, 1.0))
    }

    /// Проехать его с датчиками на ногах.
    pub fn ride(&self, seed: u64) -> Story {
        Setup { front: self.front, seed, ..Setup::default() }.ride(self.seconds(), |second| self.at(second))
    }
}
