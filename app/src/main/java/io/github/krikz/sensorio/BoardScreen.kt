// поворот снимка - системным ExifInterface: androidx чинит его до Андроида 7, а приложение начинается с 8-го (см. photo())
@file:SuppressLint("ExifInterface")

package io.github.krikz.sensorio

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.sp
import java.io.File
import kotlin.math.max

/** Сколько последних секунд — линией; что раньше — облаком. Ядро отдаёт десять точек в секунду. */
private const val LINE_POINTS = 150

/** Своя доска: сфотографировать, отметить — и куда давишь, поверх неё. Перед стартом. */
@Composable
internal fun MyBoard(now: State, hands: Hands) {
    val board = now.board
    when {
        board == null -> Words(
            "Сфотографировать свою доску — и видеть на ней, куда давишь",
            Sun,
            17.sp,
            Modifier.clickable(role = Role.Button, onClick = hands.photograph),
        )
        !board.ready -> Mark(board, hands.marked)
        else -> Named("Куда давишь") {
            Presses(board, now.presses, now.leftFront)
            Words(
                if (now.presses.isEmpty()) "След появится, как поедешь." else "Грубо: по телефону в кармане. Точнее будет с датчиком на доске.",
                Mist,
                14.sp,
            )
            Words("Переснять доску", Sun, 16.sp, Modifier.clickable(role = Role.Button, onClick = hands.photograph))
        }
    }
}

/** На ходу: след поверх доски, если она есть. */
@Composable
internal fun PressesGoing(now: State) {
    val board = now.board?.takeIf { it.ready } ?: return
    if (now.presses.isNotEmpty()) Presses(board, now.presses, now.leftFront)
}

/** Отметить нос, хвост, крепления и длину. */
@Composable
private fun Mark(board: BoardPhoto, marked: (BoardPhoto) -> Unit) {
    val picture = remember(board.file) { photo(board.file) }
    Column {
        Words(board.ask ?: "Длина доски, см", Sun, 17.sp)
        if (picture == null) {
            Words("Снимок не открылся: сфотографируй ещё раз.", Berry, 15.sp)
            return@Column
        }
        Canvas(
            Modifier
                .fillMaxWidth()
                .aspectRatio(picture.width.toFloat() / picture.height)
                .pointerInput(board) {
                    detectTapGestures { at -> marked(board.tapped(Pt(at.x / size.width, at.y / size.height))) }
                },
        ) {
            drawImage(picture, dstSize = IntSize(size.width.toInt(), size.height.toInt()), dstOffset = IntOffset.Zero)
            listOf(board.nose, board.tail, board.front, board.back).forEachIndexed { at, pt ->
                pt ?: return@forEachIndexed
                val tone = if (at < 2) Sun else Grass
                drawCircle(tone, 12f, Offset(pt.x * size.width, pt.y * size.height))
            }
        }
        if (board.ask == null) {
            var typed by remember { mutableStateOf(board.lengthCm?.toInt()?.toString().orEmpty()) }
            OutlinedTextField(
                value = typed,
                onValueChange = { text ->
                    typed = text.filter(Char::isDigit).take(3)
                    marked(board.copy(lengthCm = typed.toFloatOrNull()))
                },
                label = { Text("Длина, см — написана на доске") },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                singleLine = true,
            )
            Words("Заново отметить", Mist, 15.sp, Modifier.clickable(role = Role.Button) { marked(BoardPhoto(board.file)) })
        }
    }
}

/** Снимок доски и поверх — куда давил: последние секунды линией, раньше — облаком; белая точка — середина стойки. */
@Composable
private fun Presses(board: BoardPhoto, presses: List<Press>, leftFront: Boolean) {
    val picture = remember(board.file) { photo(board.file) } ?: return
    Canvas(Modifier.fillMaxWidth().aspectRatio(picture.width.toFloat() / picture.height)) {
        drawImage(picture, dstSize = IntSize(size.width.toInt(), size.height.toInt()), dstOffset = IntOffset.Zero)
        fun at(press: Press) = board.place(press.across, press.along, leftFront, size.width, size.height)?.let { Offset(it.first, it.second) }
        val sane = presses.filter { it.sane }
        sane.dropLast(LINE_POINTS).forEach { press -> at(press)?.let { drawCircle(Color(0x44FF8C00), 7f, it) } }
        val line = Path()
        sane.takeLast(LINE_POINTS).mapNotNull(::at).forEachIndexed { number, point ->
            if (number == 0) line.moveTo(point.x, point.y) else line.lineTo(point.x, point.y)
        }
        drawPath(line, Color(0xFF00DCFF), style = Stroke(width = 5f, cap = StrokeCap.Round))
        at(Press(0f, 0f))?.let { drawCircle(Snow, 8f, it) }
    }
}

/**
 * Снимок с диска, не больше полутора тысяч точек по длинной стороне и повёрнутый, как снимали. Поворот — из EXIF системным классом:
 * androidx чинит его ошибки до Андроида 7, а приложение начинается с 8-го, и лишняя библиотека ни к чему.
 */
internal fun photo(path: String): ImageBitmap? {
    val file = File(path)
    if (!file.exists()) return null
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeFile(path, bounds)
    var sample = 1
    while (max(bounds.outWidth, bounds.outHeight) / sample > 1500) sample *= 2
    val decoded = BitmapFactory.decodeFile(path, BitmapFactory.Options().apply { inSampleSize = sample }) ?: return null
    val degrees = when (ExifInterface(path).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)) {
        ExifInterface.ORIENTATION_ROTATE_90 -> 90f
        ExifInterface.ORIENTATION_ROTATE_180 -> 180f
        ExifInterface.ORIENTATION_ROTATE_270 -> 270f
        else -> 0f
    }
    val turned: Bitmap = if (degrees == 0f) decoded else {
        Bitmap.createBitmap(decoded, 0, 0, decoded.width, decoded.height, Matrix().apply { postRotate(degrees) }, true)
    }
    return turned.asImageBitmap()
}
