package es.dabi.o2cloud

import android.annotation.SuppressLint
import android.app.Application
import android.content.ActivityNotFoundException
import android.content.ContentValues
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.provider.Settings
import android.util.Log
import android.view.WindowManager
import android.webkit.MimeTypeMap
import androidx.annotation.Keep
import androidx.core.content.FileProvider
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.concurrent.FutureTask
import org.json.JSONObject

/**
 * What the app's Rust asks of Android (src-tauri/src/phone_android.rs): one
 * way in, [call], and a few back. The rest of the files here do the work.
 */
@Keep
@SuppressLint("StaticFieldLeak")
object Phone {
  const val TAG = "Cúmulo"

  /** What Android does with the app, as `app_event` reads it (ios_uploads.rs). */
  const val IN_SIGHT = 0
  const val CUT = 1
  const val GO_ON = 2
  const val WOKEN = 3
  const val ASLEEP = 4

  lateinit var app: Application

  /** The app's window, while there is one. */
  @Volatile var activity: MainActivity? = null

  /** Rust is listening: until then there is nobody to tell. */
  @Volatile
  var listening = false
    private set

  @Volatile
  var visible = false
    private set

  private val main = Handler(Looper.getMainLooper())

  // ---------- The ways back ----------

  /** The first of all: Rust keeps this class, to call it. */
  @JvmStatic external fun attach()

  /** The app has an activity: Rust opens its window in it, if it hasn't. */
  @JvmStatic external fun window()

  @JvmStatic private external fun answer(id: Long, text: String?)

  @JvmStatic private external fun network(kind: Int)

  @JvmStatic private external fun event(event: Int)

  fun tell(what: Int) {
    if (listening) event(what)
  }

  fun tellNetwork(kind: Int) = network(kind)

  // ---------- The way in ----------

  /** From any thread. What fails is said in the log, and gives nothing. */
  @JvmStatic
  fun call(what: String, args: String): String? =
    try {
      val said = JSONObject(if (args == "null") "{}" else args)
      when (what) {
        "presentFile" -> present(File(said.getString("path")), said.getBoolean("share")).toString()
        "saveFile" -> save(File(said.getString("path")))
        "workBegin" -> work(1)
        "workEnd" -> work(-1)
        "freeSpace" -> app.filesDir.usableSpace.toString()
        "openUrl" -> open(Uri.parse(said.getString("url")))
        "openSettings" ->
          start(
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", app.packageName, null))
          )
        "device" -> "${Build.MANUFACTURER.replaceFirstChar(Char::titlecase)} ${Build.MODEL} · Android ${Build.VERSION.RELEASE}"
        "loginStart" -> Login.start(said.getString("url"), said.getString("host"))
        "loginShow" -> Login.show(said.getString("title"))
        "loginPoll" -> Login.poll()
        "loginKeep" -> Login.keep()
        "loginEnd" -> Login.end()
        "loginForget" -> Login.forget()
        "photosAccess" -> Photos.access().toString()
        "photosAsk" -> Photos.ask { answer(said.getLong("id"), null) }
        "photosPage" -> Photos.page(said)
        "photosDetails" -> Photos.details(said.getJSONArray("ids"))
        "photosAsset" -> Photos.asset(said.getString("id"))
        "photosAlbums" -> Photos.albums()
        "photosThumbnail" -> Photos.thumbnail(said.getString("id"), said.getInt("size"))
        "photosOpen" -> Photos.open(said.getString("id"))
        "pickPhotos" -> Uploads.pickPhotos { answer(said.getLong("id"), it) }
        "pickFiles" -> Uploads.pickFiles { answer(said.getLong("id"), it) }
        "networkWatch" -> Uploads.watchNetwork()
        "uploadsPrepare" -> {
          listening = true
          Waking.listening()
          null
        }
        "uploadsBegin" -> Uploads.begin(said.getString("title"), said.getString("text"))
        "uploadsProgress" ->
          Uploads.progress(said.getLong("done"), said.getLong("total"), said.getString("text"))
        "uploadsEnd" -> Uploads.end()
        "hasWindow" -> hasWindow.toString()
        "comesBack" -> comesBack.toString()
        "backupWanted" -> Waking.want(said.getBoolean("wanted"))
        "askToEnter" -> Waking.askToEnter()
        "backupOver" -> Waking.over(said.getBoolean("whole"), said.getBoolean("mobile"))
        else -> throw IllegalArgumentException("no such call")
      }?.takeIf { it is String } as String?
    } catch (error: Exception) {
      Log.e(TAG, "Phone.$what", error)
      null
    }

  // ---------- Threads ----------

  fun onMain(work: () -> Unit) {
    if (Looper.myLooper() == Looper.getMainLooper()) work() else main.post(work)
  }

  /** After what the main thread is doing. */
  fun onMainLater(work: () -> Unit) {
    main.post(work)
  }

  /** On the main thread, and waited for. */
  fun <T> inMain(work: () -> T): T {
    if (Looper.myLooper() == Looper.getMainLooper()) return work()
    val task = FutureTask(work)
    main.post(task)
    return task.get()
  }

  // ---------- The window ----------

  /** Tauri knows of [activity]: a window can be opened. */
  @Volatile
  var hasWindow = false
    private set

  /** The last activity went, but not because the user closed the app. */
  @Volatile var comesBack = false

  fun windowReady() {
    hasWindow = true
    window()
  }

  fun inSight(yes: Boolean) {
    visible = yes
    if (!yes) return
    Uploads.inSight()
    Waking.inSight()
    tell(IN_SIGHT)
  }

  private var working = 0

  /** The screen doesn't turn off by itself while a file comes. */
  private fun work(more: Int) = onMain {
    working = maxOf(0, working + more)
    val window = activity?.window ?: return@onMain
    val flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
    if (working > 0) window.addFlags(flag) else window.clearFlags(flag)
  }

  // ---------- Files, for other apps ----------

  fun typeOf(name: String): String =
    MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase())
      ?: "application/octet-stream"

  private fun start(intent: Intent): Boolean = inMain {
    val from = activity ?: return@inMain false
    try {
      from.startActivity(intent)
      true
    } catch (_: ActivityNotFoundException) {
      false
    }
  }

  private fun open(url: Uri): Boolean =
    start(Intent(Intent.ACTION_VIEW, url).addCategory(Intent.CATEGORY_BROWSABLE))

  /**
   * Open [file] with the app the user has for it, or offer it to all of them
   * ([share]; also if none opens it). False with no window to do it from.
   */
  private fun present(file: File, share: Boolean): Boolean {
    val address = FileProvider.getUriForFile(app, "${app.packageName}.fileprovider", file)
    val type = typeOf(file.name)
    if (!share) {
      val look =
        Intent(Intent.ACTION_VIEW)
          .setDataAndType(address, type)
          .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      if (start(look)) return true
    }
    val send =
      Intent(Intent.ACTION_SEND)
        .setType(type)
        .putExtra(Intent.EXTRA_STREAM, address)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    // The preview Android shows takes the permission from here.
    send.clipData = android.content.ClipData.newRawUri(file.name, address)
    return start(Intent.createChooser(send, null))
  }

  /** Leave a copy of [file] in Descargas: "", or why it can't be. */
  private fun save(file: File): String {
    val resolver = app.contentResolver
    val values =
      ContentValues().apply {
        put(MediaStore.Downloads.DISPLAY_NAME, file.name)
        put(MediaStore.Downloads.MIME_TYPE, typeOf(file.name))
        put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS)
        // Not seen by anyone until it is whole.
        put(MediaStore.Downloads.IS_PENDING, 1)
      }
    val failed = "No se ha podido guardar en Descargas."
    val address =
      resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values) ?: return failed
    try {
      val out = resolver.openOutputStream(address) ?: throw IllegalStateException("no stream")
      out.use { to -> file.inputStream().use { it.copyTo(to, 1 shl 20) } }
      resolver.update(
        address,
        ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) },
        null,
        null,
      )
      return ""
    } catch (error: Exception) {
      Log.e(TAG, "save", error)
      resolver.delete(address, null, null)
      return if (app.filesDir.usableSpace < file.length()) "No queda sitio en el teléfono." else failed
    }
  }

  // ---------- Pictures ----------

  fun jpeg(bitmap: Bitmap, quality: Int): ByteArray =
    ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.JPEG, quality, it) }.toByteArray()

  /** [picture] as a JPEG of at most [side] pixels each way; null if it isn't one. */
  @JvmStatic
  fun smallPicture(picture: ByteArray, side: Int): ByteArray? =
    try {
      val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
      BitmapFactory.decodeByteArray(picture, 0, picture.size, size)
      val longest = maxOf(size.outWidth, size.outHeight)
      if (longest <= 0) null
      else {
        // Read at a half, a quarter… never below what is wanted.
        var step = 1
        while (longest / (step * 2) >= side) step *= 2
        val read = BitmapFactory.Options().apply { inSampleSize = step }
        BitmapFactory.decodeByteArray(picture, 0, picture.size, read)?.let { whole ->
          val part = minOf(1f, side.toFloat() / maxOf(whole.width, whole.height))
          val width = maxOf(1, Math.round(whole.width * part))
          val height = maxOf(1, Math.round(whole.height * part))
          jpeg(Bitmap.createScaledBitmap(whole, width, height, true), 80)
        }
      }
    } catch (error: Exception) {
      Log.w(TAG, "smallPicture", error)
      null
    } catch (_: OutOfMemoryError) {
      null
    }
}
