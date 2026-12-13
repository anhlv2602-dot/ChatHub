package vn.chathub.android.core.data

import android.content.Context
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import vn.chathub.android.ChatHubApp
import java.util.concurrent.TimeUnit

class StorageCleanupWorker(
    appContext: Context,
    params: WorkerParameters
) : CoroutineWorker(appContext, params) {

    override suspend fun doWork(): Result {
        val app = applicationContext as? ChatHubApp ?: return Result.success()
        val container = app.container
        val retentionDays = container.preferences.settings.value.retentionDays
        if (retentionDays > 0) {
            val cutoffMs = System.currentTimeMillis() - TimeUnit.DAYS.toMillis(retentionDays.toLong())
            container.repository.pruneOlderThan(cutoffMs)
        }
        container.repository.pruneOrphanMediaFiles()
        return Result.success()
    }

    companion object {
        private const val WORK_NAME = "chathub_storage_cleanup"

        fun schedule(context: Context) {
            val request = PeriodicWorkRequestBuilder<StorageCleanupWorker>(1, TimeUnit.DAYS)
                .build()
            WorkManager.getInstance(context).enqueueUniquePeriodicWork(
                WORK_NAME,
                ExistingPeriodicWorkPolicy.KEEP,
                request
            )
        }
    }
}
