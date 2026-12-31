/*
 * LSM6DS3 (WHO_AM_I 0x69) и LSM6DS3TR-C (0x6A): регистры, которые нам нужны, у них одни и те же.
 *
 * Отсчёты копит сам датчик, в своей очереди. Накопилось IMU_BATCH - он поднимает INT1, чип просыпается и забирает пачку
 * одним чтением. Время отсчётов - по часам чипа: фронт INT1 приходит с последним отсчётом пачки, его дрожание сглажено.
 */
#include <errno.h>
#include <stdlib.h>

#include <zephyr/device.h>
#include <zephyr/drivers/gpio.h>
#include <zephyr/drivers/i2c.h>
#include <zephyr/logging/log.h>
#include <zephyr/sys/byteorder.h>

#include "imu.h"

LOG_MODULE_REGISTER(imu, LOG_LEVEL_INF);

#define FIFO_CTRL1 0x06
#define FIFO_CTRL2 0x07
#define FIFO_CTRL3 0x08
#define FIFO_CTRL5 0x0A
#define INT1_CTRL 0x0D
#define WHO_AM_I 0x0F
#define CTRL1_XL 0x10
#define CTRL2_G 0x11
#define CTRL3_C 0x12
#define CTRL6_C 0x15
#define WAKE_UP_SRC 0x1B
#define FIFO_STATUS1 0x3A
#define FIFO_DATA_OUT 0x3E
#define TAP_CFG 0x58
#define WAKE_UP_THS 0x5B
#define WAKE_UP_DUR 0x5C
#define MD1_CFG 0x5E

#define IS_LSM6DS3 0x69
#define IS_LSM6DS3TR_C 0x6A

#define CTRL3_C_NORMAL 0x44 /* BDU: слово не меняется посреди чтения; IF_INC: адрес растёт сам */
#define CTRL3_C_RESET 0x01

#define ODR_208 0x50
#define ODR_26 0x20
#define SCALE_16G 0x04
#define SCALE_2000DPS 0x0C
#define FIFO_OVERRUN 0x40
#define FIFO_ODR_208_CONTINUOUS 0x2E

#define WORDS 6 /* слов в отсчёте: гироскоп, потом акселерометр */
#define BATCH_WORDS (IMU_BATCH * WORDS)


#define USER DT_PATH(zephyr_user)

static const struct gpio_dt_spec power = GPIO_DT_SPEC_GET(USER, imu_power_gpios);
static const struct gpio_dt_spec ground = GPIO_DT_SPEC_GET(USER, imu_ground_gpios);
static const struct gpio_dt_spec select = GPIO_DT_SPEC_GET(USER, imu_cs_gpios);
static const struct gpio_dt_spec ready = GPIO_DT_SPEC_GET(USER, imu_int_gpios);
static struct i2c_dt_spec bus = {.bus = DEVICE_DT_GET(DT_NODELABEL(i2c0))};

static struct gpio_callback ready_callback;
static bool hooked;
static K_SEM_DEFINE(ready_seen, 0, 1);
static atomic_t edge_time; /* тики на фронте INT1; 0 - фронта с прошлого чтения не было */

/* Часы отсчётов, в 1/256 тика: 32768 тиков в секунде. */
#define PERIOD_NOMINAL (CONFIG_SYS_CLOCK_TICKS_PER_SEC * 256 / 208)
#define RATE_BATCHES 12 /* по стольким пачкам меряется частота */
static int64_t last_sample; /* последний отсчёт прошлой пачки; 0 - часы ещё не поставлены */
static int64_t last_edge;   /* последний фронт INT1, в целых тиках */
static int32_t period = PERIOD_NOMINAL;

static int put(uint8_t reg, uint8_t value)
{
	return i2c_reg_write_byte_dt(&bus, reg, value);
}

/* Записать всё подряд, остановиться на первой ошибке. */
static int put_all(const uint8_t (*pairs)[2], size_t count)
{
	for (size_t pair = 0; pair < count; pair++) {
		int rc = put(pairs[pair][0], pairs[pair][1]);

		if (rc != 0) {
			return rc;
		}
	}
	return 0;
}

static void on_ready(const struct device *port, struct gpio_callback *callback, uint32_t pins)
{
	uint32_t now = (uint32_t)k_uptime_ticks();

	atomic_set(&edge_time, now != 0 ? (atomic_val_t)now : 1);
	k_sem_give(&ready_seen);
}

static int reset(void)
{
	int rc = put(CTRL3_C, CTRL3_C_RESET);

	k_msleep(2);
	return rc != 0 ? rc : put(CTRL3_C, CTRL3_C_NORMAL);
}

int imu_init(void)
{
	static const uint8_t addresses[] = {0x6B, 0x6A};
	uint8_t who = 0;
	int rc;

	/* Модуль сидит прямо на выводах чипа: «земля» и питание ему - тоже выводы. Завис - снять питание и подать снова. */
	rc = gpio_pin_configure_dt(&power, GPIO_OUTPUT_INACTIVE);
	k_msleep(10);
	rc = rc != 0 ? rc : gpio_pin_configure_dt(&ground, GPIO_OUTPUT_INACTIVE);
	rc = rc != 0 ? rc : gpio_pin_configure_dt(&select, GPIO_INPUT); /* подтяжка вверх: разговор по I2C */
	rc = rc != 0 ? rc : gpio_pin_configure_dt(&ready, GPIO_INPUT);
	rc = rc != 0 ? rc : gpio_pin_configure_dt(&power, GPIO_OUTPUT_ACTIVE);
	if (rc != 0) {
		return rc;
	}
	k_msleep(35); /* датчик просыпается до 35 мс */

	for (size_t attempt = 0; attempt < ARRAY_SIZE(addresses); attempt++) {
		bus.addr = addresses[attempt];
		rc = i2c_reg_read_byte_dt(&bus, WHO_AM_I, &who);
		if (rc == 0 && (who == IS_LSM6DS3 || who == IS_LSM6DS3TR_C)) {
			break;
		}
		rc = -ENODEV;
	}
	if (rc != 0) {
		LOG_ERR("датчик не отвечает, WHO_AM_I=0x%02x", who);
		return rc;
	}
	LOG_INF("датчик 0x%02x по адресу 0x%02x", who, bus.addr);

	if (!hooked) {
		gpio_init_callback(&ready_callback, on_ready, BIT(ready.pin));
		rc = gpio_add_callback(ready.port, &ready_callback);
		hooked = rc == 0;
	}
	return rc != 0 ? rc : reset();
}

/* Настоящий шаг датчика - по фронтам первых пачек: по одному фронту он виден с ошибкой в процент, по двенадцати - в сотую. */
static int measure_rate(void)
{
	struct imu_batch batch;
	int64_t first = 0;
	int rc = 0;

	for (int seen = 0, missed = 0; seen <= RATE_BATCHES && missed < RATE_BATCHES;) {
		rc = imu_read(&batch, K_MSEC(100));
		if (rc == -EAGAIN) {
			missed++;
			continue;
		}
		if (rc != 0) {
			return rc;
		}
		if (seen == 1) {
			first = last_edge; /* первая пачка могла начаться до того, как датчик разогнался */
		} else if (seen == RATE_BATCHES) {
			period = (int32_t)((last_edge - first) * 256 / ((RATE_BATCHES - 1) * IMU_BATCH));
			last_sample = last_edge * 256;
			if (period < PERIOD_NOMINAL * 9 / 10 || period > PERIOD_NOMINAL * 11 / 10) {
				period = PERIOD_NOMINAL;
			}
		}
		seen++;
	}
	return rc;
}

float imu_rate(void)
{
	return 256.0f * CONFIG_SYS_CLOCK_TICKS_PER_SEC / (float)period;
}

int imu_stream(void)
{
	static const uint8_t setup[][2] = {
		{FIFO_CTRL1, BATCH_WORDS},             /* столько слов в очереди - поднять INT1 */
		{FIFO_CTRL2, 0},
		{FIFO_CTRL3, 0x09},                    /* в очередь каждый отсчёт обоих */
		{INT1_CTRL, 0x08},                     /* INT1 - «в очереди набралось» */
		{CTRL1_XL, ODR_208 | SCALE_16G},
		{CTRL2_G, ODR_208 | SCALE_2000DPS},
		{FIFO_CTRL5, FIFO_ODR_208_CONTINUOUS},
	};
	int rc = reset();

	last_sample = 0;
	period = PERIOD_NOMINAL;
	k_sem_reset(&ready_seen);
	atomic_set(&edge_time, 0);
	rc = rc != 0 ? rc : gpio_pin_interrupt_configure_dt(&ready, GPIO_INT_EDGE_TO_ACTIVE);
	rc = rc != 0 ? rc : put_all(setup, ARRAY_SIZE(setup));
	return rc != 0 ? rc : measure_rate();
}

/* Очередь переполнилась: опустошить и собирать заново. */
static int restart_queue(void)
{
	int rc = put(FIFO_CTRL5, 0);

	LOG_WRN("очередь датчика переполнилась");
	last_sample = 0;
	return rc != 0 ? rc : put(FIFO_CTRL5, FIFO_ODR_208_CONTINUOUS);
}

/*
 * Часы отсчётов. edge - фронт INT1, если он пришёл как раз с последним отсчётом пачки, иначе 0: тогда верим счёту.
 * Восьмая доля ошибки идёт во время, ещё меньше - в шаг: фронт дрожит на десятки микросекунд, а шаг меняется медленно.
 */
static void tell_time(struct imu_batch *batch, uint32_t edge)
{
	int64_t expected = last_sample + (int64_t)IMU_BATCH * period;
	int64_t now = (int64_t)k_uptime_ticks();

	last_edge = edge != 0 ? now - (int64_t)((uint32_t)now - edge) : now;
	if (last_sample == 0) {
		expected = last_edge * 256;
	} else if (edge != 0) {
		int64_t error = last_edge * 256 - expected;

		if (llabs(error) > 2 * period) {
			expected += error; /* сбились: чип долго был занят или датчик перезапустился */
		} else {
			expected += error / 8;
			period += (int32_t)(error / (IMU_BATCH * 16));
			period = CLAMP(period, PERIOD_NOMINAL * 9 / 10, PERIOD_NOMINAL * 11 / 10);
		}
	}
	last_sample = expected;
	for (int sample = 0; sample < IMU_BATCH; sample++) {
		batch->ticks[sample] = (uint32_t)((expected - (int64_t)(IMU_BATCH - 1 - sample) * period) / 256);
	}
}

int imu_read(struct imu_batch *batch, k_timeout_t wait)
{
	uint8_t status[4];
	uint32_t edge;
	int level, pattern, rc;

	if (gpio_pin_get_dt(&ready) != 1) {
		(void)k_sem_take(&ready_seen, wait); /* не дождались - всё равно спросим очередь: фронт мог пропасть */
	}
	rc = i2c_burst_read_dt(&bus, FIFO_STATUS1, status, sizeof(status));
	if (rc != 0) {
		return rc;
	}
	if ((status[1] & FIFO_OVERRUN) != 0) {
		rc = restart_queue();
		return rc != 0 ? rc : -EAGAIN;
	}
	level = status[0] | (status[1] & 0x07) << 8;
	pattern = status[2] | (status[3] & 0x03) << 8;
	if (pattern % WORDS != 0) {
		/* Очередь начинается с середины отсчёта: дочитать его и выбросить. */
		uint8_t rest[WORDS * 2];

		rc = i2c_burst_read_dt(&bus, FIFO_DATA_OUT, rest, (WORDS - pattern % WORDS) * 2);
		return rc != 0 ? rc : -EAGAIN;
	}
	if (level < BATCH_WORDS) {
		return -EAGAIN;
	}
	edge = (uint32_t)atomic_set(&edge_time, 0);
	k_sem_reset(&ready_seen);
	rc = i2c_burst_read_dt(&bus, FIFO_DATA_OUT, (uint8_t *)batch->raw, sizeof(batch->raw));
	if (rc != 0) {
		return rc;
	}
	for (int sample = 0; sample < IMU_BATCH; sample++) {
		for (int word = 0; word < WORDS; word++) {
			batch->raw[sample][word] = (int16_t)sys_le16_to_cpu((uint16_t)batch->raw[sample][word]);
		}
	}
	tell_time(batch, level < BATCH_WORDS + WORDS ? edge : 0);
	return 0;
}

int imu_watch(void)
{
	static const uint8_t setup[][2] = {
		{TAP_CFG, 0x81},      /* прерывания включены, INT1 держится до чтения WAKE_UP_SRC */
		{WAKE_UP_THS, 0x02},  /* толчок от 62 мg */
		{WAKE_UP_DUR, 0x00},
		{MD1_CFG, 0x20},      /* INT1 - «толкнули» */
		{CTRL6_C, 0x10},      /* акселерометр в экономном режиме */
		{CTRL2_G, 0x00},      /* гироскоп выключен: он ест почти всё */
		{CTRL1_XL, ODR_26},
	};
	int rc = gpio_pin_interrupt_configure_dt(&ready, GPIO_INT_DISABLE);

	rc = rc != 0 ? rc : reset();
	rc = rc != 0 ? rc : put_all(setup, ARRAY_SIZE(setup));
	if (rc == 0) {
		k_msleep(100); /* первые отсчёты фильтр принимает за толчок */
		(void)imu_moved();
	}
	return rc;
}

bool imu_moved(void)
{
	uint8_t source = 0;

	return i2c_reg_read_byte_dt(&bus, WAKE_UP_SRC, &source) == 0 && (source & 0x08) != 0;
}

int imu_wakes_chip(void)
{
	return gpio_pin_interrupt_configure_dt(&ready, GPIO_INT_LEVEL_ACTIVE);
}
