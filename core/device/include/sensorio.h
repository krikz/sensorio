// Ядро датчика для прошивки на C. Собрать:
//   cargo build --release -p sensorio-device --target thumbv7em-none-eabihf
//   → target/thumbv7em-none-eabihf/release/libsensorio_device.a
//
// Датчик в чипе один. Звать всё из одной нити, из прерывания — нельзя: счёт идёт десятки микросекунд.
#pragma once
#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define SENSORIO_POSE_LEN 42
#define SENSORIO_RAW_LEN 244

// Биты состояния. Первые три ставит прошивка, остальные — ядро.
#define SENSORIO_CHARGING 0x01
#define SENSORIO_LOW 0x02

// Служба BLE. Поза и сырой звук — notify, толчок — write without response: два байта, младший первым, — сколько
// миллисекунд трясти моторчиком (больше тысячи — тысяча).
#define SENSORIO_SERVICE_UUID "5e4501a0-7c1e-4b5a-9a3d-0c6b7f5e2d10"
#define SENSORIO_POSE_UUID "5e4501a1-7c1e-4b5a-9a3d-0c6b7f5e2d10"
#define SENSORIO_RAW_UUID "5e4501a2-7c1e-4b5a-9a3d-0c6b7f5e2d10"
#define SENSORIO_NUDGE_UUID "5e4501a3-7c1e-4b5a-9a3d-0c6b7f5e2d10"

// Начать — и начать заново после сна. rate_hz — сколько отсчётов в секунду на самом деле: у LSM6DS3 паспортные 104 и 208
// гуляют на проценты, и на столько же ошибся бы каждый поворот. Померить по кварцу 32768 Гц за секунду-другую.
void sensorio_begin(float rate_hz);

// Ноль гироскопа, рад/с. Измеренный раньше — вернуть сразу после sensorio_begin. Измеренный сейчас (датчик полежал
// полторы секунды) — сохранить во флеш: get вернёт true.
void sensorio_set_zero(const float rad_s[3]);
bool sensorio_get_zero(float rad_s[3]);

// Отсчёт, как отдал датчик на пределах ±2000 °/с и ±16 g: гироскоп x y z, акселерометр x y z. ticks — когда снят, 32768 в
// секунду, по кругу.
void sensorio_feed(const int16_t raw[6], uint32_t ticks);

// Пакет с позой: 42 — готов, отправить; 0 — рано. Готов раз в 40 мс, спрашивать после каждого отсчёта.
uint32_t sensorio_pose(uint8_t out[SENSORIO_POSE_LEN], uint8_t state, uint16_t battery_mv);

// Сырой пакет — то же самое, пока телефон на него подписан: его длина или 0.
uint32_t sensorio_raw(uint8_t out[SENSORIO_RAW_LEN], uint8_t state);

// Сколько осталось в аккумуляторе, %; 0 мВ — мерить нечем, 255. Телефон считает по той же кривой.
uint8_t sensorio_percent(uint16_t battery_mv);

// Даёт прошивка: ядро сломалось, перезапустить чип.
_Noreturn void sensorio_panic(void);

#ifdef __cplusplus
}
#endif
