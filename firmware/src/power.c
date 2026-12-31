#include <errno.h>

#if defined(CONFIG_SOC_SERIES_NRF52)
#include <hal/nrf_power.h>
#include <hal/nrf_wdt.h>
#include <zephyr/linker/devicetree_regions.h>
#endif

#include <zephyr/drivers/adc.h>
#include <zephyr/drivers/gpio.h>
#include <zephyr/drivers/watchdog.h>
#include <zephyr/init.h>
#include <zephyr/kernel.h>
#include <zephyr/logging/log.h>
#include <zephyr/sys/poweroff.h>
#include <zephyr/sys/reboot.h>
#include <zephyr/sys/util.h>

#include <sensorio.h>

#include "imu.h"
#include "power.h"

LOG_MODULE_REGISTER(power, LOG_LEVEL_INF);

#define USER DT_PATH(zephyr_user)
#define PUSH_MAX_MS 1000
#define HUNG_MS 10000
#define LOW_PERCENT 10

/* Не описан вывод в накладке платы - port у него NULL. */
static const struct gpio_dt_spec motor = GPIO_DT_SPEC_GET_OR(USER, push_gpios, {0});
static const struct gpio_dt_spec led = GPIO_DT_SPEC_GET_OR(DT_ALIAS(led0), gpios, {0});

static const struct device *const watchdog = DEVICE_DT_GET(DT_ALIAS(watchdog0));
static int watch = -1;

static uint16_t millivolts; /* 0 - не знаем */

/* Литий-полимерный под нагрузкой в несколько миллиампер: мВ и сколько осталось, %. */
static const struct {
	uint16_t millivolts;
	uint8_t percent;
} discharge[] = {{4150, 100}, {3980, 80}, {3850, 60}, {3770, 40}, {3700, 20}, {3600, 8}, {3400, 0}};

static void set(const struct gpio_dt_spec *pin, int value)
{
	if (pin->port != NULL) {
		(void)gpio_pin_set_dt(pin, value);
	}
}

static void motor_off(struct k_work *work)
{
	set(&motor, 0);
}

static K_WORK_DELAYABLE_DEFINE(motor_off_work, motor_off);

static void blink(struct k_work *work);
static K_WORK_DELAYABLE_DEFINE(blink_work, blink);
static atomic_t blinks; /* переключений светодиода осталось: чётное - погашен */

static void blink(struct k_work *work)
{
	atomic_val_t left = atomic_get(&blinks);

	set(&led, left % 2);
	if (left > 0) {
		atomic_dec(&blinks);
		k_work_reschedule(&blink_work, left % 2 == 1 ? K_MSEC(30) : K_MSEC(170));
	}
}

/* Воткнут ли в USB. Узнать нечем - считаем, что нет. */
static bool charging(void)
{
#if defined(CONFIG_SOC_SERIES_NRF52)
	return (nrf_power_usbregstatus_get(NRF_POWER) & NRF_POWER_USBREGSTATUS_VBUSDETECT_MASK) != 0;
#else
	return false;
#endif
}

#if DT_NODE_HAS_PROP(USER, io_channels)
static const struct adc_dt_spec battery = ADC_DT_SPEC_GET(USER);

static int battery_init(void)
{
	return adc_channel_setup_dt(&battery);
}

void power_measure(void)
{
	int16_t sample = 0;
	int32_t value;
	struct adc_sequence sequence = {.buffer = &sample, .buffer_size = sizeof(sample)};

	if (charging()) {
		return; /* от USB на VDDH приходит его напряжение, а не аккумулятора: помним прежнее */
	}
	if (adc_sequence_init_dt(&battery, &sequence) != 0 || adc_read_dt(&battery, &sequence) != 0) {
		return;
	}
	value = sample;
	if (adc_raw_to_millivolts_dt(&battery, &value) == 0) {
		millivolts = (uint16_t)CLAMP(value * 5, 0, UINT16_MAX); /* внутри чипа делитель на пять */
	}
}
#else
static int battery_init(void)
{
	return 0;
}

void power_measure(void)
{
}
#endif

int power_init(void)
{
	/* Кнопки у датчика нет: зависнет - перезапустить его некому. */
	const struct wdt_timeout_cfg hung = {.window.max = HUNG_MS, .flags = WDT_FLAG_RESET_SOC};
	int rc = 0;

	/* Моторчик - первым делом в ноль: пока вывод не настроен, он включён. */
	if (motor.port != NULL) {
		rc = gpio_pin_configure_dt(&motor, GPIO_OUTPUT_INACTIVE);
	}
	if (led.port != NULL) {
		rc = rc != 0 ? rc : gpio_pin_configure_dt(&led, GPIO_OUTPUT_INACTIVE);
	}
	rc = rc != 0 ? rc : battery_init();
	power_measure();

	watch = wdt_install_timeout(watchdog, &hung);
	if (watch >= 0 && wdt_setup(watchdog, WDT_OPT_PAUSE_HALTED_BY_DBG) != 0) {
		(void)wdt_setup(watchdog, 0); /* не всякий сторож умеет ждать отладчика */
	}
	return rc;
}

void power_alive(void)
{
	if (watch >= 0) {
		(void)wdt_feed(watchdog, watch);
	}
}

uint16_t power_millivolts(void)
{
	return millivolts;
}

uint8_t power_percent(void)
{
	if (millivolts == 0) {
		return POWER_UNKNOWN;
	}
	if (millivolts >= discharge[0].millivolts) {
		return 100;
	}
	for (size_t step = 1; step < ARRAY_SIZE(discharge); step++) {
		if (millivolts >= discharge[step].millivolts) {
			int above = millivolts - discharge[step].millivolts;
			int span = discharge[step - 1].millivolts - discharge[step].millivolts;

			return discharge[step].percent + above * (discharge[step - 1].percent - discharge[step].percent) / span;
		}
	}
	return 0;
}

uint8_t power_state(void)
{
	if (charging()) {
		return SENSORIO_CHARGING;
	}
	return power_percent() < LOW_PERCENT ? SENSORIO_LOW : 0;
}

void power_push(uint16_t milliseconds)
{
	if (milliseconds > 0) {
		set(&motor, 1);
		k_work_reschedule(&motor_off_work, K_MSEC(MIN(milliseconds, PUSH_MAX_MS)));
	}
}

void power_blink(uint8_t times)
{
	atomic_set(&blinks, 2 * times - 1);
	k_work_reschedule(&blink_work, K_NO_WAIT);
}

#if defined(CONFIG_SOC_SERIES_NRF52)
/* Слово загрузчику Adafruit: стать диском; компьютера нет - через три секунды он запустит прошивку снова. */
#define SHOW_DISK 0x57

/*
 * Сколько стартов подряд не прожили и минуты. Это в памяти: её не трогает никакой сброс, а регистры чипа сторожевой таймер
 * стирает. Место - в накладке платы, где не пишет и загрузчик.
 */
#define FALLS_MOST 3
#define KEPT 0x5E4501A4 /* после подачи питания в памяти мусор, а не это слово */
static struct {
	uint32_t is;
	uint32_t falls;
} kept Z_GENERIC_SECTION(LINKER_DT_NODE_REGION_NAME(DT_NODELABEL(kept)));

static void to_loader(struct k_work *work)
{
	kept.falls = 0; /* новую прошивку судить заново */
	nrf_power_gpregret_set(NRF_POWER, 0, SHOW_DISK);
	sys_reboot(SYS_REBOOT_WARM);
}

static K_WORK_DELAYABLE_DEFINE(to_loader_work, to_loader);

int power_update(void)
{
	if (!charging()) {
		return -EPERM;
	}
	k_work_schedule(&to_loader_work, K_MSEC(300)); /* ответ телефону ещё должен уйти */
	return 0;
}

void power_healthy(void)
{
	kept.falls = 0;
}

/*
 * Прошивка, которая падает или виснет при старте, в заклеенном датчике - навсегда: телефон до неё не достучится. Поэтому
 * раньше всего остального - счёт и сторожевой таймер: он идёт и без кварца, а драйвер потом будет кормить его же.
 */
static int count_falls(void)
{
	if (kept.is != KEPT) {
		kept.is = KEPT;
		kept.falls = 0;
	}
	if (kept.falls >= FALLS_MOST && charging()) {
		to_loader(NULL);
	}
	kept.falls = MIN(kept.falls + 1, FALLS_MOST);

	nrf_wdt_behaviour_set(NRF_WDT, NRF_WDT_BEHAVIOUR_RUN_SLEEP_MASK);
	nrf_wdt_reload_value_set(NRF_WDT, HUNG_MS / MSEC_PER_SEC * 32768);
	nrf_wdt_reload_request_enable(NRF_WDT, NRF_WDT_RR0);
	nrf_wdt_task_trigger(NRF_WDT, NRF_WDT_TASK_START);
	/* после программного сброса он уже идёт, и остаток у него - от прежней жизни */
	nrf_wdt_reload_request_set(NRF_WDT, NRF_WDT_RR0);
	return 0;
}

SYS_INIT(count_falls, PRE_KERNEL_1, 0);
#else
int power_update(void)
{
	return -ENOTSUP;
}

void power_healthy(void)
{
}
#endif

void power_off(void)
{
#if defined(CONFIG_POWEROFF)
	LOG_INF("сплю до толчка");
	set(&motor, 0);
	set(&led, 0);
	power_healthy();
	(void)imu_watch();
	(void)imu_wake_chip();
	sys_poweroff();
#endif
}
