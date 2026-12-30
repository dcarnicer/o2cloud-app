package es.dabi.o2cloud

import android.Manifest.permission.ACCESS_MEDIA_LOCATION
import android.Manifest.permission.READ_EXTERNAL_STORAGE
import android.Manifest.permission.READ_MEDIA_IMAGES
import android.Manifest.permission.READ_MEDIA_VIDEO
import android.Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED
import android.content.ContentUris
import android.content.Context
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.database.Cursor
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import android.provider.MediaStore.Files.FileColumns
import android.util.Base64
import android.util.Log
import android.util.Size
import org.json.JSONArray
import org.json.JSONObject

/**
 * The phone's photos and videos (photos.rs), from MediaStore, in the shapes
 * `photos.m` gives PhotoKit's.
 *
 * An item is known by its number in MediaStore and when it came into it
 * (`57-1798539330`): Android may count again from 1 (it rebuilds its list
 * after some updates), and the new 57 isn't the photo that was sent.
 */
object Photos {
  private const val NOT_ASKED = 0
  private const val DENIED = 2
  private const val ALL = 3
  private const val SOME = 4

  private val FILES: Uri = MediaStore.Files.getContentUri(MediaStore.VOLUME_EXTERNAL)

  private const val MEDIA =
    "${FileColumns.MEDIA_TYPE} IN (${FileColumns.MEDIA_TYPE_IMAGE}, ${FileColumns.MEDIA_TYPE_VIDEO})"

  private val COLUMNS =
    arrayOf(
      FileColumns._ID,
      FileColumns.DATE_ADDED,
      FileColumns.DATE_MODIFIED,
      MediaStore.MediaColumns.DATE_TAKEN,
      FileColumns.MEDIA_TYPE,
      FileColumns.DISPLAY_NAME,
      FileColumns.SIZE,
      MediaStore.MediaColumns.DURATION,
      MediaStore.MediaColumns.WIDTH,
      MediaStore.MediaColumns.HEIGHT,
    )

  // ---------- The permission ----------

  private fun has(permission: String) = Phone.app.checkSelfPermission(permission) == PERMISSION_GRANTED

  private fun wanted(): Array<String> =
    when {
      Build.VERSION.SDK_INT >= 34 ->
        arrayOf(READ_MEDIA_IMAGES, READ_MEDIA_VIDEO, READ_MEDIA_VISUAL_USER_SELECTED, ACCESS_MEDIA_LOCATION)
      Build.VERSION.SDK_INT >= 33 -> arrayOf(READ_MEDIA_IMAGES, READ_MEDIA_VIDEO, ACCESS_MEDIA_LOCATION)
      else -> arrayOf(READ_EXTERNAL_STORAGE, ACCESS_MEDIA_LOCATION)
    }

  private fun remembered() = Phone.app.getSharedPreferences("photos", Context.MODE_PRIVATE)

  /** As PhotoKit numbers it (`status_name` in photos.rs). */
  fun access(): Int {
    if (Build.VERSION.SDK_INT >= 33) {
      if (has(READ_MEDIA_IMAGES) && has(READ_MEDIA_VIDEO)) return ALL
      if (Build.VERSION.SDK_INT >= 34 && has(READ_MEDIA_VISUAL_USER_SELECTED)) return SOME
      if (has(READ_MEDIA_IMAGES) || has(READ_MEDIA_VIDEO)) return SOME
    } else if (has(READ_EXTERNAL_STORAGE)) return ALL
    // Refused twice, Android asks no more: only its Settings are left.
    val again = Phone.activity?.shouldShowRequestPermissionRationale(wanted()[0]) ?: false
    return if (again || !remembered().getBoolean("asked", false)) NOT_ASKED else DENIED
  }

  fun ask(answered: () -> Unit) = Phone.onMain {
    val asked =
      Phone.activity?.ask(wanted()) {
        remembered().edit().putBoolean("asked", true).apply()
        answered()
      }
    if (asked != true) answered()
  }

  // ---------- Reading ----------

  private fun Cursor.text(column: String): String? = getString(getColumnIndexOrThrow(column))

  private fun Cursor.number(column: String): Long = getLong(getColumnIndexOrThrow(column))

  private class Item(row: Cursor) {
    val number = row.number(FileColumns._ID)
    val id = "$number-${row.number(FileColumns.DATE_ADDED)}"
    val modified = row.number(FileColumns.DATE_MODIFIED) * 1000
    val video = row.number(FileColumns.MEDIA_TYPE).toInt() == FileColumns.MEDIA_TYPE_VIDEO
    /** When it was taken; what doesn't say it, when it was last written. */
    val date = row.number(MediaStore.MediaColumns.DATE_TAKEN).takeIf { it > 0 } ?: modified
    val name = row.text(FileColumns.DISPLAY_NAME) ?: "archivo"
    val size = row.number(FileColumns.SIZE)
    val seconds = if (video) row.number(MediaStore.MediaColumns.DURATION) / 1000.0 else 0.0
    val width = row.number(MediaStore.MediaColumns.WIDTH)
    val height = row.number(MediaStore.MediaColumns.HEIGHT)

    val address: Uri
      get() =
        ContentUris.withAppendedId(
          if (video) MediaStore.Video.Media.EXTERNAL_CONTENT_URI
          else MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
          number,
        )

    fun json(): JSONObject =
      JSONObject()
        .put("id", id)
        .put("modified", modified)
        .put("date", if (date > 0) date else JSONObject.NULL)
        .put("duration", seconds)
        .put("media_type", if (video) "video" else "photo")
        .put("width", width)
        .put("height", height)
        .put("name", name)
        .put("size", size)
  }

  private fun read(where: String, vararg values: String): List<Item> {
    val items = ArrayList<Item>()
    Phone.app.contentResolver.query(FILES, COLUMNS, "$MEDIA AND $where", values, null)?.use { rows ->
      while (rows.moveToNext()) items.add(Item(rows))
    }
    return items
  }

  private fun item(id: String): Item? {
    val number = id.substringBefore('-').toLongOrNull() ?: return null
    return read("${FileColumns._ID} = ?", number.toString()).firstOrNull { it.id == id }
  }

  private fun error(text: String) = JSONObject().put("error", text).toString()

  private fun guarded(work: () -> String): String =
    if (access() !in listOf(ALL, SOME)) error("Cúmulo no tiene permiso para leer tus fotos.")
    else
      try {
        work()
      } catch (problem: Exception) {
        Log.e(Phone.TAG, "photos", problem)
        error("No se han podido leer las fotos del teléfono.")
      }

  /**
   * The camera's: in `DCIM`, where Samsung and Xiaomi also leave what is taken
   * of the screen (`DCIM/Screenshots`, `DCIM/screenrecorder`).
   */
  private const val CAMERA =
    "${MediaStore.MediaColumns.RELATIVE_PATH} LIKE ? AND " +
      "${MediaStore.MediaColumns.RELATIVE_PATH} NOT LIKE 'DCIM/screen%'"

  /**
   * The newest first. Without an album, the camera's: what other apps leave
   * around (chats, downloads) isn't the user's photos.
   */
  fun page(asked: JSONObject): String = guarded {
    val album = asked.optString("album")
    val items =
      if (album.isEmpty()) read(CAMERA, "DCIM/%")
      else read("${MediaStore.MediaColumns.BUCKET_ID} = ?", album)
    val type = asked.optInt("type")
    val start = asked.optLong("start")
    val end = asked.optLong("end")
    val all =
      items
        .filter { type == 0 || it.video == (type == 2) }
        .filter { (start == 0L || it.date >= start) && (end == 0L || it.date < end) }
        .sortedWith(compareByDescending<Item> { it.date }.thenByDescending { it.number })
    val limit = asked.optLong("limit").takeIf { it > 0 } ?: 10_000
    val offset = asked.optLong("offset")
    val some = JSONArray()
    val to = minOf(all.size.toLong(), offset + limit)
    for (at in offset until to) some.put(all[at.toInt()].json())
    JSONObject()
      .put("assets", some)
      .put("total", all.size)
      .put("truncated", to < all.size)
      .toString()
  }

  /** Those of [ids] that are still there. */
  fun details(ids: JSONArray): String = guarded {
    val wanted = (0 until ids.length()).map { ids.getString(it) }.toSet()
    val found = JSONArray()
    // SQLite takes so many values at once.
    for (some in wanted.chunked(500)) {
      val numbers = some.mapNotNull { it.substringBefore('-').toLongOrNull() }
      if (numbers.isEmpty()) continue
      for (item in read("${FileColumns._ID} IN (${numbers.joinToString(",")})")) {
        if (item.id in wanted) found.put(item.json())
      }
    }
    JSONObject().put("details", found).toString()
  }

  fun asset(id: String): String = guarded {
    item(id)?.json()?.toString() ?: error("Esa foto ya no está en el teléfono.")
  }

  fun albums(): String = guarded {
    val albums = LinkedHashMap<String, String>()
    val columns = arrayOf(MediaStore.MediaColumns.BUCKET_ID, MediaStore.MediaColumns.BUCKET_DISPLAY_NAME)
    Phone.app.contentResolver.query(FILES, columns, MEDIA, null, null)?.use { rows ->
      while (rows.moveToNext()) {
        val id = rows.getString(0) ?: continue
        albums.putIfAbsent(id, rows.getString(1) ?: continue)
      }
    }
    val list = JSONArray()
    for ((id, title) in albums.entries.sortedBy { it.value.lowercase() }) {
      list.put(JSONObject().put("id", id).put("title", title))
    }
    JSONObject().put("albums", list).toString()
  }

  fun thumbnail(id: String, size: Int): String = guarded {
    val item = item(id)
    if (item == null) error("Esa foto ya no está en el teléfono.")
    else {
      val picture = Phone.app.contentResolver.loadThumbnail(item.address, Size(size, size), null)
      val data = Base64.encodeToString(Phone.jpeg(picture, 70), Base64.NO_WRAP)
      JSONObject().put("data", data).toString()
    }
  }

  /**
   * The item's file, for Rust to read and close: `{"fd", "size"}`. As it is,
   * with where it was taken, which Android otherwise blanks: it wouldn't be
   * the same file any more, and O2 would have it twice.
   */
  fun open(id: String): String = guarded {
    val item = item(id)
    if (item == null) error("Esa foto ya no está en el teléfono.")
    else {
      val address =
        if (has(ACCESS_MEDIA_LOCATION)) MediaStore.setRequireOriginal(item.address) else item.address
      val file = Phone.app.contentResolver.openFileDescriptor(address, "r")
      if (file == null) error("No se ha podido leer la foto.")
      else JSONObject().put("size", file.statSize).put("fd", file.detachFd()).toString()
    }
  }

  /**
   * The photos chosen in Android's picker, by the names used here: "" for one
   * that isn't in the phone (from the cloud of another app), or that the user
   * doesn't let the app see.
   */
  fun chosen(addresses: List<Uri>): List<String> =
    addresses.map { address ->
      // `…/picker/0/com.android.providers.media.photopicker/media/57`, or
      // `…/document/image%3A57` where there is no picker.
      val local =
        address.authority == "com.android.providers.media.documents" ||
          address.pathSegments.contains("com.android.providers.media.photopicker")
      val number = address.lastPathSegment?.substringAfterLast(':')?.toLongOrNull()
      if (!local || number == null) ""
      else
        try {
          read("${FileColumns._ID} = ?", number.toString()).firstOrNull()?.id ?: ""
        } catch (problem: Exception) {
          Log.w(Phone.TAG, "chosen", problem)
          ""
        }
    }
}
