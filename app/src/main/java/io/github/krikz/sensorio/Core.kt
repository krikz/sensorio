package io.github.krikz.sensorio

/** Ядро на Rust, `core/phone`. Замка внутри нет: звать из одной нити. */
internal object Core {
    init {
        System.loadLibrary("sensorio")
    }

    /** Новое ядро; вернёт ручку, по которой его звать. */
    @JvmStatic external fun create(sport: Int, leftFront: Boolean): Long

    @JvmStatic external fun free(core: Long)

    /** Пакет датчика: заряд, % (255 — мерить нечем), а выше восьмого бита — состояние; не разобрался — -1. */
    @JvmStatic external fun packet(core: Long, place: Int, bytes: ByteArray, arrivedUs: Long): Int

    /** Отсчёт самого телефона: гироскоп, рад/с, и акселерометр, м/с². */
    @JvmStatic
    external fun moved(
        core: Long, place: Int, atUs: Long, gx: Float, gy: Float, gz: Float, ax: Float, ay: Float, az: Float,
    )

    /** Давление воздуха по барометру телефона, гПа: повороты считаются, только пока человек едет вниз. */
    @JvmStatic external fun pressed(core: Long, atUs: Long, hpa: Float)

    /**
     * Место со спутников: высота и насколько ей верить, м, и скорость, м/с; чего телефон не знает — NaN. По ним видно, что человек едет, и там,
     * где снег мягкий и почти не трясёт.
     */
    @JvmStatic external fun placed(core: Long, atUs: Long, metres: Float, closeM: Float, speed: Float)

    /** Что оттачивать — по порядку [Drill]: тренер просит только об этом, и у каждой дуги видно, вышло ли, `good`. */
    @JvmStatic external fun drill(core: Long, number: Int)

    /** Примерить датчики; надетые — битами по порядку [Place]. Ядро дождётся всех и скажет, что делать. */
    @JvmStatic external fun fit(core: Long, worn: Int)

    /** Поехали с этими датчиками; о том, кто не откликнется, ядро скажет. */
    @JvmStatic external fun go(core: Long, worn: Int)

    /** События с прошлого раза, по строке JSON на каждое. */
    @JvmStatic external fun run(core: Long, nowUs: Long): String?

    /** Итог спуска, который не кончился сам, — по строке на событие, как в [run]. */
    @JvmStatic external fun sumUp(core: Long): String?

    /** Сколько спусков сегодня уже кончилось: нынешний — ещё на один больше. */
    @JvmStatic external fun already(core: Long, descents: Int)

    /** Что вышло в прошлом спуске — `kept` из его события: ядро скажет, стало ли лучше, даже если между ними нажимали «Стоп». */
    @JvmStatic external fun before(core: Long, kept: IntArray)

    /** Голень, бедро — левые и правые, таз, грудь: наклоны вперёд, °; поворот тела, °/с. Не видно — NaN. */
    @JvmStatic external fun drawn(core: Long): FloatArray?

    /** Куда человек давит на доску, от центра стойки, м: к пяткам и к носу. Не знаем — NaN. */
    @JvmStatic external fun balance(core: Long): FloatArray?

    /** Как сидят датчики: сохранить и вернуть. */
    @JvmStatic external fun mounts(core: Long): FloatArray?

    @JvmStatic external fun wear(core: Long, saved: FloatArray)

    // проверка одного датчика: своя ручка, те же правила

    /** Проверить датчик; [state] — что он сказал о себе в объявлении. */
    @JvmStatic external fun checkNew(state: Int, nowUs: Long): Long

    @JvmStatic external fun checkFree(check: Long)

    /** Пакет: поза или, если [raw], сырые отсчёты. */
    @JvmStatic external fun checkPacket(check: Long, raw: Boolean, bytes: ByteArray, arrivedUs: Long)

    /** Как громко телефон слышит датчик, дБм. */
    @JvmStatic external fun checkSignal(check: Long, dbm: Int)

    /** Что сказать человеку и сделать телефону, по строке JSON. */
    @JvmStatic external fun checkRun(check: Long, nowUs: Long): String?
}
