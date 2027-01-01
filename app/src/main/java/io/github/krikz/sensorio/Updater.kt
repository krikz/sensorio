package io.github.krikz.sensorio

import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import kotlin.concurrent.thread
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import org.json.JSONException
import org.json.JSONObject

/** Новая версия: её номер, что в ней нового и откуда качать. */
data class Fresh(val name: String, val news: String, val url: String)

/** Есть ли новая версия, сколько процентов её уже скачано и что не вышло. */
data class News(val fresh: Fresh? = null, val percent: Int? = null, val trouble: String? = null)

/**
 * Обновление из выпусков на GitHub: узнать о новой версии, скачать и открыть установку — дальше спросит сам Андроид. Выпуски
 * делает CI, `app/tools/release.py`. В интернет приложение ходит только за этим.
 */
class Updater(private val context: Context) {
    private val news = MutableStateFlow(News())
    val state: StateFlow<News> = news.asStateFlow()

    /** Спросить, нет ли версии новее `code`. Нет сети — промолчать: на горе её часто нет. */
    fun look(code: Int) {
        if (news.value.percent != null) return
        thread(isDaemon = true) {
            val fresh = try {
                newer(open(LATEST).run { inputStream.bufferedReader().use { it.readText() } }, code)
            } catch (_: IOException) {
                return@thread
            }
            news.update { it.copy(fresh = fresh) }
        }
    }

    /** Скачать и открыть установку. */
    fun fetch() {
        val fresh = news.value.fresh ?: return
        if (news.value.percent != null) return
        news.update { it.copy(percent = 0, trouble = null) }
        thread(isDaemon = true) {
            val trouble = try {
                install(download(fresh))
                null
            } catch (_: IOException) {
                "Не скачалось. Проверь интернет и нажми ещё раз."
            }
            news.update { it.copy(percent = null, trouble = trouble) }
        }
    }

    /** Скачанное раньше второй раз не качает: человек мог уйти с экрана, не дождавшись. */
    private fun download(fresh: Fresh): File {
        val folder = File(context.cacheDir, FOLDER).apply { mkdirs() }
        val file = File(folder, "sensorio-${fresh.name}.apk")
        if (file.exists()) return file
        folder.listFiles().orEmpty().forEach { it.delete() }
        val part = File(folder, "part")
        val from = open(fresh.url)
        val whole = from.contentLength
        var done = 0L
        from.inputStream.use { input ->
            part.outputStream().use { output ->
                val piece = ByteArray(1 shl 16)
                while (true) {
                    val count = input.read(piece)
                    if (count < 0) break
                    output.write(piece, 0, count)
                    done += count
                    if (whole > 0) news.update { it.copy(percent = (100 * done / whole).toInt()) }
                }
            }
        }
        if (whole > 0 && done < whole || !part.renameTo(file)) throw IOException("оборвалось")
        return file
    }

    private fun install(file: File) {
        val link = FileProvider.getUriForFile(context, "${context.packageName}.records", file)
        val show = Intent(Intent.ACTION_VIEW).setDataAndType(link, "application/vnd.android.package-archive")
        context.startActivity(show.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    private fun open(url: String) = (URL(url).openConnection() as HttpURLConnection).apply {
        connectTimeout = PATIENCE_MS
        readTimeout = PATIENCE_MS
    }

    /** Письмо выпуска: `{"code": 60, "name": "0.8.60", "news": "…", "apk": "https://…"}`. Не новее или не разобрать — `null`. */
    private fun newer(letter: String, code: Int): Fresh? = try {
        val told = JSONObject(letter)
        Fresh(told.getString("name"), told.getString("news"), told.getString("apk"))
            .takeIf { told.getInt("code") > code && it.url.startsWith(RELEASES) }
    } catch (_: JSONException) {
        null
    }

    private companion object {
        const val RELEASES = "https://github.com/krikz/sensorio/releases/"
        const val LATEST = RELEASES + "latest/download/sensorio.json"
        const val FOLDER = "updates"
        const val PATIENCE_MS = 15_000
    }
}
