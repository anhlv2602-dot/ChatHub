package vn.chathub.android.core.data

import android.content.Context
import androidx.room.Database
import androidx.room.Room
import androidx.room.RoomDatabase

@Database(
    entities = [ThreadEntity::class, MessageEntity::class, QuickReplyEntity::class],
    version = 1,
    exportSchema = true
)
abstract class ChatHubDatabase : RoomDatabase() {
    abstract fun threadDao(): ThreadDao
    abstract fun messageDao(): MessageDao
    abstract fun quickReplyDao(): QuickReplyDao

    companion object {
        fun build(context: Context): ChatHubDatabase =
            Room.databaseBuilder(
                context.applicationContext,
                ChatHubDatabase::class.java,
                "chathub_local.db"
            )
                .fallbackToDestructiveMigration()
                .build()
    }
}
