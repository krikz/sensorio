/*
 * LSM6DS3 (WHO_AM_I 0x69) и LSM6DS3TR-C (0x6A): регистры, которые нам нужны, у них одни и те же.
 *
 * Отсчёты копит сам датчик, в своей очереди. Накопилось IMU_BATCH - он поднимает INT1, чип просыпается и забирает пачку
 * одним чтением. Время отсчётов - по часам чипа: фронт INT1 приходит с последним отсчётом пачки, его дрожание сглажено.
 * Нет INT1 (на плате не выведен или провод не дошёл) - чип сам спрашивает очередь каждые полмиллисекунды: точности хватает,
 * а батарея садится быстрее.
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
#define CTRL3_C_INT_LOW 0x20 /* INT1 в покое поднят, а не опущен */

#define ODR_208 0x50
#define ODR_26 0x20
#define SCALE_16G 0x04
#define SCALE_2000DPS 0x0C
#define FIFO_OVERRUN 0x40
#define FIFO_ODR_208_CONTINUOUS 0x2E

#define WORDS 6 /* слов в отсчёте: гироскоп, потом акселерометр */
#define BATCH_WORDS (IMU_BATCH * WORDS)

#define USER DT_PATH(zephyr_user)

/* Не описан вывод в накладке платы - port у него NULL. */
static const struct gpio_dt_spec power = GPIO_DT_SPEC_GET_OR(USER, imu_power_gpios, {0});
static const struct gpio_dt_spec ground = GPIO_DT_SPEC_GET_OR(USER, imu_ground_gpios, {0});
static const struct gpio_dt_spec select = GPIO_DT_SPEC_GET_OR(USER, imu_cs_gpios, {0});
static const struct gpio_dt_spec ready = GPIO_DT_SPEC_GET_OR(USER, imu_int_gpios, {0});
static struct i2c_dt_spec bus = {.bus = DEVICE_DT_GET(DT_NODELABEL(i2c0))};

static struct gpio_callback ready_callback;
static bool hooked, wired;
static K_SEM_DEFINE(ready_seen, 0, 1);
static atomic_t edge_time; /* тики на фронте INT1; 0 - фронта с прошлого чтения не было */

/* Часы отсчётов, в 1/256 тика. */
#define TICKS 32768 /* в секунде */
#define PERIOD_NOMINAL (TICKS * 256 / 208)
#define RATE_BATCHES 11 /* по стольким пачкам меряется частота */
static int64_t last_sample; /* последний отсчёт прошлой пачки; 0 - часы ещё не поставлены */
static int64_t last_edge;   /* когда набралась прошлая пачка, в целых тиках; 0 - этот миг не застали */
static int32_t period = PERIOD_NOMINAL;

static int64_t ticks_now(void)
{
#if CONFIG_SYS_CLOCK_TICKS_PER_SEC == TICKS
	return k_uptime_ticks();
#else
	return (int64_t)(k_cycle_get_64() * TICKS / sys_clock_hw_cycles_per_sec());
#endif
}

static int set_up(const struct gpio_dt_spec *pin, gpio_flags_t flags)
{
	return pin->port != NULL ? gpio_pin_configure_dt(pin, flags) : 0;
}

/* Что INT1 делает с чипом: ничего, прерывает или будит. */
static int listen_ready(gpio_flags_t flags)
{
	return ready.port != NULL ? gpio_pin_interrupt_configure_dt(&ready, flags) : 0;
}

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
	uint32_t now = (uint32_t)ticks_now();

	atomic_set(&edge_time, now != 0 ? (atomic_val_t)now : 1);
	k_sem_give(&ready_seen);
}

static int reset(void)
{
	int rc = put(CTRL3_C, CTRL3_C_RESET);

	k_msleep(2);
	return rc != 0 ? rc : put(CTRL3_C, CTRL3_C_NORMAL);
}

/* Модуль сидит прямо на выводах чипа: «земля» и питание ему - тоже выводы. Завис - снять питание и подать снова. */
static int power_cycle(void)
{
	/* CS тоже вниз: через его подтяжку модуль подпитывался бы и не выключился. */
	int rc = set_up(&power, GPIO_OUTPUT_INACTIVE);

	rc = rc != 0 ? rc : set_up(&select, GPIO_OUTPUT_INACTIVE);
	rc = rc != 0 ? rc : set_up(&ground, GPIO_OUTPUT_INACTIVE);
	rc = rc != 0 ? rc : set_up(&ready, GPIO_INPUT);
	if (power.port == NULL) {
		(void)i2c_recover_bus(bus.bus); /* питание не снять - хотя бы вытолкать недосказанный байт */
	} else {
		k_msleep(100);
	}
	rc = rc != 0 ? rc : set_up(&select, GPIO_INPUT); /* подтянут вверх: разговор по I2C */
	rc = rc != 0 ? rc : set_up(&power, GPIO_OUTPUT_ACTIVE);
	k_msleep(35); /* датчик просыпается до 35 мс */
	return rc;
}

/* Дошёл ли провод INT1: датчик по просьбе держит его то поднятым, то опущенным, а без провода он всегда опущен. */
static bool find_wire(void)
{
	bool up, down;

	if (ready.port == NULL) {
		return false;
	}
	(void)put(CTRL3_C, CTRL3_C_NORMAL | CTRL3_C_INT_LOW);
	k_msleep(1);
	up = gpio_pin_get_dt(&ready) == 1;
	(void)put(CTRL3_C, CTRL3_C_NORMAL);
	k_msleep(1);
	down = gpio_pin_get_dt(&ready) == 0;
	return up && down;
}

int imu_init(void)
{
	static const uint8_t addresses[] = {0x6B, 0x6A};
	uint8_t who = 0;
	int rc = power_cycle();

	if (rc != 0) {
		return rc;
	}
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
	if (!hooked && ready.port != NULL) {
		gpio_init_callback(&ready_callback, on_ready, BIT(ready.pin));
		rc = gpio_add_callback(ready.port, &ready_callback);
		hooked = rc == 0;
	}
	rc = rc != 0 ? rc : reset();
	wired = rc == 0 && find_wire();
	LOG_INF("датчик 0x%02x по адресу 0x%02x, INT1 %s", who, bus.addr,
		wired ? "на месте" : imu_wire_lost() ? "не дошёл" : "не выведен");
	return rc;
}

bool imu_wakes(void)
{
	return wired;
}

bool imu_wire_lost(void)
{
	return ready.port != NULL && !wired;
}

/* Настоящий шаг датчика - между двумя застигнутыми фронтами: по одному шагу он виден с ошибкой в процент, по 88 - в сотую. */
static int measure_rate(void)
{
	struct imu_batch batch;
	int64_t first = 0;
	int since = -1; /* пачек после той, с которой меряем */

	for (int attempt = 0; attempt < 3 * RATE_BATCHES; attempt++) {
		int rc = imu_read(&batch, K_MSEC(100));

		if (rc == -EAGAIN) {
			since = last_sample != 0 ? since : -1; /* очередь переполнилась - счёт сначала */
			continue;
		}
		if (rc != 0) {
			return rc;
		}
		since += since >= 0 ? 1 : 0;
		if (attempt == 0 || last_edge == 0) {
			continue; /* первая пачка могла начаться до того, как датчик разогнался */
		}
		if (since < 0) {
			first = last_edge;
			since = 0;
		} else if (since >= RATE_BATCHES) {
			period = (int32_t)((last_edge - first) * 256 / (since * IMU_BATCH));
			last_sample = last_edge * 256;
			break;
		}
	}
	if (period < PERIOD_NOMINAL * 9 / 10 || period > PERIOD_NOMINAL * 11 / 10) {
		period = PERIOD_NOMINAL;
	}
	return 0;
}

float imu_rate(void)
{
	return 256.0f * TICKS / (float)period;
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
	rc = rc != 0 ? rc : listen_ready(wired ? GPIO_INT_EDGE_TO_ACTIVE : GPIO_INT_DISABLE);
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
 * Часы отсчётов. edge - когда снят последний отсчёт пачки; 0 - этот миг не застали, тогда верим счёту.
 * Восьмая доля ошибки идёт во время, ещё меньше - в шаг: фронт дрожит на десятки микросекунд, а шаг меняется медленно.
 */
static void tell_time(struct imu_batch *batch, uint32_t edge)
{
	int64_t expected = last_sample + (int64_t)IMU_BATCH * period;
	int64_t now = ticks_now();

	last_edge = edge != 0 ? now - (int64_t)((uint32_t)now - edge) : 0;
	if (last_sample == 0) {
		expected = (last_edge != 0 ? last_edge : now) * 256;
	} else if (last_edge != 0) {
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

/* Сколько слов в очереди. Отрицательное - errno; -EAGAIN - очередь пришлось начать заново. */
static int queued(void)
{
	uint8_t status[4], rest[WORDS * 2];
	int rc = i2c_burst_read_dt(&bus, FIFO_STATUS1, status, sizeof(status));
	int pattern;

	if (rc != 0) {
		return rc;
	}
	if ((status[1] & FIFO_OVERRUN) != 0) {
		rc = restart_queue();
		return rc != 0 ? rc : -EAGAIN;
	}
	pattern = status[2] | (status[3] & 0x03) << 8;
	if (pattern % WORDS != 0) {
		/* Очередь начинается с середины отсчёта: дочитать его и выбросить. */
		rc = i2c_burst_read_dt(&bus, FIFO_DATA_OUT, rest, (WORDS - pattern % WORDS) * 2);
		return rc != 0 ? rc : -EAGAIN;
	}
	return status[0] | (status[1] & 0x07) << 8;
}

/* Дождаться пачки; сколько слов в очереди и в edge - когда она набралась (0 - не застали). */
static int wait_batch(uint32_t *edge, k_timeout_t wait)
{
	k_timepoint_t deadline = sys_timepoint_calc(wait);
	uint32_t now = 0;
	int level;

	if (wired) {
		if (gpio_pin_get_dt(&ready) != 1) {
			(void)k_sem_take(&ready_seen, wait); /* не дождались - всё равно спросим очередь: фронт мог пропасть */
		}
		level = queued();
		if (level >= BATCH_WORDS) {
			*edge = (uint32_t)atomic_set(&edge_time, 0);
			k_sem_reset(&ready_seen);
		}
		return level;
	}
	for (;;) {
		level = queued();
		if (level < 0 || level >= BATCH_WORDS || sys_timepoint_expired(deadline)) {
			*edge = now; /* полмиллисекунды назад пачки ещё не было */
			return level;
		}
		k_sleep(K_USEC(500));
		now = (uint32_t)ticks_now();
	}
}

int imu_read(struct imu_batch *batch, k_timeout_t wait)
{
	uint32_t edge = 0;
	int level = wait_batch(&edge, wait);
	int rc;

	if (level < BATCH_WORDS) {
		return level < 0 ? level : -EAGAIN;
	}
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
	int rc = listen_ready(GPIO_INT_DISABLE);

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

int imu_wake_chip(void)
{
	return listen_ready(GPIO_INT_LEVEL_ACTIVE);
}
