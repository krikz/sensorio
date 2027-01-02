//! Вход для Андроида: `io.github.krikz.sensorio.Core`.
//!
//! Ядро живёт за числом-ручкой. Звать из одной нити: замка внутри нет.

use jni::objects::{JByteArray, JClass, JFloatArray, JIntArray};
use jni::sys::{jboolean, jfloat, jfloatArray, jint, jlong, jstring};
use jni::JNIEnv;
use sensorio_motion::battery;
use sensorio_motion::body::{Place, Side};
use sensorio_motion::coach::{Drill, Sport};

use crate::check::Check;
use crate::Phone;

/// Ручка — в ядро. Ноль — ядра нет, и вызов ничего не делает.
fn core<'a>(handle: jlong) -> Option<&'a mut Phone> {
    // SAFETY: ручку выдаёт только `create`, после `free` Kotlin её обнуляет, нить одна
    unsafe { (handle as *mut Phone).as_mut() }
}

fn place(number: jint) -> Option<Place> {
    Place::ALL.get(usize::try_from(number).ok()?).copied()
}

#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_create(
    _: JNIEnv,
    _: JClass,
    sport: jint,
    left_front: jboolean,
) -> jlong {
    let sport = match sport {
        1 => Sport::Ski,
        2 => Sport::Squat,
        _ => Sport::Board,
    };
    let front = if left_front != 0 { Side::Left } else { Side::Right };
    Box::into_raw(Box::new(Phone::new(sport, front))) as jlong
}

#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_free(_: JNIEnv, _: JClass, handle: jlong) {
    if handle != 0 {
        // SAFETY: ручку выдал `create`, и больше её никто не тронет
        drop(unsafe { Box::from_raw(handle as *mut Phone) });
    }
}

/// Пакет датчика: заряд, % (255 — мерить нечем), и состояние старшими битами; не разобрался — -1.
#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_packet(
    env: JNIEnv,
    _: JClass,
    handle: jlong,
    number: jint,
    bytes: JByteArray,
    arrived_us: jlong,
) -> jint {
    let heard = || {
        let bytes = env.convert_byte_array(&bytes).ok()?;
        let pose = core(handle)?.packet(place(number)?, &bytes, arrived_us)?;
        Some(jint::from(battery::percent(pose.battery_mv).unwrap_or(u8::MAX)) | jint::from(pose.state) << 8)
    };
    heard().unwrap_or(-1)
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
extern "system" fn Java_io_github_krikz_sensorio_Core_moved(
    _: JNIEnv,
    _: JClass,
    handle: jlong,
    number: jint,
    at_us: jlong,
    gx: jfloat,
    gy: jfloat,
    gz: jfloat,
    ax: jfloat,
    ay: jfloat,
    az: jfloat,
) {
    if let Some((phone, place)) = core(handle).zip(place(number)) {
        phone.moved(place, at_us, [gx, gy, gz], [ax, ay, az]);
    }
}

/// Давление воздуха, гПа.
#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_pressed(
    _: JNIEnv,
    _: JClass,
    handle: jlong,
    at_us: jlong,
    hpa: jfloat,
) {
    if let Some(phone) = core(handle) {
        phone.pressed(at_us, hpa);
    }
}

/// Место со спутников: высота и насколько ей верить, м, и скорость, м/с.
#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_placed(
    _: JNIEnv,
    _: JClass,
    handle: jlong,
    at_us: jlong,
    metres: jfloat,
    close_m: jfloat,
    speed: jfloat,
) {
    if let Some(phone) = core(handle) {
        phone.placed(at_us, metres, close_m, speed);
    }
}

/// Что оттачивать, по порядку [`Drill::ALL`] с единицы; ноль — всё подряд.
#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_drill(_: JNIEnv, _: JClass, handle: jlong, number: jint) {
    if let Some(phone) = core(handle) {
        let at = usize::try_from(number - 1).ok();
        phone.drill(at.and_then(|at| Drill::ALL.get(at)).copied());
    }
}

/// Примерка датчиков; надетые — битами по порядку мест.
#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_fit(_: JNIEnv, _: JClass, handle: jlong, worn: jint) {
    if let Some(phone) = core(handle) {
        phone.fit(worn as u32);
    }
}

/// Поехали с этими датчиками.
#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_go(_: JNIEnv, _: JClass, handle: jlong, worn: jint) {
    if let Some(phone) = core(handle) {
        phone.go(worn as u32);
    }
}

/// События с прошлого раза, по строке на каждое; ничего не было — `null`.
#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_run(
    env: JNIEnv,
    _: JClass,
    handle: jlong,
    now_us: jlong,
) -> jstring {
    told(&env, core(handle).map(|phone| phone.run(now_us)).unwrap_or_default())
}

fn told(env: &JNIEnv, lines: Vec<String>) -> jstring {
    if lines.is_empty() {
        return std::ptr::null_mut();
    }
    env.new_string(lines.join("\n")).map_or(std::ptr::null_mut(), |text| text.into_raw())
}

/// Итог спуска, который не кончился сам, — по строке на событие, как в `run`.
#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_sumUp(env: JNIEnv, _: JClass, handle: jlong) -> jstring {
    told(&env, core(handle).map(|phone| phone.sum_up()).unwrap_or_default())
}

/// Сколько спусков сегодня уже кончилось.
#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_already(_: JNIEnv, _: JClass, handle: jlong, descents: jint) {
    if let Some(phone) = core(handle) {
        phone.already(u16::try_from(descents).unwrap_or_default());
    }
}

/// Что вышло в прошлом спуске: по два числа на правило, как их отдало его событие.
#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_before(env: JNIEnv, _: JClass, handle: jlong, kept: JIntArray) {
    let Some(phone) = core(handle) else { return };
    let mut values = vec![0; env.get_array_length(&kept).unwrap_or(0) as usize];
    if env.get_int_array_region(&kept, 0, &mut values).is_ok() {
        let values: Vec<_> = values.into_iter().map(|value| u16::try_from(value).unwrap_or_default()).collect();
        phone.before(&values);
    }
}

fn floats(env: &JNIEnv, values: &[f32]) -> jfloatArray {
    let filled = env.new_float_array(values.len() as jint).and_then(|array| {
        env.set_float_array_region(&array, 0, values)?;
        Ok(array.into_raw())
    });
    filled.unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_drawn(env: JNIEnv, _: JClass, handle: jlong) -> jfloatArray {
    floats(&env, &core(handle).map_or([f32::NAN; 7], |phone| phone.drawn()))
}

#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_balance(env: JNIEnv, _: JClass, handle: jlong) -> jfloatArray {
    floats(&env, &core(handle).map_or([f32::NAN; 2], |phone| phone.balance()))
}

#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_mounts(env: JNIEnv, _: JClass, handle: jlong) -> jfloatArray {
    floats(&env, &core(handle).map(|phone| phone.mounts()).unwrap_or_default())
}

#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_wear(env: JNIEnv, _: JClass, handle: jlong, saved: JFloatArray) {
    let Some(phone) = core(handle) else { return };
    let mut values = vec![0.0; env.get_array_length(&saved).unwrap_or(0) as usize];
    if env.get_float_array_region(&saved, 0, &mut values).is_ok() {
        phone.wear(&values);
    }
}

// ------------------------------------------------------------------ проверка одного датчика

/// Ручка — в проверку, по тем же правилам, что и [`core`].
fn check<'a>(handle: jlong) -> Option<&'a mut Check> {
    // SAFETY: ручку выдаёт только `checkNew`, после `checkFree` Kotlin её обнуляет, нить одна
    unsafe { (handle as *mut Check).as_mut() }
}

/// Проверить датчик; `state` — что он сказал о себе в объявлении.
#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_checkNew(
    _: JNIEnv,
    _: JClass,
    state: jint,
    now_us: jlong,
) -> jlong {
    Box::into_raw(Box::new(Check::new(state as u8, now_us))) as jlong
}

#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_checkFree(_: JNIEnv, _: JClass, handle: jlong) {
    if handle != 0 {
        // SAFETY: ручку выдал `checkNew`, и больше её никто не тронет
        drop(unsafe { Box::from_raw(handle as *mut Check) });
    }
}

/// Пакет датчика: поза или, если `raw`, сырые отсчёты.
#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_checkPacket(
    env: JNIEnv,
    _: JClass,
    handle: jlong,
    raw: jboolean,
    bytes: JByteArray,
    arrived_us: jlong,
) {
    if let Some((check, bytes)) = check(handle).zip(env.convert_byte_array(&bytes).ok()) {
        if raw != 0 {
            check.raw(&bytes, arrived_us);
        } else {
            check.pose(&bytes);
        }
    }
}

/// Как громко телефон слышит датчик, дБм.
#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_checkSignal(_: JNIEnv, _: JClass, handle: jlong, dbm: jint) {
    if let Some(check) = check(handle) {
        check.signal(dbm);
    }
}

/// Что сказать человеку и сделать телефону, по строке JSON; ничего — `null`.
#[no_mangle]
extern "system" fn Java_io_github_krikz_sensorio_Core_checkRun(
    env: JNIEnv,
    _: JClass,
    handle: jlong,
    now_us: jlong,
) -> jstring {
    told(&env, check(handle).map(|check| check.run(now_us)).unwrap_or_default())
}
