package vn.chathub.android.core.notification

import vn.chathub.android.core.data.TextNormalizer
import vn.chathub.android.core.model.DeliveryStatus
import vn.chathub.android.core.model.MessageDirection
import vn.chathub.android.core.model.ParsedMessage
import kotlin.math.abs

/**
 * Pure Kotlin deduplication and outgoing-confirmation matcher.
 * Handles:
 *  1) Exact dedupKey match
 *  2) Fuzzy ±4s window match for identical (direction, sender, normalized body) when apps re-post
 *  3) Reconciling a locally queued SENDING outgoing reply with the echoed notification message
 */
object MessageDeduplicator {

    const val FUZZY_WINDOW_MS = 4_000L
    const val OUTGOING_RECONCILE_WINDOW_MS = 20_000L

    data class ExistingMessageFingerprint(
        val id: Long,
        val dedupKey: String,
        val senderNormalized: String,
        val bodyNormalized: String,
        val direction: MessageDirection,
        val deliveryStatus: DeliveryStatus,
        val timestampMs: Long
    )

    sealed interface Decision {
        data object SkipDuplicate : Decision
        data class ConfirmOutgoing(val existingMessageId: Long) : Decision
        data object InsertNew : Decision
    }

    fun decide(
        candidate: ParsedMessage,
        recentExisting: List<ExistingMessageFingerprint>
    ): Decision {
        val candBodyNorm = TextNormalizer.normalizeVi(candidate.body)
        val candSenderNorm = TextNormalizer.normalizeVi(candidate.senderName)

        // 1. Outgoing confirmation: reconcile echoed RemoteInput reply against local SENDING/SENT row.
        if (candidate.direction == MessageDirection.OUTGOING) {
            val pendingMatch = recentExisting.firstOrNull { existing ->
                existing.direction == MessageDirection.OUTGOING &&
                    existing.bodyNormalized == candBodyNorm &&
                    abs(existing.timestampMs - candidate.timestampMs) <= OUTGOING_RECONCILE_WINDOW_MS
            }
            if (pendingMatch != null) {
                return if (pendingMatch.deliveryStatus == DeliveryStatus.SENDING) {
                    Decision.ConfirmOutgoing(pendingMatch.id)
                } else {
                    Decision.SkipDuplicate
                }
            }
        }

        // 2. Exact deterministic dedupKey match.
        if (recentExisting.any { it.dedupKey == candidate.dedupKey }) {
            return Decision.SkipDuplicate
        }

        // 3. Fuzzy ±4s window match for re-posted MessagingStyle messages with minor clock jitter.
        val nearDuplicate = recentExisting.any { existing ->
            existing.direction == candidate.direction &&
                existing.senderNormalized == candSenderNorm &&
                existing.bodyNormalized == candBodyNorm &&
                abs(existing.timestampMs - candidate.timestampMs) <= FUZZY_WINDOW_MS
        }
        if (nearDuplicate) {
            return Decision.SkipDuplicate
        }

        return Decision.InsertNew
    }
}
