package vn.chathub.android.core.notification

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import vn.chathub.android.core.model.DeliveryStatus
import vn.chathub.android.core.model.MessageDirection
import vn.chathub.android.core.model.ParsedMessage

class MessageDeduplicatorTest {

    @Test
    fun skipsExactAndFuzzyRepostedDuplicates() {
        val existing = listOf(
            MessageDeduplicator.ExistingMessageFingerprint(
                id = 10L,
                dedupKey = "hash_abc",
                senderNormalized = "phan thanh tai",
                bodyNormalized = "dc may acc a",
                direction = MessageDirection.INCOMING,
                deliveryStatus = DeliveryStatus.RECEIVED,
                timestampMs = 1_700_000_010_000L
            )
        )

        val exact = ParsedMessage(
            senderName = "Phan Thanh Tài",
            body = "Đc mấy acc á",
            timestampMs = 1_700_000_010_000L,
            direction = MessageDirection.INCOMING,
            mediaUri = null,
            mediaMimeType = null,
            dedupKey = "hash_abc"
        )
        assertEquals(MessageDeduplicator.Decision.SkipDuplicate, MessageDeduplicator.decide(exact, existing))

        val jittered = exact.copy(timestampMs = 1_700_000_012_500L, dedupKey = "different_bucket")
        assertEquals(MessageDeduplicator.Decision.SkipDuplicate, MessageDeduplicator.decide(jittered, existing))

        val genuineNew = exact.copy(
            body = "Để rảnh vọc",
            timestampMs = 1_700_000_020_000L,
            dedupKey = "hash_new"
        )
        assertEquals(MessageDeduplicator.Decision.InsertNew, MessageDeduplicator.decide(genuineNew, existing))
    }

    @Test
    fun reconcilesPendingOutgoingReplyWithoutDuplicating() {
        val pendingOutgoing = listOf(
            MessageDeduplicator.ExistingMessageFingerprint(
                id = 42L,
                dedupKey = "local_out_1",
                senderNormalized = "ban",
                bodyNormalized = "dang lam 1 acc",
                direction = MessageDirection.OUTGOING,
                deliveryStatus = DeliveryStatus.SENDING,
                timestampMs = 1_700_000_050_000L
            )
        )

        val echoedByMessenger = ParsedMessage(
            senderName = "Bạn",
            body = "đang làm 1 acc",
            timestampMs = 1_700_000_053_000L,
            direction = MessageDirection.OUTGOING,
            mediaUri = null,
            mediaMimeType = null,
            dedupKey = "remote_echo_hash"
        )

        val decision = MessageDeduplicator.decide(echoedByMessenger, pendingOutgoing)
        assertTrue(decision is MessageDeduplicator.Decision.ConfirmOutgoing)
        assertEquals(42L, (decision as MessageDeduplicator.Decision.ConfirmOutgoing).existingMessageId)
    }
}
