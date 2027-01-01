package io.github.krikz.sensorio

/**
 * Вид поворота, который просим показать. Имя ложится в запись, [ask] — в наушник. По [drill] ядро узнаёт его: узнало — [seen], нет — [again],
 * но только раз.
 */
enum class Kind(val drill: Drill, val ask: String, val seen: String? = null, val again: String? = null) {
    Up(
        Drill.Up,
        "Покажи десять дуг с разгрузкой вверх. На смене канта вставай.",
        "Вижу, встаёшь.",
        "Не разглядел, как ты встаёшь. Ещё десять, и вставай выше.",
    ),
    Down(
        Drill.Down,
        "Теперь десять с разгрузкой вниз. На смене канта приседай.",
        "Вижу, приседаешь.",
        "Не разглядел, как ты приседаешь. Ещё десять, и приседай ниже.",
    ),

    /** Чистую нитку от лёгкого подскальзывания телефон не отличает — и судить не берётся. */
    Carve(Drill.Carve, "Теперь десять карвингом. Доску не крути, ложись на кант и жди."),

    /** Горизонтальная работа: она — для всех видов сразу. */
    Eight(
        Drill.Eight,
        "И последние десять — таз восьмёркой. В начале дуги к носу, к концу — к хвосту.",
        "Вижу восьмёрку.",
        "Восьмёрку не разглядел. Ещё десять, и таз води размашистее.",
    ),
}

/**
 * «Показать тренеру»: чтобы узнавать виды поворотов, ядру нужны примеры, а доставать телефон в перчатках никто не станет. Поэтому ведёт голос:
 * просит вид, считает дуги, ждёт остановки, говорит, разглядел ли, и просит следующий. В запись у каждого примера ложится метка.
 */
class Show {
    /** Что просим сейчас; показал всё — пусто. */
    var kind: Kind? = Kind.entries.first()
        private set
    private var seen = 0

    /** О скольких дугах ядро могло судить и в скольких узнало этот вид. */
    private var judged = 0
    private var known = 0
    private var repeated = false

    /** Проехал дугу; [good] — узнало ли её ядро, `null` — судить не по чему. Набралось — что сказать. */
    fun turned(good: Boolean?): String? {
        if (good != null) judged++
        if (good == true) known++
        return if (++seen == ENOUGH) DONE else null
    }

    /** Остановился: что сказать, по порядку. Двух-трёх дуг ядро могло и не заметить — это не повод просить ещё раз. */
    fun stood(): List<String> {
        val now = kind
        if (now == null || seen < ALMOST) return listOf(MORE)
        val (sees, well) = (judged >= FEW) to (2 * known >= judged)
        seen = 0
        judged = 0
        known = 0
        if (sees && !well && now.again != null && !repeated) {
            repeated = true
            return listOf(now.again)
        }
        repeated = false
        kind = Kind.entries.getOrNull(now.ordinal + 1)
        return listOfNotNull(now.seen.takeIf { sees && well }, kind?.ask ?: THANKS)
    }

    companion object {
        /** Просим десять, а ждём двенадцать: о первых дугах после остановки ядро ещё не судит. */
        private const val ENOUGH = 12
        private const val ALMOST = 7
        private const val FEW = 3
        const val DONE = "Есть десять! Остановись и подожди."
        const val MORE = "Маловато. Ещё несколько таких же."
        const val THANKS = "Спасибо, всё записал. Дальше катайся как хочешь."
    }
}
