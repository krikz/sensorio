package io.github.krikz.sensorio

import android.content.Context
import android.os.Handler
import android.os.HandlerThread
import android.os.Process
import android.os.SystemClock
import java.io.BufferedReader
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import org.json.JSONObject

/**
 * Тренировка целиком: датчики — в ядро, события ядра — в голос и на экран. Ядро живёт в своей нити, всё остальное
 * просит её через [work].
 */
class Trainer(private val context: Context) {
    private val thread = HandlerThread("ядро", Process.THREAD_PRIORITY_AUDIO).apply { start() }
    private val work = Handler(thread.looper)
    private val saved = context.getSharedPreferences("trainer", Context.MODE_PRIVATE)
    private val screen = MutableStateFlow(remembered())
    val state: StateFlow<State> = screen.asStateFlow()

    private val voice = Voice(context)
    private val pocket = PocketSensor(context, work, ::pocketMoved)
    private val radio = Radio(context, work, ::found, ::changed, ::packet)
    private var core = 0L
    private var record: Recorder? = null
    private var example: BufferedReader? = null

    // ------------------------------------------------------------------ что просит экран

    fun sport(sport: Sport) = choose { it.copy(sport = sport) }

    fun front(left: Boolean) = choose { it.copy(leftFront = left) }

    fun pocket(pocket: Pocket) = choose { it.copy(pocket = pocket) }

    /** Датчик с этим адресом надет сюда; пусто — ни на кого. */
    fun wear(address: String, place: Place?) = choose { old ->
        old.copy(worn = old.worn.map { one ->
            when {
                one.address == address -> one.copy(place = place)
                place != null && one.place == place -> one.copy(place = null)
                else -> one
            }
        })
    }

    fun search(on: Boolean) {
        work.post {
            val works = radio.search(on)
            screen.update { it.copy(searching = on && works, trouble = if (works) null else "Включи Bluetooth.") }
        }
    }

    /** Примерить датчики: постоять и трижды присесть. */
    fun fit() = begin(Stage.Fitting, "Встань прямо и постой спокойно.")

    fun go() = if (screen.value.sport == Sport.Squat) {
        begin(Stage.Going, "Положи телефон в карман штанов и встань прямо.")
    } else {
        begin(Stage.Going, "Поехали.")
    }

    /** Показать на примере: записанная поездка с шестью датчиками. */
    fun example() {
        work.post {
            if (core != 0L) return@post
            open(Stage.Going, Sport.Board, true)
            example = Recorder.open(context.assets.open("example.rec")).also { it.readLine() }
            screen.update { it.copy(example = true) }
            work.post(play)
        }
    }

    fun stop() {
        work.post {
            if (core == 0L) return@post
            Core.sumUp(core)?.let(::event)
            close()
            PocketService.stop(context)
        }
    }

    // ------------------------------------------------------------------ начало и конец

    private fun remembered() = State(
        sport = Sport.entries[saved.getInt("sport", 0)],
        leftFront = saved.getBoolean("leftFront", true),
        pocket = Pocket.entries[saved.getInt("pocket", 0)],
        worn = saved.getStringSet("worn", emptySet()).orEmpty().mapNotNull { row ->
            val (address, name, place) = row.split("|").takeIf { it.size == 3 } ?: return@mapNotNull null
            Worn(address, name, place.toIntOrNull()?.let(Place.entries::getOrNull))
        },
    )

    private fun choose(change: (State) -> State) {
        screen.update(change)
        val now = screen.value
        saved.edit()
            .putInt("sport", now.sport.ordinal)
            .putBoolean("leftFront", now.leftFront)
            .putInt("pocket", now.pocket.ordinal)
            .putStringSet("worn", now.worn.map { "${it.address}|${it.name}|${it.place?.ordinal ?: ""}" }.toSet())
            .apply()
    }

    private fun begin(stage: Stage, words: String) {
        work.post {
            if (core != 0L) return@post
            val now = screen.value
            val worn = now.worn.filter { it.place != null }
            val listens = now.phone != null && pocket.listen()
            if (!listens && worn.isEmpty()) {
                screen.update { it.copy(trouble = "Слушать некого: положи телефон в карман или надень датчики.") }
                return@post
            }
            open(stage, now.sport, now.leftFront)
            record = Recorder(context, "${now.sport}, ${if (now.leftFront) "левая" else "правая"} впереди, ${BuildConfig.VERSION_NAME}")
            record?.pressed(nowUs(), stage.name)
            if (!radio.want(worn.map { it.address })) screen.update { it.copy(trouble = "Включи Bluetooth: датчиков не слышно.") }
            PocketService.start(context)
            voice.say(words)
            work.postDelayed(step, STEP_MS)
        }
    }

    private fun open(stage: Stage, sport: Sport, leftFront: Boolean) {
        core = Core.create(sport.ordinal, leftFront)
        mounts()?.let { Core.wear(core, it) }
        Core.stage(core, if (stage == Stage.Fitting) 1 else 2)
        screen.update {
            it.copy(stage = stage, turns = emptyList(), reps = 0, said = "", report = null, trouble = null, record = null)
        }
    }

    private fun close() {
        work.removeCallbacks(step)
        work.removeCallbacksAndMessages(play)
        pocket.rest()
        radio.dropAll()
        example?.close()
        example = null
        record?.close()
        val file = record?.file?.name
        record = null
        Core.free(core)
        core = 0L
        screen.update { old ->
            old.copy(stage = Stage.Idle, example = false, record = file, worn = old.worn.map { it.copy(alive = false) })
        }
    }

    private fun mounts(): FloatArray? = saved.getString("mounts", null)
        ?.split(" ")?.map { it.toFloatOrNull() ?: Float.NaN }?.toFloatArray()

    // ------------------------------------------------------------------ датчики

    private fun nowUs() = SystemClock.elapsedRealtimeNanos() / 1000

    private fun pocketMoved(atUs: Long, gyro: FloatArray, accel: FloatArray) {
        val place = screen.value.phone
        if (core == 0L || place == null) return
        Core.moved(core, place.ordinal, atUs, gyro[0], gyro[1], gyro[2], accel[0], accel[1], accel[2])
        record?.sample(atUs, place, gyro, accel)
    }

    private fun found(address: String, name: String, battery: Int?, trouble: String?) {
        if (screen.value.worn.none { it.address == address }) choose { it.copy(worn = it.worn + Worn(address, name)) }
        screen.update { old ->
            old.copy(worn = old.worn.map { if (it.address == address) it.copy(battery = battery, trouble = trouble) else it })
        }
    }

    private fun changed(address: String, alive: Boolean) = screen.update { old ->
        old.copy(worn = old.worn.map { if (it.address == address) it.copy(alive = alive) else it })
    }

    private fun packet(address: String, bytes: ByteArray, atUs: Long) {
        val place = screen.value.worn.find { it.address == address }?.place
        if (core == 0L || place == null) return
        val told = Core.packet(core, place.ordinal, bytes, atUs)
        record?.packet(atUs, place, bytes)
        val millivolts = told and 0xFFFF
        if (told < 0 || millivolts == 0) return // ноль — мерить нечем
        val battery = ((millivolts - EMPTY_MV) * 100 / (FULL_MV - EMPTY_MV)).coerceIn(0, 100) / 5 * 5
        if (screen.value.worn.any { it.address == address && it.battery != battery }) {
            screen.update { old -> old.copy(worn = old.worn.map { if (it.address == address) it.copy(battery = battery) else it }) }
        }
    }

    // ------------------------------------------------------------------ ядро

    private val step = object : Runnable {
        override fun run() {
            if (core == 0L) return
            advance(nowUs())
            work.postDelayed(this, STEP_MS)
        }
    }

    private fun advance(atUs: Long) {
        Core.run(core, atUs)?.lines()?.forEach { line ->
            record?.event(atUs, line)
            event(line)
        }
        Core.drawn(core)?.let { seen ->
            fun one(at: Int) = seen[at].takeUnless { it.isNaN() }
            val figure = Figure(one(0) ?: one(1), one(2) ?: one(3), one(5) ?: one(4))
            screen.update { it.copy(figure = figure) }
        }
    }

    /** Пример: строки записи — в своё время. */
    private val play = object : Runnable {
        private var beganUs = 0L

        override fun run() {
            val rows = example ?: return
            beganUs = nowUs()
            generateSequence { rows.readLine() }.forEach { line ->
                val (kind, time, rest) = line.split(",", limit = 3)
                work.postAtTime({ take(kind, beganUs + time.toLong(), rest) }, this, dueMs(time.toLong()))
            }
        }

        private fun dueMs(afterUs: Long) = SystemClock.uptimeMillis() + afterUs / 1000 - (nowUs() - beganUs) / 1000

        private fun take(kind: String, atUs: Long, rest: String) {
            if (core == 0L || example == null) return
            when (kind) {
                "P" -> {
                    val (place, hex) = rest.split(",")
                    Core.packet(core, place.toInt(), Recorder.bytes(hex), atUs)
                    advance(atUs)
                }
                "C" -> when (rest) {
                    "fit" -> {
                        Core.stage(core, 1)
                        voice.say("Встань прямо и постой спокойно.")
                        screen.update { it.copy(stage = Stage.Fitting) }
                    }
                    "go" -> {
                        Core.stage(core, 2)
                        screen.update { it.copy(stage = Stage.Going) }
                    }
                    "stop" -> stop()
                }
            }
        }
    }

    private fun event(line: String) {
        val told = JSONObject(line)
        when (told.getString("is")) {
            "say" -> speak(told.getString("say"))
            "turn" -> {
                val marks = told.getJSONObject("marks")
                val row = TurnRow(
                    told.getBoolean("left"),
                    told.getString("side"),
                    told.getDouble("seconds").toFloat(),
                    if (marks.isNull("knee")) null else marks.getInt("knee"),
                )
                screen.update { it.copy(turns = (it.turns + row).takeLast(12)) }
            }
            "rep" -> {
                screen.update { it.copy(reps = told.getInt("count")) }
                voice.say(told.getString("say"))
            }
            "run" -> {
                val rows = told.getJSONArray("rows")
                val report = Report(told.getString("say"), List(rows.length()) { rows.getString(it) })
                screen.update { it.copy(report = report, turns = emptyList()) }
                voice.say(report.say)
            }
            "misfit" -> screen.update { it.copy(trouble = told.getString("why")) }
            "fitted" -> {
                if (example == null) {
                    saved.edit().putString("mounts", Core.mounts(core)?.joinToString(" ")).apply()
                    work.post { stop() }
                }
                screen.update { it.copy(trouble = null) }
            }
            "gone" -> speak("Датчик пропал.")
            "back" -> speak("Датчик снова тут.")
        }
    }

    private fun speak(words: String) {
        screen.update { it.copy(said = words) }
        voice.say(words)
    }

    private companion object {
        const val STEP_MS = 100L
        const val EMPTY_MV = 3400
        const val FULL_MV = 4150
    }
}
