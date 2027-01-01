package io.github.krikz.sensorio

/** Вид поворота, который просим показать. Имя ложится в запись, [ask] — в наушник. */
enum class Kind(val ask: String) {
    Up("Покажи десять дуг с разгрузкой вверх. На смене канта вставай."),
    Down("Теперь десять с разгрузкой вниз. На смене канта приседай."),
    Carve("И десять карвингом. Доску не крути, ложись на кант и жди."),
}

/**
 * «Показать тренеру»: чтобы узнавать виды поворотов, ядру нужны примеры, а доставать телефон в перчатках никто не станет. Поэтому ведёт голос:
 * просит вид, считает дуги, ждёт остановки и просит следующий. В запись у каждого примера ложится метка.
 */
class Show {
    /** Что просим сейчас; показал всё — пусто. */
    var kind: Kind? = Kind.entries.first()
        private set
    private var seen = 0

    /** Проехал дугу. Набралось — что сказать. */
    fun turned(): String? = if (++seen == ENOUGH) DONE else null

    /** Остановился: что дальше. Двух-трёх дуг ядро могло и не заметить — это не повод просить ещё раз. */
    fun stood(): String {
        if (seen < ALMOST) return MORE
        seen = 0
        kind = kind?.let { Kind.entries.getOrNull(it.ordinal + 1) }
        return kind?.ask ?: THANKS
    }

    companion object {
        private const val ENOUGH = 10
        private const val ALMOST = 7
        const val DONE = "Есть десять! Остановись и подожди."
        const val MORE = "Маловато. Ещё несколько таких же."
        const val THANKS = "Спасибо, всё записал. Дальше катайся как хочешь."
    }
}
