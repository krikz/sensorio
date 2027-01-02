package io.github.krikz.sensorio

import android.content.Context
import android.location.Location
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.Process
import android.os.SystemClock
import java.io.BufferedReader
import java.io.File
import java.time.LocalDate
import kotlin.concurrent.thread
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import org.json.JSONArray
import org.json.JSONObject

/**
 * Тренировка целиком: датчики — в ядро, события ядра — в голос и на экран. Ядро живёт в своей нити, всё остальное
 * просит её через [work].
 */
class Trainer(private val context: Context) {
    private val thread = HandlerThread("ядро", Process.THREAD_PRIORITY_AUDIO).apply { start() }
    private val work = Handler(thread.looper)
    private val saved = context.getSharedPreferences("trainer", Context.MODE_PRIVATE)
    private val journal = Journal(File(context.filesDir, "journal.txt"))
    private val screen = MutableStateFlow(remembered())
    val state: StateFlow<State> = screen.asStateFlow()

    private val voice = Voice(context)
    private val pocket = PocketSensor(context, work, ::pocketMoved, ::pocketPressed)
    private val radio = Radio(context, work, ::found, ::silent, ::packet)
    private val way = Wayfinder(context, work) { atUs, spot, trip ->
        placed(atUs, spot)
        record?.spot(atUs, spot)
        screen.update { it.copy(trip = trip) }
    }
    /** Путь за день — и тот, что сейчас пишется: у примера он свой. */
    private val track = Track()
    private var drawn = track
    private var core = 0L
    private var check = 0L
    private var record: Recorder? = null
    private var show: Show? = null
    private var chargedUs = 0L
    private var example: BufferedReader? = null

    /** Кто надет — битами по порядку мест. */
    private var worn = 0

    /** Нажали «Поехали», а посадки на сегодня нет: сперва примерка, потом сами едем дальше. */
    private var thenGo = false

    init {
        gather()
    }

    // ------------------------------------------------------------------ что просит экран

    fun sport(sport: Sport) = choose { it.copy(sport = sport) }

    fun front(left: Boolean) = choose { it.copy(leftFront = left) }

    fun pocket(pocket: Pocket) = choose { it.copy(pocket = pocket) }

    /** Писать ли путь; места не разрешили — и карты не будет. */
    fun mapped(on: Boolean, allowed: Boolean) {
        choose { it.copy(mapped = on && allowed) }
        screen.update { it.copy(trouble = if (on && !allowed) "Без места карты не будет: разреши его в настройках." else null) }
    }

    /** Показать спуск ещё раз. Путь сегодняшнего помним, пока приложение живо, а прежние лежат в записях. */
    fun look(one: Descent) {
        work.post {
            fun us(ms: Long) = nowUs() - (System.currentTimeMillis() - ms) * 1000
            val slope = track.between(us(one.fromMs), us(one.toMs))
            if (slope != null) {
                looked(one, slope)
                return@post
            }
            screen.update { it.copy(trouble = null, looked = one, report = Report("Ищу путь в записях…", emptyList())) }
            quietly {
                // спуск мог начаться в одной записи и кончиться в следующей
                val tapes = Tape.all(Recorder.folder(context)).filter { it.beganMs < one.toMs }.takeLast(2)
                val found = tapes.mapNotNull { it.slope(one.fromMs, one.toMs) }.maxByOrNull { it.metres }
                work.post { if (screen.value.looked == one) looked(one, found) }
            }
        }
    }

    private fun looked(one: Descent, slope: Slope?) {
        val number = journal.days.firstNotNullOfOrNull { day -> (day.descents.indexOf(one) + 1).takeIf { it > 0 } } ?: 0
        val turns = counted(one.turns, "поворот", "поворота", "поворотов")
        val down = slope?.run { ", ${drop.toInt()} м вниз" } ?: ". Путь не записан"
        screen.update { it.copy(trouble = null, looked = one, report = Report("$number-й спуск: $turns$down", emptyList(), slope)) }
    }

    fun drill(one: Drill) {
        choose { it.copy(drill = one) }
        if (one != Drill.All) voice.ding() // пусть знает, чего ждать
    }

    /** Попросить ли показать повороты: один раз, с ближайшего «Поехали». */
    fun show(on: Boolean) = screen.update { it.copy(show = on) }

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

    /** Сменить прошивку: датчик станет на компьютере диском, а файл на него бросит человек. */
    fun update(address: String) {
        work.post {
            about(address) { it.copy(note = "Зову загрузчик…") }
            radio.update(address) { well -> about(address) { it.copy(note = if (well) DISK else NOT_PLUGGED) } }
        }
    }

    /** Проверить датчик: из-под паяльника он или упал — цел ли. */
    fun check(address: String) {
        work.post {
            val one = screen.value.worn.find { it.address == address }
            if (core != 0L || one == null || screen.value.check != null) return@post
            screen.update { it.copy(check = Check(one.name, "Пошевели его, чтобы проснулся."), trouble = null) }
            radio.examine(address, Checkup(one.told))
        }
    }

    /** Хватит проверять, или уже прочли, чем кончилось. */
    fun checked() {
        work.post {
            endCheck()
            screen.update { it.copy(check = null) }
        }
    }

    /** Примерить датчики: постоять и трижды присесть. */
    fun fit() = begin(Stage.Fitting)

    /** Поехали. */
    fun go() = begin(Stage.Going)

    /** Показать на примере: записанная поездка с шестью датчиками. */
    fun example() {
        work.post {
            if (core != 0L || check != 0L) return@post
            drawn = Track()
            open(Sport.Board, true)
            example = Recorder.open(context.assets.open("example.rec")).also { it.readLine() }
            screen.update { it.copy(example = true, stage = Stage.Fitting) }
            work.post(play)
        }
    }

    fun stop() {
        work.post {
            if (core == 0L) return@post
            Core.sumUp(core)?.lines()?.forEach { event(it, stopped = true) }
            close()
            PocketService.stop(context)
        }
    }

    // ------------------------------------------------------------------ начало и конец

    /** То, что подождёт: своей нитью и никому не мешая. */
    private fun quietly(act: () -> Unit) = thread(isDaemon = true, name = "журнал", priority = Thread.MIN_PRIORITY, block = act)

    /**
     * Записи, о которых журнал ещё не знает, прослушать потихоньку: те, что были до него, и те, посреди которых телефон погас. День — весь заново: спуск мог
     * начаться в одной записи и кончиться в следующей.
     */
    private fun gather() {
        val known = saved.getStringSet("heard", null).orEmpty()
        val tapes = Tape.all(Recorder.folder(context))
        val dates = tapes.filter { it.stamp !in known }.map { it.date }.toSet()
        val fresh = tapes.filter { it.date in dates }
        if (fresh.isEmpty()) return
        quietly {
            fresh.forEachIndexed { at, tape ->
                screen.update { it.copy(gathering = at + 1 to fresh.size) }
                val heard = tape.heard()
                work.post {
                    if (heard != null) keep(journal.of(tape.date).relearned(heard))
                    told(tape.stamp)
                }
            }
            screen.update { it.copy(gathering = null) }
        }
    }

    /** Об этой записи журнал уже знает. */
    private fun told(stamp: String) {
        val there = Tape.all(Recorder.folder(context)).map { it.stamp }.toSet()
        saved.edit().putStringSet("heard", saved.getStringSet("heard", null).orEmpty().intersect(there) + stamp).apply()
    }

    private fun keep(day: Day) {
        journal.keep(day)
        screen.update { it.copy(day = journal.of(LocalDate.now()), journal = journal.days) }
    }

    private fun remembered(): State {
        // прежние версии помнили один день и не в журнале
        Day.parse(saved.getString("day", null))?.let { if (journal.of(it.date).descents.isEmpty()) journal.keep(it) }
        saved.edit().remove("day").apply()
        return chosen().copy(day = journal.of(LocalDate.now()), journal = journal.days)
    }

    private fun chosen() = State(
        sport = Sport.entries[saved.getInt("sport", 0)],
        leftFront = saved.getBoolean("leftFront", true),
        pocket = Pocket.entries[saved.getInt("pocket", 0)],
        // прежний «Урок» — это «пятки»
        drill = Drill.entries[saved.getInt("drill", if (saved.getBoolean("lesson", false)) Drill.Heels.ordinal else 0)],
        mapped = saved.getBoolean("mapped", false),
        worn = saved.getStringSet("worn", emptySet()).orEmpty().mapNotNull { row ->
            val (address, name, place) = row.split("|").takeIf { it.size == 3 } ?: return@mapNotNull null
            Worn(address, name, place.toIntOrNull()?.let(Place.entries::getOrNull))
        },
        record = Recorder.last(context),
        records = Recorder.all(context),
        day = Day(LocalDate.now()),
    )

    private fun choose(change: (State) -> State) {
        screen.update(change)
        val now = screen.value
        saved.edit()
            .putInt("sport", now.sport.ordinal)
            .putBoolean("leftFront", now.leftFront)
            .putInt("pocket", now.pocket.ordinal)
            .putInt("drill", now.drill.ordinal)
            .putBoolean("mapped", now.mapped)
            .putStringSet("worn", now.worn.map { "${it.address}|${it.name}|${it.place?.ordinal ?: ""}" }.toSet())
            .apply()
    }

    private fun begin(asked: Stage) {
        work.post {
            if (core != 0L || check != 0L) return@post
            val now = screen.value
            val sensors = now.sensors
            val listens = now.phone != null && pocket.listen()
            if (!listens && sensors.isEmpty()) {
                screen.update { it.copy(trouble = "Слушать некого: положи телефон в карман или надень датчики.") }
                return@post
            }
            drawn = track
            open(now.sport, now.leftFront)
            val stance = if (now.leftFront) "левая" else "правая"
            record = Recorder(context, "${now.sport}, $stance впереди, ${BuildConfig.VERSION_NAME}, ${Build.MODEL}")
            if (!radio.want(sensors.values.map { it.address })) {
                screen.update { it.copy(trouble = "Включи Bluetooth: датчиков не слышно.") }
            }
            PocketService.start(context)
            if (now.mapped && now.sport != Sport.Squat) way.listen()
            chargedUs = 0L
            worn = sensors.keys.fold(0) { bits, place -> bits or (1 shl place.ordinal) }
            val known = mounts(sensors)
            thenGo = asked == Stage.Going
            if (thenGo && known != null) {
                Core.wear(core, known)
                ride()
            } else {
                start(Stage.Fitting)
            }
            work.postDelayed(step, STEP_MS)
        }
    }

    private fun open(sport: Sport, leftFront: Boolean) {
        core = Core.create(sport.ordinal, leftFront)
        screen.update {
            it.copy(turns = emptyList(), reps = 0, said = "", report = null, looked = null, trouble = null, record = emptyList(), trip = null)
        }
    }

    /** Примерка или дорога — ядру, в запись и на экран. */
    private fun start(stage: Stage) {
        if (example == null) aim(screen.value.drill)
        if (stage == Stage.Fitting) Core.fit(core, worn) else Core.go(core, worn)
        if (example == null) {
            Core.already(core, screen.value.day.on(LocalDate.now()).done)
            past()?.let { Core.before(core, it) }
        }
        record?.began(nowUs(), "${if (stage == Stage.Fitting) "fit" else "go"} $worn")
        screen.update { it.copy(stage = stage, said = "") }
    }

    private fun ride() {
        start(Stage.Going)
        if (screen.value.sport == Sport.Squat && worn == 0) {
            voice.say("Положи телефон в карман штанов и встань прямо.")
        } else {
            voice.say("Поехали.")
            val drill = screen.value.drill
            when {
                screen.value.sport != Sport.Board -> Unit
                screen.value.show -> show = Show().also { ask(it.kind, listOf(Kind.Up.ask)) }
                drill != Drill.All -> speak(drill.ask)
            }
        }
    }

    /** Что оттачивает — ядру и в запись. */
    private fun aim(drill: Drill) {
        Core.drill(core, drill.ordinal)
        record?.drilled(nowUs(), drill)
    }

    /** Попросить показать этот вид — и отметить в записи, с какого места его примеры. Показал всё — тренер снова тренер. */
    private fun ask(kind: Kind?, words: List<String>) {
        record?.shown(nowUs(), kind)
        aim(kind?.drill ?: screen.value.drill)
        words.forEach(::speak)
        if (kind == null) {
            show = null
            screen.update { it.copy(show = false) }
        }
    }

    private fun close() {
        work.removeCallbacks(step)
        work.removeCallbacksAndMessages(play)
        pocket.rest()
        way.rest()
        radio.dropAll()
        example?.close()
        example = null
        show = null
        record?.close()
        record?.let { told(it.stamp) }
        val files = record?.files.orEmpty().map { it.name }
        record = null
        Core.free(core)
        core = 0L
        screen.update { old ->
            old.copy(
                stage = Stage.Idle,
                example = false,
                record = files,
                records = Recorder.all(context),
                worn = old.worn.map { it.copy(alive = false) },
            )
        }
    }

    /** Как эти датчики сидят: примеряли сегодня — по девять чисел на место, кого-то не примеряли — `null`. */
    private fun mounts(sensors: Map<Place, Worn>): FloatArray? {
        val known = saved.getStringSet("fitted", null).orEmpty().associate { it.substringBefore('=') to it.substringAfter('=') }
        val all = FloatArray(Place.entries.size * MOUNT) { Float.NaN }
        sensors.forEach { (place, one) ->
            val row = known[fitted(place, one)] ?: return null
            row.split(" ").forEachIndexed { at, value -> all[place.ordinal * MOUNT + at] = value.toFloat() }
        }
        return all
    }

    private fun keepMounts() {
        val all = Core.mounts(core) ?: return
        val rows = screen.value.sensors.mapNotNull { (place, one) ->
            val row = all.drop(place.ordinal * MOUNT).take(MOUNT)
            if (row.any { it.isNaN() }) null else fitted(place, one) + "=" + row.joinToString(" ")
        }
        saved.edit().putStringSet("fitted", rows.toSet()).apply()
    }

    /** Посадка — на день: вечером датчики снимают, а утром надевают иначе. */
    private fun fitted(place: Place, one: Worn) = "${LocalDate.now()} ${one.address} $place"

    // ------------------------------------------------------------------ датчики

    private fun nowUs() = SystemClock.elapsedRealtimeNanos() / 1000

    private fun pocketMoved(atUs: Long, gyro: FloatArray, accel: FloatArray) {
        val place = screen.value.phone
        if (core == 0L || place == null) return
        Core.moved(core, place.ordinal, atUs, gyro[0], gyro[1], gyro[2], accel[0], accel[1], accel[2])
        record?.sample(atUs, place, gyro, accel)
    }

    private fun pocketPressed(atUs: Long, hpa: Float) {
        if (core == 0L) return
        Core.pressed(core, atUs, hpa)
        record?.pressure(atUs, hpa)
    }

    private fun placed(atUs: Long, spot: Location) {
        if (core == 0L) return
        val high = if (spot.hasAltitude()) spot.altitude.toFloat() else Float.NaN
        val closeM = if (spot.hasVerticalAccuracy()) spot.verticalAccuracyMeters else Float.NaN
        val speed = if (spot.hasSpeed()) spot.speed else Float.NaN
        Core.placed(core, atUs, high, closeM, speed)
        drawn.passed(atUs, spot.latitude, spot.longitude, high, closeM, speed)
    }

    private fun found(address: String, name: String, battery: Int?, state: Int) {
        if (screen.value.worn.none { it.address == address }) choose { it.copy(worn = it.worn + Worn(address, name)) }
        about(address) {
            it.copy(
                battery = battery?.let(::tidy),
                told = state,
                plugged = state and PLUGGED != 0,
                trouble = if (state and NO_SENSOR != 0) "датчик движения не отвечает" else null,
                note = it.note.takeIf { note -> note != DISK }, // отозвался — значит, диском уже побыл
            )
        }
    }

    private fun silent(address: String) = about(address) { it.copy(alive = false) }

    private fun about(address: String, learned: (Worn) -> Worn) = screen.update { old ->
        old.copy(worn = old.worn.map { if (it.address == address) learned(it) else it })
    }

    private fun packet(address: String, bytes: ByteArray, atUs: Long) {
        val one = screen.value.worn.find { it.address == address }
        val place = one?.place
        if (core == 0L || place == null) return
        val told = Core.packet(core, place.ordinal, bytes, atUs)
        record?.packet(atUs, place, bytes)
        if (told < 0) return
        val battery = (told and 0xFF).takeIf { it <= 100 }?.let(::tidy) ?: one.battery
        if (!one.alive) screen.update { it.copy(trouble = null) }
        if (!one.alive || one.battery != battery) about(address) { it.copy(alive = true, battery = battery) }
    }

    // ------------------------------------------------------------------ проверка датчика

    /** Датчик на приёме: всё, что шлёт, — ядру, просьбы ядра — на экран и моторчику. [told] — состояние из объявления. */
    private inner class Checkup(private val told: Int) : Radio.Doctor {
        private val step = object : Runnable {
            override fun run() {
                if (check == 0L) return
                Core.checkRun(check, nowUs())?.lines()?.forEach(::heed)
                if (check != 0L) work.postDelayed(this, STEP_MS)
            }
        }

        override fun began() {
            check = Core.checkNew(told, nowUs())
            work.post(step)
        }

        override fun packet(raw: Boolean, bytes: ByteArray, atUs: Long) {
            if (check != 0L) Core.checkPacket(check, raw, bytes, atUs)
        }

        override fun signal(dbm: Int) {
            if (check != 0L) Core.checkSignal(check, dbm)
        }

        override fun lost() {
            val say = if (check != 0L) "Датчик пропал посреди проверки." else "Не вышло подключиться. Попробуй ещё раз."
            endCheck()
            show { it.copy(ask = say, left = "", well = false) }
        }

        private fun heed(line: String) {
            val wish = JSONObject(line)
            val say = wish.optString("say")
            when (wish.getString("is")) {
                "ask" -> show { it.copy(ask = say, left = "") }
                "left" -> show { it.copy(left = say) }
                "push" -> radio.push(wish.getInt("ms"))
                "checked" -> {
                    val rows = wish.getJSONArray("rows")
                    val told = List(rows.length()) { rows.getJSONObject(it).run { getBoolean("well") to getString("say") } }
                    endCheck()
                    show { it.copy(ask = say, left = "", well = wish.getBoolean("well"), rows = told, numbers = wish.getString("numbers")) }
                }
            }
        }

        private fun show(change: (Check) -> Check) = screen.update { it.copy(check = it.check?.let(change)) }
    }

    private fun endCheck() {
        radio.dropAll()
        Core.checkFree(check)
        check = 0L
    }

    /** До пяти процентов: напряжение дрожит, и число на экране дрожало бы с ним. */
    private fun tidy(percent: Int) = percent / 5 * 5

    // ------------------------------------------------------------------ ядро

    private val step = object : Runnable {
        override fun run() {
            if (core == 0L) return
            advance(nowUs())
            keepHearing()
            if (nowUs() - chargedUs > CHARGE_US) charge()
            work.postDelayed(this, STEP_MS)
        }
    }

    /** Заряд — в запись: видно, сколько тренировка стоит батарее. */
    private fun charge() {
        chargedUs = nowUs()
        val battery = context.getSystemService(BatteryManager::class.java)
        record?.charge(chargedUs, battery.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY))
    }

    private fun keepHearing() {
        val heardMs = pocket.heardMs ?: return
        val why = Hush.due(SystemClock.elapsedRealtime(), heardMs, voice.soundedMs) ?: return
        voice.hush()
        record?.hushed(nowUs(), why)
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
                "L" -> {
                    val told = rest.split(",").map { it.toDouble() }
                    drawn.passed(atUs, told[0], told[1], told[2].toFloat(), told[6].toFloat(), told[3].toFloat())
                }
                "C" -> {
                    val what = rest.substringBefore(' ')
                    worn = rest.substringAfter(' ', "0").toInt()
                    when (what) {
                        "fit" -> start(Stage.Fitting)
                        "go" -> start(Stage.Going)
                        "stop" -> stop()
                    }
                }
            }
        }
    }

    /** Строка ядра; [stopped] — это уже итог после «Стоп». */
    private fun event(line: String, stopped: Boolean = false) {
        val told = JSONObject(line)
        when (told.getString("is")) {
            "say" -> if (show == null) speak(told.getString("say")) // нарочно едет по-разному: не поправляем
            "turn" -> {
                val marks = told.getJSONObject("marks")
                val row = TurnRow(
                    told.getBoolean("left"),
                    told.getString("side"),
                    told.getDouble("seconds").toFloat(),
                    if (marks.isNull("knee")) null else marks.getInt("knee"),
                )
                screen.update { it.copy(turns = (it.turns + row).takeLast(12)) }
                val good = if (told.isNull("good")) null else told.getBoolean("good")
                if (show == null && good == true) voice.ding()
                show?.turned(good)?.let(::speak)
            }
            "rep" -> {
                screen.update { it.copy(reps = told.getInt("count")) }
                voice.say(told.getString("say"))
            }
            "run", "descent" -> {
                val rows = told.getJSONArray("rows")
                val slope = drawn.between(told.getLong("from_us"), told.getLong("to_us"))
                val report = Report(told.getString("say"), List(rows.length()) { rows.getString(it) }, slope)
                screen.update { it.copy(report = report, looked = null, turns = emptyList()) }
                val lifted = told.getString("is") == "descent"
                // на «Стоп» — только весь спуск, без последнего куска; показывает повороты — вместо счёта скажем, что дальше
                if (told.getBoolean("aloud") && (lifted || show == null)) voice.say(report.say)
                val asked = show
                if (asked != null && !stopped) {
                    val words = if (lifted) listOfNotNull(asked.kind?.ask) else asked.stood()
                    ask(asked.kind, words)
                }
                if (example == null) {
                    today(told, slope, stopped, if (asked == null) drilled(told) else null)
                    if (lifted && asked == null) remember(told.getJSONArray("kept"))
                }
            }
            "misfit" -> screen.update { it.copy(trouble = told.getString("why")) }
            "fitted" -> {
                val without = told.getString("without")
                screen.update { it.copy(trouble = if (without.isEmpty()) null else "Не примерены: $without.") }
                if (example == null) {
                    keepMounts()
                    work.post { if (thenGo && core != 0L) ride() else stop() }
                }
            }
            "jump" -> {
                drawn.jumped(nowUs() - Tape.LANDED_US)
                speak(told.getString("say"))
            }
            "gone", "back" -> speak(told.getString("say"))
        }
    }

    private fun drilled(told: JSONObject): Drilled? = screen.value.run { if (sport == Sport.Board) Drilled.told(told, drill) else null }

    /** Проехал отрезок или уехал на подъёмнике — в сегодняшний счёт. Нажал «Стоп» — ещё не уехал: может, поедет дальше. */
    private fun today(told: JSONObject, slope: Slope?, stopped: Boolean, drilled: Drilled?) {
        val day = screen.value.day
        val now = when {
            told.getString("is") == "run" -> {
                val piece = Descent.told(told, slope, drilled) { us -> System.currentTimeMillis() - (nowUs() - us) / 1000 }
                day.rode(piece ?: return, LocalDate.now())
            }
            !stopped -> day.lifted()
            else -> return
        }
        keep(now)
        Core.already(core, now.done)
    }

    /** Что вышло в прошлом спуске, где оттачивал то же: с ним сравнят следующий, сегодня или через неделю. */
    private fun remember(kept: JSONArray) =
        saved.edit().putString(pastKey(), List(kept.length()) { kept.getInt(it) }.joinToString(" ")).apply()

    private fun past(): IntArray? =
        saved.getString(pastKey(), null)?.split(" ")?.mapNotNull { it.toIntOrNull() }?.toIntArray()

    private fun pastKey() = screen.value.run { if (drill == Drill.All || sport != Sport.Board) "past $sport" else "past $sport $drill" }

    private fun speak(words: String) {
        screen.update { it.copy(said = words) }
        voice.say(words)
    }

    private companion object {
        /** Чисел в посадке одного датчика. */
        const val MOUNT = 9
        const val STEP_MS = 100L
        const val CHARGE_US = 300_000_000L

        // состояние из объявления датчика, firmware/src/link.c
        const val PLUGGED = 1
        const val NO_SENSOR = 128
        const val DISK = "Стал диском на компьютере: брось на него новую прошивку"
        const val NOT_PLUGGED = "Не вышло: воткни датчик в компьютер и попробуй ещё раз"
    }
}
