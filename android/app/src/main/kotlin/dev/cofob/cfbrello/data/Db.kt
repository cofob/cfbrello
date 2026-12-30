package dev.cofob.cfbrello.data

import android.content.Context
import androidx.room.ColumnInfo
import androidx.room.Dao
import androidx.room.Database
import androidx.room.Entity
import androidx.room.Insert
import androidx.room.OnConflictStrategy
import androidx.room.PrimaryKey
import androidx.room.Query
import androidx.room.Room
import androidx.room.RoomDatabase
import androidx.room.Transaction

/** A card of the last known state of the server. */
@Entity(tableName = "card")
class CardRow(@PrimaryKey val id: Long, val json: String)

/** The state without its cards, and other small texts. */
@Entity(tableName = "text")
class TextRow(@PrimaryKey val name: String, val json: String)

/** A change that the server does not have yet. */
@Entity(tableName = "op")
data class OpRow(
    @PrimaryKey val seq: Long,
    /** The server creates nothing twice for one key. */
    val key: String,
    val json: String,
    /** When the card of the change was created. */
    val born: String?,
    /** Why the server refused it. */
    val error: String?,
    /** The description of the server, if another device changed it too. */
    @ColumnInfo(name = "other_text") val otherText: String?,
)

/** The real ID of something that was new, for screens that still have the old one. */
@Entity(tableName = "alias")
class AliasRow(@PrimaryKey val temporary: Long, val real: Long)

@Dao
abstract class AppDao {
    @Query("SELECT * FROM card")
    abstract suspend fun cards(): List<CardRow>

    @Query("SELECT json FROM text WHERE name = :name")
    abstract suspend fun text(name: String): String?

    @Query("SELECT * FROM op ORDER BY seq")
    abstract suspend fun ops(): List<OpRow>

    @Query("SELECT * FROM alias")
    abstract suspend fun aliases(): List<AliasRow>

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    abstract suspend fun save(rows: List<CardRow>)

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    abstract suspend fun save(row: TextRow)

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    abstract suspend fun saveOps(rows: List<OpRow>)

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    abstract suspend fun save(row: AliasRow)

    @Query("DELETE FROM card WHERE id IN (:ids)")
    abstract suspend fun deleteCards(ids: List<Long>)

    @Query("DELETE FROM op WHERE seq IN (:seqs)")
    abstract suspend fun deleteOps(seqs: List<Long>)

    /** Stores the differences in one transaction, so that a stop of the app never leaves half of a change. */
    @Transaction
    open suspend fun change(
        state: TextRow?,
        cards: List<CardRow>,
        goneCards: List<Long>,
        ops: List<OpRow>,
        goneOps: List<Long>,
        alias: AliasRow?,
    ) {
        state?.let { save(it) }
        // SQLite has a limit for the number of parameters.
        cards.chunked(LIMIT).forEach { save(it) }
        goneCards.chunked(LIMIT).forEach { deleteCards(it) }
        if (ops.isNotEmpty()) saveOps(ops)
        goneOps.chunked(LIMIT).forEach { deleteOps(it) }
        alias?.let { save(it) }
    }

    private companion object {
        const val LIMIT = 400
    }
}

@Database(entities = [CardRow::class, TextRow::class, OpRow::class, AliasRow::class], version = 1)
abstract class AppDatabase : RoomDatabase() {
    abstract fun dao(): AppDao

    companion object {
        fun open(context: Context): AppDatabase = Room.databaseBuilder(context, AppDatabase::class.java, "cfbrello.db").build()
    }
}
