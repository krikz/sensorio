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
}

/** Где лежит телефон. */
enum class Pocket(val title: String, val place: Place?) {
    Chest("на груди", Place.Chest), Hip("в штанах", Place.Pelvis), Hands("не в кармане", null)
}

enum class Stage { Idle, Fitting, Going }

/** Датчик, которого услышали: `place` пусто — ещё не сказали, куда он надет; заряд пуст — мерить нечем. */
data class Worn(
    val address: String,
    val name: String,
    val place: Place? = null,
    val battery: Int? = null,
    val alive: Boolean = false,
    val trouble: String? = null,
)

data class TurnRow(val left: Boolean, val side: String, val seconds: Float, val knee: Int?)

data class Report(val say: String, val rows: List<String>)

/** Наклоны вперёд, °; не видно — `null`. */
data class Figure(val shank: Float?, val thigh: Float?, val back: Float?)

/** Всё, что видно на экране. */
data class State(
    val sport: Sport = Sport.Board,
    val leftFront: Boolean = true,
    val pocket: Pocket = Pocket.Chest,
    val stage: Stage = Stage.Idle,
    val example: Boolean = false,
    val worn: List<Worn> = emptyList(),
    val searching: Boolean = false,
    val turns: List<TurnRow> = emptyList(),
    val reps: Int = 0,
    val figure: Figure = Figure(null, null, null),
    val said: String = "",
    val report: Report? = null,
    val trouble: String? = null,
    val record: String? = null,
)
