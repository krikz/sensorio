package io.github.krikz.sensorio

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BoardTest {
    /** Снимок 1000×2000 точек, нос вверху: доска 160 см от y=0,1 до y=0,9, крепления на ±25 см от середины. */
    private val marked = BoardPhoto("board.jpg")
        .tapped(Pt(0.5f, 0.1f))
        .tapped(Pt(0.5f, 0.9f))
        .tapped(Pt(0.5f, 0.5f - 0.125f))
        .tapped(Pt(0.5f, 0.5f + 0.125f))
        .copy(lengthCm = 160f)

    @Test
    fun marks_go_one_after_another() {
        val photo = BoardPhoto("board.jpg")
        assertEquals("Ткни в нос доски", photo.ask)
        assertEquals("Теперь — в хвост", photo.tapped(Pt(0f, 0f)).ask)
        assertNull(marked.ask)
        assertTrue(marked.ready)
    }

    @Test
    fun the_stance_is_measured_in_centimetres() {
        assertEquals(50f, marked.stanceCm(1000f, 2000f)!!, 0.01f)
    }

    @Test
    fun heels_are_on_the_left_for_a_regular_rider_with_the_nose_up() {
        val (x, y) = marked.place(10f, 0f, leftFront = true, 1000f, 2000f)!!
        assertEquals(500f - 100f, x, 0.01f) // 1600 точек на 160 см
        assertEquals(1000f, y, 0.01f)
        val (goofy, _) = marked.place(10f, 0f, leftFront = false, 1000f, 2000f)!!
        assertEquals(600f, goofy, 0.01f)
        val (_, forward) = marked.place(0f, 20f, leftFront = true, 1000f, 2000f)!!
        assertEquals(800f, forward, 0.01f)
    }

    @Test
    fun it_is_kept_in_one_line() {
        assertEquals(marked, BoardPhoto.read(marked.saved()))
        assertEquals(BoardPhoto("a.jpg"), BoardPhoto.read(BoardPhoto("a.jpg").saved()))
        assertNull(BoardPhoto.read(""))
        assertNull(BoardPhoto.read("чепуха"))
    }

    @Test
    fun a_typo_in_the_length_is_not_ready() {
        assertTrue(!marked.copy(lengthCm = 16f).ready)
    }
}
