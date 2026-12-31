/*
 * «Телефон»: находит датчик по службе, подключается, слушает движение и по расписанию просит остальное.
 * Каждая строка печати - событие для check.py:
 *   A <заряд %> <состояние>      объявление датчика
 *   C / D                        подключился / отключился
 *   M <время телефона> <hex>     пакет позы
 *   R <время телефона> <hex>     сырые отсчёты
 *   T <мс>                       попросил толкнуть
 *   B <код>                      попросил загрузчик, и вот ответ: 0 - будет, иначе ошибка ATT
 */
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

#include <zephyr/bluetooth/bluetooth.h>
#include <zephyr/bluetooth/conn.h>
#include <zephyr/bluetooth/gatt.h>
#include <zephyr/bluetooth/uuid.h>
#include <zephyr/kernel.h>
#include <zephyr/sys/byteorder.h>
#include <zephyr/sys/printk.h>

#define UUID(number) BT_UUID_128_ENCODE(0x5e450100 + (number), 0x7c1e, 0x4b5a, 0x9a3d, 0x0c6b7f5e2d10)

static const struct bt_uuid_128 uuid_service = BT_UUID_INIT_128(UUID(0xa0));
static const struct bt_uuid_128 uuid_pose = BT_UUID_INIT_128(UUID(0xa1));
static const struct bt_uuid_128 uuid_raw = BT_UUID_INIT_128(UUID(0xa2));
static const struct bt_uuid_128 uuid_push = BT_UUID_INIT_128(UUID(0xa3));
static const struct bt_uuid_128 uuid_update = BT_UUID_INIT_128(UUID(0xa4));

static struct bt_conn *sensor;
static uint16_t pose_handle, raw_handle, push_handle, update_handle, end_handle;
static struct bt_gatt_subscribe_params pose, raw;
static struct bt_gatt_discover_params discovery, find_pose_ccc, find_raw_ccc;
static struct bt_gatt_exchange_params mtu;
static K_SEM_DEFINE(found_all, 0, 1);
static K_SEM_DEFINE(answered, 0, 1);
static K_SEM_DEFINE(gone, 0, 1);

/* Печатают две нити: строка должна лечь целиком. */
static void say(const char *format, ...)
{
	static K_MUTEX_DEFINE(pen);
	va_list values;

	va_start(values, format);
	k_mutex_lock(&pen, K_FOREVER);
	vprintk(format, values);
	k_mutex_unlock(&pen);
	va_end(values);
}

static void print_packet(char kind, const uint8_t *data, uint16_t length)
{
	static char line[2 * 251 + 1];

	for (uint16_t index = 0; index < length; index++) {
		snprintf(&line[index * 2], 3, "%02x", data[index]);
	}
	say("%c %u %s\n", kind, (uint32_t)k_uptime_ticks(), line);
}

static uint8_t heard(struct bt_conn *conn, struct bt_gatt_subscribe_params *params, const void *data, uint16_t length)
{
	if (data != NULL) {
		print_packet(params == &pose ? 'M' : 'R', data, length);
	}
	return BT_GATT_ITER_CONTINUE;
}

static uint8_t discovered(struct bt_conn *conn, const struct bt_gatt_attr *attr, struct bt_gatt_discover_params *params)
{
	const struct bt_gatt_chrc *characteristic;

	if (attr == NULL) {
		k_sem_give(&found_all);
		return BT_GATT_ITER_STOP;
	}
	characteristic = attr->user_data;
	if (bt_uuid_cmp(characteristic->uuid, &uuid_pose.uuid) == 0) {
		pose_handle = characteristic->value_handle;
	} else if (bt_uuid_cmp(characteristic->uuid, &uuid_raw.uuid) == 0) {
		raw_handle = characteristic->value_handle;
	} else if (bt_uuid_cmp(characteristic->uuid, &uuid_push.uuid) == 0) {
		push_handle = characteristic->value_handle;
	} else if (bt_uuid_cmp(characteristic->uuid, &uuid_update.uuid) == 0) {
		update_handle = characteristic->value_handle;
	}
	end_handle = attr->handle + 2;
	return BT_GATT_ITER_CONTINUE;
}

static void mtu_set(struct bt_conn *conn, uint8_t error, struct bt_gatt_exchange_params *params)
{
	say("U %u\n", bt_gatt_get_mtu(conn));
	discovery.func = discovered;
	discovery.start_handle = BT_ATT_FIRST_ATTRIBUTE_HANDLE;
	discovery.end_handle = BT_ATT_LAST_ATTRIBUTE_HANDLE;
	discovery.type = BT_GATT_DISCOVER_CHARACTERISTIC;
	(void)bt_gatt_discover(conn, &discovery);
}

static bool read_advertisement(struct bt_data *data, void *user_data)
{
	uint8_t *seen = user_data;

	if (data->type == BT_DATA_UUID128_ALL && data->data_len == 16 &&
	    memcmp(data->data, uuid_service.val, 16) == 0) {
		seen[0] = 1;
	} else if (data->type == BT_DATA_MANUFACTURER_DATA && data->data_len == 4) {
		seen[1] = data->data[2];
		seen[2] = data->data[3];
	}
	return true;
}

static void seen(const bt_addr_le_t *address, int8_t strength, uint8_t type, struct net_buf_simple *advertisement)
{
	uint8_t sensor_seen[3] = {0};

	if (sensor != NULL || (type != BT_GAP_ADV_TYPE_ADV_IND)) {
		return;
	}
	bt_data_parse(advertisement, read_advertisement, sensor_seen);
	if (sensor_seen[0] == 0) {
		return;
	}
	say("A %u %u\n", sensor_seen[1], sensor_seen[2]);
	(void)bt_le_scan_stop();
	(void)bt_conn_le_create(address, BT_CONN_LE_CREATE_CONN, BT_LE_CONN_PARAM(24, 32, 0, 400), &sensor);
}

static void look(void)
{
	(void)bt_le_scan_start(BT_LE_SCAN_PASSIVE, seen);
}

static void connected(struct bt_conn *conn, uint8_t error)
{
	if (error != 0) {
		say("E %u\n", error);
		bt_conn_unref(sensor);
		sensor = NULL;
		look();
		return;
	}
	say("C\n");
	mtu.func = mtu_set;
	(void)bt_gatt_exchange_mtu(conn, &mtu);
}

static void disconnected(struct bt_conn *conn, uint8_t reason)
{
	say("D %u\n", reason);
	bt_conn_unref(sensor);
	sensor = NULL;
	k_sem_give(&gone);
}

BT_CONN_CB_DEFINE(connection) = {.connected = connected, .disconnected = disconnected};

static void listen(struct bt_gatt_subscribe_params *params, uint16_t handle, struct bt_gatt_discover_params *ccc)
{
	params->notify = heard;
	params->value = BT_GATT_CCC_NOTIFY;
	params->value_handle = handle;
	params->ccc_handle = BT_GATT_AUTO_DISCOVER_CCC_HANDLE;
	params->end_handle = end_handle;
	params->disc_params = ccc;
	(void)bt_gatt_subscribe(sensor, params);
}

static void push(uint16_t milliseconds)
{
	uint8_t command[2];

	sys_put_le16(milliseconds, command);
	say("T %u\n", milliseconds);
	(void)bt_gatt_write_without_response(sensor, push_handle, command, sizeof(command), false);
}

static void update_answered(struct bt_conn *conn, uint8_t error, struct bt_gatt_write_params *params)
{
	say("B %u\n", error);
	k_sem_give(&answered);
}

static void ask_update(const char *word)
{
	static struct bt_gatt_write_params request;

	request.func = update_answered;
	request.handle = update_handle;
	request.data = word;
	request.length = strlen(word);
	if (bt_gatt_write(sensor, &request) == 0) {
		(void)k_sem_take(&answered, K_SECONDS(5));
	}
}

/* Подключились: слушать позу, потом три секунды ещё и сырые, толкнуть, попросить загрузчик и уйти. */
static void visit(int seconds)
{
	k_sem_take(&found_all, K_FOREVER);
	listen(&pose, pose_handle, &find_pose_ccc);
	k_sleep(K_SECONDS(seconds));
	listen(&raw, raw_handle, &find_raw_ccc);
	k_sleep(K_SECONDS(3));
	(void)bt_gatt_unsubscribe(sensor, &raw);
	push(300);
	k_sleep(K_SECONDS(1));
	push(5000); /* дольше секунды датчик толкать не станет */
	k_sleep(K_SECONDS(2));
	ask_update("UF3"); /* не то слово */
	ask_update("UF2"); /* то самое, но послушается, только если воткнут в USB */
	(void)bt_conn_disconnect(sensor, BT_HCI_ERR_REMOTE_USER_TERM_CONN);
	k_sem_take(&gone, K_FOREVER);
}

int main(void)
{
	(void)bt_enable(NULL);
	look();
	visit(CONFIG_PHONE_LISTEN_S);
	k_sleep(K_SECONDS(2));
	/* второй раз: датчик должен снова объявить себя и помнить свой ноль */
	look();
	visit(5);
	k_sleep(K_SECONDS(CONFIG_PHONE_AWAY_S));
	/* третий: за это время он уснул, и найти его можно только после толчка */
	look();
	visit(CONFIG_PHONE_LAST_S);
	return 0;
}
