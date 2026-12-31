/* Что датчик помнит без питания: ноль гироскопа. С ним ориентация верна сразу, а не через полторы секунды покоя. */
#ifndef SENSORIO_MEMORY_H
#define SENSORIO_MEMORY_H

#include <stdbool.h>

int memory_init(void);

/* Ноль гироскопа, рад/с; false - ещё не мерили. */
bool memory_zero(float rad_s[3]);

/* Записать, если он заметно другой: флеш выдерживает десять тысяч записей. */
void memory_keep_zero(const float rad_s[3]);

#endif
