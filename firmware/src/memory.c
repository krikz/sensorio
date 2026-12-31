#include <math.h>
#include <string.h>

#include <zephyr/logging/log.h>
#include <zephyr/settings/settings.h>

#include "memory.h"

LOG_MODULE_REGISTER(memory, LOG_LEVEL_INF);

#define ZERO "sensorio/zero"
#define NOTICEABLE 0.0035f /* 0,2 градуса в секунду */

static float zero[3];
static bool known;

static int load(const char *key, size_t length, settings_read_cb read, void *source)
{
	float stored[3];

	if (strcmp(key, "zero") != 0 || length != sizeof(stored) || read(source, stored, sizeof(stored)) != sizeof(stored)) {
		return 0;
	}
	memcpy(zero, stored, sizeof(zero));
	known = true;
	return 0;
}

SETTINGS_STATIC_HANDLER_DEFINE(sensorio, "sensorio", NULL, load, NULL, NULL);

int memory_init(void)
{
	int rc = settings_subsys_init();

	return rc != 0 ? rc : settings_load_subtree("sensorio");
}

bool memory_zero(float rad_s[3])
{
	memcpy(rad_s, zero, sizeof(zero));
	return known;
}

void memory_keep_zero(const float rad_s[3])
{
	bool same = known;

	for (int axis = 0; axis < 3; axis++) {
		same = same && fabsf(rad_s[axis] - zero[axis]) < NOTICEABLE;
	}
	if (same) {
		return;
	}
	memcpy(zero, rad_s, sizeof(zero));
	known = true;
	if (settings_save_one(ZERO, zero, sizeof(zero)) != 0) {
		LOG_ERR("ноль гироскопа не записался");
	} else {
		LOG_INF("ноль гироскопа записан");
	}
}
