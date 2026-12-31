//! Ядро внутри датчика: отсчёты LSM6DS — в ориентацию, ориентация — в пакеты.
//!
//! Прошивке остаются железо и радио: отдать отсчёт с его временем ([`Device::feed`]) и отправить то, что собралось
//! ([`Device::pose`], [`Device::raw`]). Для C то же самое — `include/sensorio.h`; датчик в чипе один, поэтому и [`Device`]
//! там один. Звать из одной нити.
#![cfg_attr(target_os = "none", no_std)]

use sensorio_motion::fusion::Fusion;
use sensorio_motion::math::{Quat, Vec3};
use sensorio_motion::packet::{state, write_raw, Pose, RawHead, Sample, POSE_LEN, STEP, TICKS, TURNS};

/// Сырой пакет — раз в столько отсчётов.
const RAW_ROWS: usize = 16;
/// Самый большой пакет: MTU 247 без трёх служебных байт.
pub const RAW_LEN: usize = 244;
/// Датчик молчал дольше — спал: пакеты начинаем заново.
const SLEPT: u32 = TICKS / 5;
/// Отсчёт у самого предела: удар или падение.
const EDGE: i16 = 32_700;

pub struct Device {
    fusion: Fusion,
    rate_hz: f32,
    /// Прошлый поворот и когда он был.
    last: Option<(u32, Quat)>,
    /// Повороты будущего пакета, сколько их уже и когда следующий.
    turns: [Quat; TURNS],
    ready: usize,
    next: u32,
    number: u8,
    jolt_g: f32,
    clipped: bool,
    rows: [[i16; 6]; RAW_ROWS],
    raw_ready: usize,
    raw_number: u8,
}

impl Device {
    /// `rate_hz` — сколько отсчётов в секунду на самом деле, а не по паспорту.
    pub fn new(rate_hz: f32) -> Self {
        Device::with(Fusion::new(rate_hz), rate_hz)
    }

    pub fn with(fusion: Fusion, rate_hz: f32) -> Self {
        Device {
            fusion,
            rate_hz,
            last: None,
            turns: [Quat::NONE; TURNS],
            ready: 0,
            next: 0,
            number: 0,
            jolt_g: 0.0,
            clipped: false,
            rows: [[0; 6]; RAW_ROWS],
            raw_ready: 0,
            raw_number: 0,
        }
    }

    /// Ноль гироскопа, рад/с: измеренный раньше — вернуть, измеренный сейчас — сохранить.
    pub fn set_zero(&mut self, offset: Vec3) {
        self.fusion.set_zero(offset);
    }

    pub fn zero(&self) -> Option<Vec3> {
        self.fusion.zero()
    }

    /// Отсчёт: гироскоп `x y z`, акселерометр `x y z`, как отдал датчик, и когда — 32768 в секунду.
    pub fn feed(&mut self, raw: [i16; 6], ticks: u32) {
        let sample = Sample::from_raw(raw);
        let turn = self.fusion.next(sample);
        self.jolt_g = self.jolt_g.max(sample.accel.norm());
        self.clipped |= raw.iter().any(|value| value.unsigned_abs() >= EDGE as u16);
        if self.raw_ready == RAW_ROWS {
            self.raw_ready = 0; // прошлые никому не нужны
        }
        self.rows[self.raw_ready] = raw;
        self.raw_ready += 1;
        let Some((before, old)) = self.last.replace((ticks, turn)) else {
            self.next = ticks;
            return;
        };
        let gap = ticks.wrapping_sub(before);
        if gap > SLEPT || gap == 0 {
            (self.ready, self.next) = (0, ticks);
            return;
        }
        // пакет никто не забрал — радио не поспевает: прежние повороты уступают место новым
        while ticks.wrapping_sub(self.next) as i32 >= 0 {
            if self.ready == TURNS {
                self.ready = 0;
            }
            let share = self.next.wrapping_sub(before) as f32 / gap as f32;
            self.turns[self.ready] = old.between(turn, share);
            self.ready += 1;
            self.next = self.next.wrapping_add(STEP);
        }
    }

    /// Пакет с позой, если собрался: раз в 40 мс. `also` — биты состояния, которые знает прошивка.
    pub fn pose(&mut self, also: u8, battery_mv: u16) -> Option<[u8; POSE_LEN]> {
        if self.ready < TURNS {
            return None;
        }
        self.ready = 0;
        let settling = if self.fusion.settled() { 0 } else { state::SETTLING };
        let clipped = if self.clipped { state::CLIPPED } else { 0 };
        let pose = Pose {
            number: self.number,
            state: also | settling | clipped,
            battery_mv,
            at: self.next.wrapping_sub(STEP),
            jolt_mg: (self.jolt_g * 1000.0) as u16,
            turns: self.turns,
        };
        self.number = self.number.wrapping_add(1);
        (self.jolt_g, self.clipped) = (0.0, false);
        Some(pose.write())
    }

    /// Сырой пакет, если собрался; сколько в нём байт.
    pub fn raw(&mut self, also: u8, out: &mut [u8]) -> Option<usize> {
        let (at, _) = self.last.filter(|_| self.raw_ready == RAW_ROWS)?;
        self.raw_ready = 0;
        let head = RawHead { number: self.raw_number, state: also, count: RAW_ROWS, rate_hz: self.rate_hz as u16, at };
        self.raw_number = self.raw_number.wrapping_add(1);
        write_raw(head, &self.rows, out)
    }
}

/// То же для прошивки на C.
#[cfg(target_os = "none")]
mod c {
    use super::{Device, POSE_LEN, RAW_LEN};
    use core::cell::UnsafeCell;
    use sensorio_motion::math::Vec3;

    struct Only(UnsafeCell<Option<Device>>);
    // чип однопоточный, а звать из одной нити просит заголовок
    unsafe impl Sync for Only {}
    static ONLY: Only = Only(UnsafeCell::new(None));

    fn only<T>(rest: T, act: impl FnOnce(&mut Device) -> T) -> T {
        // SAFETY: зовут из одной нити, и ни одна из функций ниже не зовёт другую
        unsafe { &mut *ONLY.0.get() }.as_mut().map_or(rest, act)
    }

    #[no_mangle]
    pub extern "C" fn sensorio_begin(rate_hz: f32) {
        // SAFETY: как выше
        unsafe { *ONLY.0.get() = Some(Device::new(rate_hz)) };
    }

    /// # Safety
    /// `rad_s` — три числа.
    #[no_mangle]
    pub unsafe extern "C" fn sensorio_set_zero(rad_s: *const f32) {
        let [x, y, z] = *rad_s.cast::<[f32; 3]>();
        only((), |device| device.set_zero(Vec3::new(x, y, z)));
    }

    /// # Safety
    /// `rad_s` — место под три числа.
    #[no_mangle]
    pub unsafe extern "C" fn sensorio_get_zero(rad_s: *mut f32) -> bool {
        let Some(zero) = only(None, |device| device.zero()) else { return false };
        *rad_s.cast::<[f32; 3]>() = [zero.x, zero.y, zero.z];
        true
    }

    /// # Safety
    /// `raw` — шесть чисел.
    #[no_mangle]
    pub unsafe extern "C" fn sensorio_feed(raw: *const i16, ticks: u32) {
        let raw = *raw.cast::<[i16; 6]>();
        only((), |device| device.feed(raw, ticks));
    }

    #[no_mangle]
    pub extern "C" fn sensorio_percent(battery_mv: u16) -> u8 {
        sensorio_motion::battery::percent(battery_mv).unwrap_or(u8::MAX)
    }

    /// # Safety
    /// `out` — место под 42 байта.
    #[no_mangle]
    pub unsafe extern "C" fn sensorio_pose(out: *mut u8, state: u8, battery_mv: u16) -> u32 {
        let Some(packet) = only(None, |device| device.pose(state, battery_mv)) else { return 0 };
        *out.cast::<[u8; POSE_LEN]>() = packet;
        POSE_LEN as u32
    }

    /// # Safety
    /// `out` — место под 244 байта.
    #[no_mangle]
    pub unsafe extern "C" fn sensorio_raw(out: *mut u8, state: u8) -> u32 {
        let out = &mut *out.cast::<[u8; RAW_LEN]>();
        only(None, |device| device.raw(state, out)).unwrap_or(0) as u32
    }

    #[panic_handler]
    fn stuck(_: &core::panic::PanicInfo) -> ! {
        extern "C" {
            fn sensorio_panic() -> !;
        }
        // SAFETY: прошивка даёт эту функцию: перезапустить чип
        unsafe { sensorio_panic() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sensorio_motion::packet::read_raw;

    const REST: [i16; 6] = [0, 0, 0, 0, 0, 2049];

    /// Отсчёты раз в 1/208 с; пакеты с их временем.
    fn poses(device: &mut Device, from: u32, count: u32, raw: impl Fn(u32) -> [i16; 6]) -> Vec<Pose> {
        (0..count)
            .filter_map(|step| {
                device.feed(raw(step), from.wrapping_add(step * TICKS / 208));
                device.pose(0, 3900).and_then(|bytes| Pose::read(&bytes))
            })
            .collect()
    }

    #[test]
    fn a_packet_every_forty_milliseconds() {
        let mut device = Device::new(208.0);
        let got = poses(&mut device, u32::MAX - 10_000, 208 * 5, |_| REST);
        assert!((123..=125).contains(&got.len()), "{}", got.len());
        for pair in got.windows(2) {
            assert_eq!(pair[1].at.wrapping_sub(pair[0].at), 4 * STEP);
            assert_eq!(pair[1].number, pair[0].number.wrapping_add(1));
        }
        assert!(got[0].state & state::SETTLING != 0 && got[120].state == 0);
        assert!((i32::from(got[100].jolt_mg) - 1000).abs() < 2);
    }

    #[test]
    fn a_turn_is_where_the_gyro_took_it() {
        let mut device = Device::new(208.0);
        device.set_zero(Vec3::default());
        poses(&mut device, 0, 400, |_| REST);
        // 90 °/с вокруг отвеса — секунду
        let got = poses(&mut device, 400 * TICKS / 208, 208, |_| [0, 0, 1286, 0, 0, 2049]);
        let (first, last) = (got[0].turns[0], got[got.len() - 1].turns[3]);
        let turned = last * first.back();
        let angle = 2.0 * turned.z.atan2(turned.w).to_degrees();
        let seconds = f32::from((got.len() * TURNS - 1) as u16) * STEP as f32 / TICKS as f32;
        assert!((angle - 90.0 * seconds).abs() < 0.5, "{angle} за {seconds}");
    }

    #[test]
    fn sleeping_starts_over_and_a_lazy_radio_loses_only_the_old() {
        let mut device = Device::new(208.0);
        poses(&mut device, 0, 100, |_| REST);
        let got = poses(&mut device, 90 * TICKS, 20, |_| REST);
        assert!(got.iter().all(|pose| pose.at >= 90 * TICKS));
        for step in 0..100 {
            device.feed(REST, 91 * TICKS + step * TICKS / 208); // никто не забирает
        }
        let pose = (100..112).find_map(|step| {
            device.feed(REST, 91 * TICKS + step * TICKS / 208);
            device.pose(0, 0).and_then(|bytes| Pose::read(&bytes))
        });
        assert!(pose.unwrap().at > 91 * TICKS + 90 * TICKS / 208);
    }

    #[test]
    fn a_blow_is_marked_once() {
        let mut device = Device::new(208.0);
        let got = poses(&mut device, 0, 100, |step| if step == 50 { [32_767, 0, 0, 0, 0, 32_767] } else { REST });
        assert_eq!(got.iter().filter(|pose| pose.state & state::CLIPPED != 0).count(), 1);
        assert_eq!(got.iter().filter(|pose| pose.jolt_mg > 15_000).count(), 1);
    }

    #[test]
    fn raw_packets_carry_every_sample() {
        let mut device = Device::new(208.0);
        let (mut seen, mut out) = (Vec::new(), [0; RAW_LEN]);
        for step in 0..64 {
            device.feed([step, 0, 0, 0, 0, 2049], step as u32 * TICKS / 208);
            if let Some(size) = device.raw(0, &mut out) {
                let (head, samples) = read_raw(&out[..size]).unwrap();
                assert_eq!((head.rate_hz, head.at), (208, step as u32 * TICKS / 208));
                seen.extend(samples.map(|sample| sample.to_raw()[0]));
            }
        }
        assert_eq!(seen, (0..64).collect::<Vec<i16>>());
    }
}
