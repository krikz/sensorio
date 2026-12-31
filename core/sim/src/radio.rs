//! Радио под курткой: пакет доходит не сразу, а бывает — и никогда.

use sensorio_motion::body::Place;
use sensorio_motion::packet::POSE_LEN;

use crate::Dice;

/// Что телефон услышал: когда, от кого, что.
pub type Heard = (i64, Place, [u8; POSE_LEN]);

/// Эфир: собирает пакеты всех датчиков в том порядке, в каком их услышит телефон.
#[derive(Default)]
pub struct Air {
    pub heard: Vec<Heard>,
}

impl Air {
    /// Пакеты одного датчика. Часы его кварца врут на `drift` миллионных; с первого раза пакет доходит не всегда, `lost` не
    /// доходит вовсе.
    pub fn carry(&mut self, place: Place, packets: &[(f64, [u8; POSE_LEN])], drift: f64, lost: f64, dice: &mut Dice) {
        for (ready, bytes) in packets {
            if dice.even() < lost {
                continue;
            }
            let mut road = 0.004 + dice.even() * 0.003;
            while dice.even() < 0.15 {
                road += 0.040;
            }
            let at = ready * (1.0 - drift * 1e-6) + road;
            self.heard.push(((at * 1e6) as i64, place, *bytes));
        }
        self.heard.sort_by_key(|(at, _, _)| *at);
    }
}
