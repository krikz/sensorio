/*
 * Служба 5e4501a0-7c1e-4b5a-9a3d-0c6b7f5e2d10 (раскладка пакетов - ../core/motion/src/packet.rs):
 *   …01a1  поза, уведомления
 *   …01a2  сырые отсчёты, уведомления
 *   …01a3  толчок в ногу, запись без ответа: uint16, миллисекунд
 *   …01a4  «UF2» - стать диском для новой прошивки, запись; только на зарядке
 * Кроме неё - стандартные «батарея» и «об устройстве». В объявлении - адрес службы: по нему телефон ищет датчик и с
 * погашенным экраном.
 */
#include <stdio.h>
#include <string.h>

#include <zephyr/bluetooth/bluetooth.h>
#include <zephyr/bluetooth/conn.h>
#include <zephyr/bluetooth/gatt.h>
#include <zephyr/bluetooth/services/bas.h>
#include <zephyr/bluetooth/uuid.h>
#include <zephyr/kernel.h>
#include <zephyr/logging/log.h>
#include <zephyr/sys/byteorder.h>

#include "link.h"
#include "power.h"

LOG_MODULE_REGISTER(link, LOG_LEVEL_INF);

#define UUID(number) BT_UUID_128_ENCODE(0x5e450100 + (number), 0x7c1e, 0x4b5a, 0x9a3d, 0x0c6b7f5e2d10)

static const struct bt_uuid_128 uuid_service = BT_UUID_INIT_128(UUID(0xa0));
static const struct bt_uuid_128 uuid_pose = BT_UUID_INIT_128(UUID(0xa1));
static const struct bt_uuid_128 uuid_raw = BT_UUID_INIT_128(UUID(0xa2));
static const struct bt_uuid_128 uuid_push = BT_UUID_INIT_128(UUID(0xa3));
static const struct bt_uuid_128 uuid_update = BT_UUID_INIT_128(UUID(0xa4));

static struct bt_conn *phone;
static atomic_t pose_wanted, raw_wanted;
static bool advertise_often = true, advertising;
static uint8_t extra_state;
static K_SEM_DEFINE(phone_acted, 0, 1);

static void pose_subscribed(const struct bt_gatt_attr *attr, uint16_t value)
{
	atomic_set(&pose_wanted, value == BT_GATT_CCC_NOTIFY);
	k_sem_give(&phone_acted);
}

static void raw_subscribed(const struct bt_gatt_attr *attr, uint16_t value)
{
	atomic_set(&raw_wanted, value == BT_GATT_CCC_NOTIFY);
}

static ssize_t push_written(struct bt_conn *conn, const struct bt_gatt_attr *attr, const void *buffer, uint16_t length,
			    uint16_t offset, uint8_t flags)
{
	if (offset != 0 || length != sizeof(uint16_t)) {
		return BT_GATT_ERR(BT_ATT_ERR_INVALID_ATTRIBUTE_LEN);
	}
	power_push(sys_get_le16(buffer));
	return length;
}

/* Корпус заклеен, до кнопки сброса не достать - загрузчик зовёт телефон. Слово целиком, чтобы не позвать случайно. */
static ssize_t update_written(struct bt_conn *conn, const struct bt_gatt_attr *attr, const void *buffer, uint16_t length,
			      uint16_t offset, uint8_t flags)
{
	if (offset != 0 || length != 3 || memcmp(buffer, "UF2", 3) != 0) {
		return BT_GATT_ERR(BT_ATT_ERR_VALUE_NOT_ALLOWED);
	}
	return power_update() == 0 ? length : BT_GATT_ERR(BT_ATT_ERR_WRITE_REQ_REJECTED);
}

BT_GATT_SERVICE_DEFINE(sensorio, BT_GATT_PRIMARY_SERVICE(&uuid_service),
		       BT_GATT_CHARACTERISTIC(&uuid_pose.uuid, BT_GATT_CHRC_NOTIFY, BT_GATT_PERM_NONE, NULL, NULL, NULL),
		       BT_GATT_CCC(pose_subscribed, BT_GATT_PERM_READ | BT_GATT_PERM_WRITE),
		       BT_GATT_CHARACTERISTIC(&uuid_raw.uuid, BT_GATT_CHRC_NOTIFY, BT_GATT_PERM_NONE, NULL, NULL, NULL),
		       BT_GATT_CCC(raw_subscribed, BT_GATT_PERM_READ | BT_GATT_PERM_WRITE),
		       BT_GATT_CHARACTERISTIC(&uuid_push.uuid, BT_GATT_CHRC_WRITE_WITHOUT_RESP, BT_GATT_PERM_WRITE, NULL,
					      push_written, NULL),
		       BT_GATT_CHARACTERISTIC(&uuid_update.uuid, BT_GATT_CHRC_WRITE, BT_GATT_PERM_WRITE, NULL, update_written,
					      NULL), );

#define POSE_ATTRIBUTE (&sensorio.attrs[1])
#define RAW_ATTRIBUTE (&sensorio.attrs[4])

/* В объявлении - имя службы и заряд: приложение покажет его в списке, ещё не подключаясь. */
static uint8_t maker_data[] = {0xff, 0xff, 0, 0}; /* 0xffff - «без номера производителя»; заряд в % или 255, состояние */

static const struct bt_data advertisement[] = {
	BT_DATA_BYTES(BT_DATA_FLAGS, BT_LE_AD_GENERAL | BT_LE_AD_NO_BREDR),
	BT_DATA_BYTES(BT_DATA_UUID128_ALL, UUID(0xa0)),
	BT_DATA(BT_DATA_MANUFACTURER_DATA, maker_data, sizeof(maker_data)),
};

static char name[sizeof("Sensorio XXXX")];

void link_tell_battery(void)
{
#if defined(CONFIG_BT_BAS)
	(void)bt_bas_set_battery_level(power_percent());
#endif
}

static void advertise(struct k_work *work)
{
	const struct bt_data scan_answer[] = {BT_DATA(BT_DATA_NAME_COMPLETE, name, strlen(name))};
	const struct bt_le_adv_param *pace =
		advertise_often ? BT_LE_ADV_PARAM(BT_LE_ADV_OPT_CONN, BT_GAP_ADV_FAST_INT_MIN_2, BT_GAP_ADV_FAST_INT_MAX_2, NULL)
				: BT_LE_ADV_PARAM(BT_LE_ADV_OPT_CONN, BT_GAP_ADV_SLOW_INT_MIN, BT_GAP_ADV_SLOW_INT_MAX, NULL);
	int rc;

	if (phone != NULL) {
		return;
	}
	advertising = false;
	(void)bt_le_adv_stop();
	maker_data[2] = power_percent();
	maker_data[3] = power_state() | extra_state;
	rc = bt_le_adv_start(pace, advertisement, ARRAY_SIZE(advertisement), scan_answer, ARRAY_SIZE(scan_answer));
	advertising = rc == 0;
	if (rc != 0) {
		LOG_ERR("объявления не пошли: %d", rc);
	}
}

static K_WORK_DEFINE(advertise_work, advertise);

void link_advertise(bool often, uint8_t state)
{
	advertise_often = often;
	extra_state = state;
	k_work_submit(&advertise_work);
}

void link_wait(k_timeout_t wait)
{
	(void)k_sem_take(&phone_acted, wait);
}

static void connected(struct bt_conn *conn, uint8_t error)
{
	advertising = false;
	if (error != 0) {
		return;
	}
	phone = bt_conn_ref(conn);
	LOG_INF("телефон подключился");
}

static void disconnected(struct bt_conn *conn, uint8_t reason)
{
	LOG_INF("телефон отключился: 0x%02x", reason);
	bt_conn_unref(phone);
	phone = NULL;
	atomic_set(&pose_wanted, 0);
	atomic_set(&raw_wanted, 0);
	k_sem_give(&phone_acted);
}

/* Освободилось место под соединение: ушёл телефон - или advertise() остановила объявления, а тогда они уже идут снова. */
static void recycled(void)
{
	if (!advertising) {
		link_advertise(true, extra_state);
	}
}

BT_CONN_CB_DEFINE(connection) = {.connected = connected, .disconnected = disconnected, .recycled = recycled};

int link_init(void)
{
	bt_addr_le_t address;
	size_t count = 1;
	int rc = bt_enable(NULL);

	if (rc != 0) {
		return rc;
	}
	bt_id_get(&address, &count);
	snprintf(name, sizeof(name), "Sensorio %02X%02X", address.a.val[1], address.a.val[0]);
	rc = bt_set_name(name);
	LOG_INF("я - %s", name);
	return rc;
}

bool link_listening(void)
{
	return atomic_get(&pose_wanted) != 0;
}

bool link_connected(void)
{
	return phone != NULL;
}

bool link_wants_raw(void)
{
	return atomic_get(&raw_wanted) != 0;
}

int link_send_pose(const uint8_t *data, size_t size)
{
	return bt_gatt_notify(NULL, POSE_ATTRIBUTE, data, size);
}

int link_send_raw(const uint8_t *data, size_t size)
{
	return bt_gatt_notify(NULL, RAW_ATTRIBUTE, data, size);
}
