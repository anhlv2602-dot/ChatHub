package vn.chathub.android.core.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

class TextNormalizerTest {

    @Test
    fun normalizesVietnameseDiacriticsAndDStroke() {
        assertEquals("phan thanh tai", TextNormalizer.normalizeVi("Phan Thanh Tài"))
        assertEquals("doan chat cua ban", TextNormalizer.normalizeVi("Đoạn chat của bạn"))
        assertEquals("to dan pho thanh luong", TextNormalizer.normalizeVi("Tổ Dân Phố Thanh Lương"))
    }

    @Test
    fun stripsBidiControlCharactersAndCollapsesSpaces() {
        val spoofed = "Hello \u202Eworld\u202C   \n  Zalo"
        assertEquals("Hello world Zalo", TextNormalizer.sanitize(spoofed))
    }

    @Test
    fun computesInitialsCleanly() {
        assertEquals("PT", TextNormalizer.computeInitials("Phan Thanh Tài"))
        assertEquals("ZA", TextNormalizer.computeInitials("Zalo"))
        assertEquals("?", TextNormalizer.computeInitials("   "))
    }

    @Test
    fun sha256IsDeterministicAndDistinct() {
        val h1 = TextNormalizer.sha256Hex("abc")
        val h2 = TextNormalizer.sha256Hex("abc")
        val h3 = TextNormalizer.sha256Hex("abd")
        assertEquals(64, h1.length)
        assertEquals(h1, h2)
        assertNotEquals(h1, h3)
    }
}
