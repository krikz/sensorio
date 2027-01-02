package io.github.krikz.sensorio

enum class Sport(val title: String) {
    Board("Доска"), Ski("Лыжи"), Squat("Присед")
}

/** Где датчик; порядок — как в ядре. */
enum class Place(val title: String) {
    Pelvis("таз"),
    LeftThigh("левое бедро"),
    LeftShank("левая голень"),
    RightThigh("правое бедро"),
    RightShank("правая голень"),
    Chest("грудь"),
    LeftArm("левая рука"),
    RightArm("правая рука"),
    Board("доска"),
}

/** Где лежит телефон. */
enum class Pocket(val title: String) {
    Chest("на груди"), Hip("в штанах"), Hands("не в кармане")
}

enum class Stage { Idle, Fitting, Going }

/** Датчик, которого услышали: `place` пусто — ещё не сказали, куда он надет; заряд пуст — мерить нечем. */
data class Worn(
    val address: String,
    val name: String,
    val place: Place? = null,
    val battery: Int? = null,
    val alive: Boolean = false,
    /** Состояние из объявления, как есть: `firmware/src/link.c`. */
    val told: Int = 0,
    val trouble: String? = null,
    /** Воткнут в USB: только такому можно менять прошивку. */
    val plugged: Boolean = false,
    val note: String? = null,
)

data class TurnRow(val left: Boolean, val side: String, val seconds: Float, val knee: Int?)

data class Report(val say: String, val rows: List<String>, val slope: Slope? = null)

/** Проверка датчика: что просим сделать и сколько осталось, а под конец — что в порядке и что нет. */
data class Check(
    val name: String,
    val ask: String,
    val left: String = "",
    val well: Boolean? = null,
    val rows: List<Pair<Boolean, String>> = emptyList(),
    /** Замеры одной строкой — прислать тому, кто чинит. */
    val numbers: String = "",
)

/** Наклоны вперёд, °; не видно — `null`. */
data class Figure(val shank: Float?, val thigh: Float?, val back: Float?)

/** Всё, что видно на экране. */
data class State(
    val sport: Sport = Sport.Board,
    val leftFront: Boolean = true,
    val pocket: Pocket = Pocket.Chest,
    val drill: Drill = Drill.All,
    /** Писать путь: для карты спуска. */
    val mapped: Boolean = false,
    val trip: Trip? = null,
    val stage: Stage = Stage.Idle,
    val example: Boolean = false,
    val worn: List<Worn> = emptyList(),
    val searching: Boolean = false,
    val turns: List<TurnRow> = emptyList(),
    val reps: Int = 0,
    val figure: Figure = Figure(null, null, null),
    val said: String = "",
    val report: Report? = null,
    /** Чей это итог, если спуск выбрали сами: в списке или в журнале. */
    val looked: Descent? = null,
    val day: Day,
    /** Журнал: дни катания, свежий — первым. */
    val journal: List<Day> = emptyList(),
    /** Журнал слушает прежние записи: которую и сколько их. */
    val gathering: Pair<Int, Int>? = null,
    val check: Check? = null,
    val trouble: String? = null,
    /** Файлы последней записи, по частям. */
    val record: List<String> = emptyList(),
    /** Все записи в телефоне; имя начинается со дня. */
    val records: List<String> = emptyList(),
    /** Своя доска на снимке; не снимали — пусто. */
    val board: BoardPhoto? = null,
    /** Куда давил, десять раз в секунду, последние минуты: рисуется поверх доски. */
    val presses: List<Press> = emptyList(),
) {
    /** Надетые датчики: на каком месте какой. */
    val sensors: Map<Place, Worn>
        get() = buildMap { worn.forEach { one -> one.place?.let { put(it, one) } } }

    /** Кого из них пока не слышно; в примере датчики — из записи. */
    val absent: Set<Place>
        get() = if (example) emptySet() else sensors.filterValues { !it.alive }.keys

    /** Какая часть тела — телефон: приседают с ним в кармане штанов, и это бедро; повороты видны и по тазу. */
    val phone: Place?
        get() = when {
            pocket == Pocket.Hands -> null
            sport == Sport.Squat -> Place.RightThigh
            pocket == Pocket.Hip -> Place.Pelvis
            else -> Place.Chest
        }
}
