package io.github.krikz.sensorio

import android.Manifest
import android.content.Intent
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts.RequestMultiplePermissions
import androidx.activity.result.contract.ActivityResultContracts.TakePicture
import androidx.compose.runtime.getValue
import androidx.core.content.FileProvider
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.io.File

class MainActivity : ComponentActivity() {
    private val askRadio = registerForActivityResult(RequestMultiplePermissions()) { given ->
        if (given.values.all { it }) trainer().search(true)
    }
    private val askPlace = registerForActivityResult(RequestMultiplePermissions()) { given ->
        trainer().mapped(true, given[Manifest.permission.ACCESS_FINE_LOCATION] == true)
    }
    private val snap = registerForActivityResult(TakePicture()) { taken -> if (taken) trainer().photographed() }
    private var then: (() -> Unit)? = null
    private val askNotice = registerForActivityResult(RequestMultiplePermissions()) { then?.invoke() } // и без неё можно

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        val trainer = trainer()
        if (state == null && intent.getBooleanExtra("example", false)) trainer.example()
        setContent {
            val now by trainer.state.collectAsStateWithLifecycle()
            val news by updater().state.collectAsStateWithLifecycle()
            Screen(
                now,
                news,
                Hands(
                    sport = trainer::sport,
                    front = trainer::front,
                    pocket = trainer::pocket,
                    drill = { one ->
                        trainer.drill(one)
                        if (one.path && !trainer.state.value.mapped) askPlace.launch(PLACE)
                    },
                    mapped = { on -> if (on) askPlace.launch(PLACE) else trainer.mapped(false, true) },
                    look = trainer::look,
                    wear = trainer::wear,
                    update = trainer::update,
                    check = trainer::check,
                    checked = trainer::checked,
                    tell = ::tell,
                    search = { on -> if (on) askRadio.launch(radioRights()) else trainer.search(false) },
                    fit = { noticed(trainer::fit) },
                    go = { noticed(trainer::go) },
                    stop = trainer::stop,
                    example = trainer::example,
                    share = ::share,
                    renew = updater()::fetch,
                    photograph = { snap.launch(FileProvider.getUriForFile(this, "$packageName.records", trainer.boardFile())) },
                    marked = trainer::marked,
                ),
            )
        }
    }

    override fun onStart() {
        super.onStart()
        // посреди дороги не отвлекаем; `pretend` - для проверки: прикинуться старой версией
        val code = intent.getIntExtra("pretend", BuildConfig.VERSION_CODE)
        if (trainer().state.value.stage == Stage.Idle) updater().look(code)
    }

    private fun updater() = (application as App).updater

    override fun onStop() {
        trainer().search(false)
        super.onStop()
    }

    private fun radioRights() = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        arrayOf(Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT)
    } else {
        arrayOf(Manifest.permission.ACCESS_FINE_LOCATION)
    }

    private companion object {
        /** Точное место без приблизительного Андроид и не спросит. */
        val PLACE = arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION)
    }

    /** С уведомлением: в нём кнопка «стоп», когда телефон заперт. */
    private fun noticed(act: () -> Unit) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            act()
        } else {
            then = act
            askNotice.launch(arrayOf(Manifest.permission.POST_NOTIFICATIONS))
        }
    }

    /** Послать слова: замеры датчика — тому, кто чинит. */
    private fun tell(words: String) {
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, words)
        startActivity(Intent.createChooser(send, null))
    }

    private fun share(names: List<String>) {
        val links = names.map { FileProvider.getUriForFile(this, "$packageName.records", File(Recorder.folder(this), it)) }
        val send = if (links.size == 1) {
            Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, links.single())
        } else {
            Intent(Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(links))
        }
        send.setType("application/gzip").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        startActivity(Intent.createChooser(send, getString(R.string.share_record)))
    }
}
