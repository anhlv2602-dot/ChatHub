package vn.chathub.android.core.data

import java.security.MessageDigest
import java.text.Normalizer

object TextNormalizer {

    private val combiningMarksRegex = Regex("\\p{InCombiningDiacriticalMarks}+")
    private val multiSpaceRegex = Regex("\\s+")
    private val bidiControlChars = Regex("[\\u202A-\\u202E\\u2066-\\u2069\\u200E\\u200F]")

    fun sanitize(raw: String?, maxChars: Int = 500): String {
        if (raw.isNullOrBlank()) return ""
        val stripped = bidiControlChars.replace(raw, "")
        val collapsed = multiSpaceRegex.replace(stripped, " ").trim()
        return if (collapsed.length <= maxChars) collapsed else collapsed.take(maxChars)
    }

    /**
     * Vietnamese accent-insensitive normalization (ported from ChatHub macOS unified.html).
     */
    fun normalizeVi(raw: String?): String {
        if (raw.isNullOrBlank()) return ""
        val clean = sanitize(raw, maxChars = 1000)
        val decomposed = Normalizer.normalize(clean, Normalizer.Form.NFD)
        return combiningMarksRegex
            .replace(decomposed, "")
            .replace('đ', 'd')
            .replace('Đ', 'd')
            .lowercase()
            .trim()
    }

    fun sha256Hex(input: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(input.toByteArray(Charsets.UTF_8))
        val sb = StringBuilder(digest.size * 2)
        for (b in digest) {
            sb.append("%02x".format(b))
        }
        return sb.toString()
    }

    fun computeInitials(title: String): String {
        val parts = sanitize(title, 80).split(' ').filter { it.isNotBlank() }
        if (parts.isEmpty()) return "?"
        if (parts.size == 1) return parts[0].take(2).uppercase()
        return "${parts.first().first()}${parts.last().first()}".uppercase()
    }
}
