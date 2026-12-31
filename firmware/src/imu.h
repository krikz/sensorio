/* Датчик движения LSM6DS3 / LSM6DS3TR-C по I2C. */
#ifndef SENSORIO_IMU_H
#define SENSORIO_IMU_H

#include <stdbool.h>
#include <stdint.h>

#include <zephyr/kernel.h>

#define IMU_BATCH 8 /* отсчётов за одно прерывание: 38,5 мс */

struct imu_batch {
	int16_t raw[IMU_BATCH][6];   /* гироскоп x y z, акселерометр x y z, как их отдал датчик */
	uint32_t ticks[IMU_BATCH];   /* когда снят каждый, 32768 в секунду, по кругу */
};

/* Подать питание, найти датчик и сбросить. 0 или отрицательный errno. */
int imu_init(void);

/* Дошёл ли до чипа провод INT1. Без него датчик работает, но из глубокого сна чип будить некому. */
bool imu_wired(void);

/* Мерить около 208 раз в секунду, до 2000 градусов в секунду и 16 g. Полсекунды уходит на то, чтобы узнать частоту. */
int imu_stream(void);

/* Сколько отсчётов в секунду датчик снимает на самом деле: паспортные 208 гуляют на проценты. */
float imu_rate(void);

/* Очередная пачка. -EAGAIN - ещё не собралась за wait, другое - датчик не отвечает. */
int imu_read(struct imu_batch *batch, k_timeout_t wait);

/* Дремать и ждать толчка: гироскоп выключен, толчок поднимает вывод INT1 и держит его до imu_moved(). */
int imu_watch(void);

/* Был ли толчок с прошлого вопроса. */
bool imu_moved(void);

/* Вывод INT1 будит чип из глубокого сна. */
int imu_wakes_chip(void);

#endif
