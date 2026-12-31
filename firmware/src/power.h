/* Аккумулятор, светодиод, толчок и сон. */
#ifndef SENSORIO_POWER_H
#define SENSORIO_POWER_H

#include <stdbool.h>
#include <stdint.h>

int power_init(void);

/* «Я жив». Главный цикл зовёт это не реже раза в секунду; промолчал десять - чип перезапустится. */
void power_alive(void);

/* Померить аккумулятор. Раз в полминуты хватает. На зарядке его не видно, остаётся прежнее. */
void power_measure(void);

/* Аккумулятор. Не знаем (с самого включения на зарядке или плата мерить не умеет) - 0 мВ и POWER_UNKNOWN процентов. */
#define POWER_UNKNOWN 0xff
uint16_t power_millivolts(void);
uint8_t power_percent(void);

/* SENSORIO_CHARGING и SENSORIO_LOW. */
uint8_t power_state(void);

/* Толкнуть моторчиком, не дольше секунды. */
void power_push(uint16_t milliseconds);

/*
 * Перезапуститься загрузчиком: плата покажет компьютеру диск для новой прошивки. Только пока воткнута в USB, иначе -EPERM.
 * Плата без такого загрузчика - -ENOTSUP.
 */
int power_update(void);

/* «Прошивка работает»: звать, когда прожила минуту. Трижды подряд не прожила - датчик в USB сам станет диском. */
void power_healthy(void);

/* Мигнуть столько раз. */
void power_blink(uint8_t times);

/* Глубокий сон: чип выключен, разбудит толчок. Не возвращается. Звать, только если imu_wakes(). */
void power_off(void);

#endif
