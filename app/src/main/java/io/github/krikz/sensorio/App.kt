package io.github.krikz.sensorio

import android.app.Application
import android.content.Context

/** Тренировка одна на приложение: переживает поворот экрана и закрытое окно. */
class App : Application() {
    val trainer by lazy { Trainer(this) }
    val updater by lazy { Updater(this) }
}

fun Context.trainer(): Trainer = (applicationContext as App).trainer
