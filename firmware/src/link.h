/* Радио: Bluetooth LE. Датчик - периферия, телефон подключается сам. */
#ifndef SENSORIO_LINK_H
#define SENSORIO_LINK_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include <zephyr/kernel.h>

/* Состояние в объявлении, кроме SENSORIO_…: */
#define LINK_NO_WIRE 0x40   /* провод INT1 не дошёл: датчик работает, но сам не выключается */
#define LINK_NO_SENSOR 0x80 /* чип жив, а датчик движения не отвечает */

/* Поднять радио. Объявлять себя начнёт link_advertise(). */
int link_init(void);

/* Объявления чаще (только что пошевелили) или реже (лежит); state - что добавить к состоянию в объявлении. */
void link_advertise(bool often, uint8_t state);

/* Заряд - в стандартную службу батареи, если плата умеет его мерить. */
void link_tell_battery(void);

/* Подождать, пока телефон что-нибудь сделает: начнёт слушать или замолчит. */
void link_wait(k_timeout_t wait);

/* Телефон подключён и слушает движение. */
bool link_listening(void);

/* Телефон подключён. */
bool link_connected(void);

/* Телефон слушает и сырые отсчёты. */
bool link_wants_raw(void);

int link_send_pose(const uint8_t *data, size_t size);
int link_send_raw(const uint8_t *data, size_t size);

#endif
