package io.github.krikz.sensorio

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import android.util.Log
import java.io.IOException
import java.security.MessageDigest
import java.util.Locale

/**
 * Голос в наушнике. Подсказки записаны заранее, `assets/voice`, — слышно и без сети; остальное, итог спуска с числами,
 * читает голос системы. Музыка на это время становится тише, а не замолкает.
 */
class Voice(private val context: Context) {
    private val main = Handler(Looper.getMainLooper())
    private val audio = context.getSystemService(AudioManager::class.java)
    private val waiting = ArrayDeque<String>()
    private var speaking = false
    private var player: MediaPlayer? = null
    private var bell: MediaPlayer? = null
    private var systemReady = false

    /** Когда приложение звучало само, мс от включения телефона. Голос системы не в счёт: там звучит не оно. */
    @Volatile
    var soundedMs = 0L
        private set

    private val manner = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_ASSISTANCE_NAVIGATION_GUIDANCE)
        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
        .build()
    private val quieter = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_MAY_DUCK)
        .setAudioAttributes(manner)
        .build()

    private val system: TextToSpeech = TextToSpeech(context) { status -> main.post { settle(status) } }

    private fun settle(status: Int) {
        systemReady = status == TextToSpeech.SUCCESS &&
            system.setLanguage(Locale("ru", "RU")) >= TextToSpeech.LANG_AVAILABLE
        system.setAudioAttributes(manner)
        system.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            override fun onStart(id: String?) = Unit
            override fun onDone(id: String?) = after()
            @Deprecated("Старый вид того же")
            override fun onError(id: String?) = after()
            override fun onError(id: String?, code: Int) = after()
        })
    }

    /** Сказать; говорит уже — следом. Очередь длиннее двух — старое уже не к месту. */
    fun say(words: String) {
        main.post {
            while (waiting.size >= 2) waiting.removeFirst()
            waiting.addLast(words)
            if (!speaking) next()
        }
    }

    /** Прозвучать так, чтобы никто не услышал. Зачем — [Hush]. */
    fun hush() = aside("hush.ogg")

    /** «Дзынь» — вышло. */
    fun ding() = aside("ding.ogg")

    /** Мимо очереди слов и не трогая музыку. Считается сразу: пока главная нить занята, за звуком успевали прийти ещё по пять раз. */
    private fun aside(name: String) {
        Log.i("sensorio", "звук: $name")
        soundedMs = SystemClock.elapsedRealtime()
        main.post {
            bell?.release()
            bell = sound(name) {}
        }
    }

    private fun after() {
        main.post { next() }
    }

    private fun next() {
        val words = waiting.removeFirstOrNull()
        if (words == null) {
            finish()
            return
        }
        if (!speaking) audio.requestAudioFocus(quieter)
        speaking = true
        if (!recorded(words) && !(systemReady && read(words))) next()
    }

    private fun finish() {
        if (speaking) audio.abandonAudioFocusRequest(quieter)
        speaking = false
    }

    private fun recorded(words: String): Boolean {
        player?.release()
        player = sound("voice/${file(words)}", ::after)
        return player != null
    }

    /** Запись начала звучать; нет такой — `null`. */
    private fun sound(name: String, over: () -> Unit): MediaPlayer? = try {
        context.assets.openFd(name).use { sound ->
            MediaPlayer().apply {
                setAudioAttributes(manner)
                setDataSource(sound.fileDescriptor, sound.startOffset, sound.length)
                setOnCompletionListener { over() }
                setOnErrorListener { _, _, _ ->
                    over()
                    true
                }
                prepare()
                start()
                soundedMs = SystemClock.elapsedRealtime()
            }
        }
    } catch (_: IOException) {
        null
    }

    private fun read(words: String): Boolean =
        system.speak(words, TextToSpeech.QUEUE_FLUSH, null, words.hashCode().toString()) == TextToSpeech.SUCCESS

    companion object {
        /** Имя записи — по словам: так же его считает `app/tools/voice.py`. */
        fun file(words: String): String {
            val hash = MessageDigest.getInstance("SHA-1").digest(words.toByteArray())
            return hash.take(8).joinToString("") { "%02x".format(it) } + ".ogg"
        }
    }
}
