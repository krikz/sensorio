/*
 * Датчик sensorio. Телефон слушает - меряем, ядро считает ориентацию, шлём; молчит - дремлем и объявляем себя;
 * пять минут никто не трогал - выключаемся до толчка.
 */
#include <errno.h>

#include <zephyr/bluetooth/services/bas.h>
#include <zephyr/fatal.h>
#include <zephyr/kernel.h>
#include <zephyr/logging/log.h>
#include <zephyr/logging/log_ctrl.h>
#include <zephyr/sys/reboot.h>

#include <sensorio.h>

#include "imu.h"
#include "link.h"
#include "memory.h"
#include "power.h"

LOG_MODULE_REGISTER(sensorio, LOG_LEVEL_INF);

#define OFTEN_MS (30 * MSEC_PER_SEC)     /* столько после толчка объявляем себя часто */
#define MEASURE_MS (30 * MSEC_PER_SEC)   /* так часто меряем аккумулятор и бережём ноль гироскопа */
#define SILENT_BATCHES 10                /* столько раз подряд пачка не пришла - датчик завис */

/* Раз в полминуты: заряд - в службу батареи, найденный ядром ноль гироскопа - во флеш. */
static void housekeeping(int64_t *done)
{
	float zero[3];

	if (k_uptime_get() - *done < MEASURE_MS) {
		return;
	}
	*done = k_uptime_get();
	power_measure();
	(void)bt_bas_set_battery_level(power_percent());
	if (sensorio_get_zero(zero)) {
		memory_keep_zero(zero);
	}
}

/* Прошивка сломалась - начать сначала: кнопки у датчика нет, а секунду без пакетов телефон переживёт. */
void k_sys_fatal_error_handler(unsigned int reason, const struct arch_esf *frame)
{
	LOG_PANIC();
	sys_reboot(SYS_REBOOT_COLD);
}

/* То же - когда сломалось ядро. */
_Noreturn void sensorio_panic(void)
{
	sys_reboot(SYS_REBOOT_COLD);
	CODE_UNREACHABLE;
}

/* Пачка отсчётов - ядру; что у него готово - телефону. Не влез пакет в очередь - телефон увидит разрыв в номерах. */
static void feed(const struct imu_batch *batch)
{
	static uint8_t pose[SENSORIO_POSE_LEN], raw[SENSORIO_RAW_LEN];
	uint8_t state = power_state();
	uint32_t size;

	for (int sample = 0; sample < IMU_BATCH; sample++) {
		sensorio_feed(batch->raw[sample], batch->ticks[sample]);
		size = sensorio_pose(pose, state, power_millivolts());
		if (size != 0) {
			(void)link_send_pose(pose, size);
		}
		size = link_wants_raw() ? sensorio_raw(raw, state) : 0;
		if (size != 0) {
			(void)link_send_raw(raw, size);
		}
	}
}

/* Пока телефон слушает. 0 - замолчал, иначе датчик не отвечает. */
static int stream(void)
{
	struct imu_batch batch;
	float zero[3];
	int64_t kept = k_uptime_get();
	int silent = 0;
	int rc = imu_stream();

	if (rc != 0) {
		return rc;
	}
	LOG_INF("меряю, отсчётов в секунду: %d.%02d", (int)imu_rate(), (int)(imu_rate() * 100) % 100);
	sensorio_begin(imu_rate());
	if (memory_zero(zero)) {
		sensorio_set_zero(zero);
	}
	while (rc == 0 && link_listening()) {
		power_alive();
		housekeeping(&kept);
		rc = imu_read(&batch, K_MSEC(100));
		if (rc == -EAGAIN && ++silent < SILENT_BATCHES) {
			rc = 0;
			continue;
		}
		if (rc == 0) {
			silent = 0;
			feed(&batch);
		}
	}
	if (sensorio_get_zero(zero)) {
		memory_keep_zero(zero);
	}
	return rc;
}

/* Пока телефон молчит. 0 - заговорил, иначе датчик не отвечает. */
static int rest(void)
{
	int64_t moved = k_uptime_get(), kept = moved;
	uint8_t trouble = imu_wired() ? 0 : LINK_NO_WIRE;
	bool often = true;
	int rc = imu_watch();

	LOG_INF("дремлю");
	link_advertise(often, trouble);
	while (rc == 0 && !link_listening()) {
		link_wait(K_SECONDS(1));
		power_alive();
		housekeeping(&kept);
		if (imu_moved()) {
			moved = k_uptime_get();
		}
		if (often != (k_uptime_get() - moved < OFTEN_MS)) {
			often = !often;
			link_advertise(often, trouble);
		}
		if (!link_connected() && imu_wired() && (power_state() & SENSORIO_CHARGING) == 0 &&
		    k_uptime_get() - moved > CONFIG_SENSORIO_REST_S * MSEC_PER_SEC) {
			power_off();
		}
	}
	return rc;
}

int main(void)
{
	int remembers;

	(void)power_init();
	power_blink(2);
	remembers = memory_init();
	if (remembers != 0) {
		LOG_ERR("память не читается (%d): начну без нуля гироскопа", remembers);
	}
	if (link_init() != 0) {
		LOG_ERR("радио не поднялось");
		k_sleep(K_SECONDS(5));
		sys_reboot(SYS_REBOOT_COLD);
	}
	(void)bt_bas_set_battery_level(power_percent());
	for (;;) {
		int rc;

		power_alive();
		rc = imu_init();
		if (rc == 0 && !imu_wired()) {
			power_blink(3);
		}
		while (rc == 0) {
			rc = link_listening() ? stream() : rest();
		}
		LOG_ERR("датчик движения: %d", rc);
		link_advertise(true, LINK_NO_SENSOR);
		power_blink(5);
		k_sleep(K_SECONDS(3));
	}
	return 0;
}
