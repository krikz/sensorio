//! Сколько верить акселерометру: ошибка углов на разных дугах. `cargo run --release -p sensorio-sim --example trust`
//!
//! В повороте акселерометр показывает вдоль ноги. Верить ему быстро — наклон пропадёт, медленно — уйдёт гироскоп.

use sensorio_motion::body::Side;
use sensorio_sim::session::Setup;
use sensorio_sim::Angles;

/// Дуги: сколько секунд на пятках и на носках, наибольший наклон, °.
const RIDES: [(&str, f64, f64, f64); 6] = [
    ("короткие 1,2/1,2 с, 35°", 1.2, 1.2, 35.0),
    ("ровные 2/2 с, 45°", 2.0, 2.0, 45.0),
    ("длинные 4/4 с, 50°", 4.0, 4.0, 50.0),
    ("неравные 3,5/1,2 с, 45°", 3.5, 1.2, 45.0),
    ("очень длинные 7/7 с, 55°", 7.0, 7.0, 55.0),
    ("одна сторона: 6 с на пятках, 1 с прямо", 6.0, 0.0, 40.0),
];

fn arcs(heel_s: f64, toe_s: f64, most: f64) -> impl Fn(f64) -> Angles {
    move |second| {
        let whole = heel_s + if toe_s > 0.0 { toe_s } else { 1.0 };
        let into = second % whole;
        let way = if into < heel_s {
            (into / heel_s * std::f64::consts::PI).sin()
        } else if toe_s > 0.0 {
            -((into - heel_s) / toe_s * std::f64::consts::PI).sin()
        } else {
            0.0
        };
        let lean = -most * way;
        let knee = 28.0 + 30.0 * way.abs();
        let speed = 9.0;
        Angles {
            shank: [lean + 5.0; 2],
            thigh: [lean + 5.0 - knee; 2],
            pelvis: 12.0 + 0.45 * lean,
            yaw: -(9.81 * (0.85 * lean).to_radians().tan() / speed).to_degrees(),
            speed: [0.0, speed],
            shake: 0.7,
            ..Angles::default()
        }
    }
}

fn main() {
    println!("ошибка, ° (средняя квадратичная за 90 с, четыре человека): колено / кант / таз");
    for (name, heel_s, toe_s, most) in RIDES {
        println!("{name}");
        for trust_s in [1.0, 2.0, 3.0, 5.0, 8.0, 12.0, 20.0] {
            let mut sums = [0.0; 3];
            for seed in 1..=4 {
                let story =
                    Setup { trust_s: Some(trust_s), seed, ..Setup::default() }.ride(90.0, arcs(heel_s, toe_s, most));
                let errors = [
                    story.error(|pose| pose.knee(Side::Left), |real| real.knee(0)).0,
                    story.error(|pose| Some(pose.shank(Side::Left)?.forward), |real| real.shank[0]).0,
                    story.error(|pose| pose.back(), |real| real.pelvis).0,
                ];
                for (sum, error) in sums.iter_mut().zip(errors) {
                    *sum += error * error / 4.0;
                }
            }
            println!(
                "  верим за {trust_s:4.0} с: {:.1} / {:.1} / {:.1}",
                sums[0].sqrt(),
                sums[1].sqrt(),
                sums[2].sqrt()
            );
        }
    }
}
