package es.dabi.o2cloud

import android.Manifest.permission.POST_NOTIFICATIONS
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.util.Log
import java.io.File
import java.util.UUID
import kotlin.concurrent.thread
import org.json.JSONArray

/**
 * What uploading asks of Android (ios_uploads.rs): the pickers of photos and
 * files, what network there is, and going on with the app out of sight, with
 * a notification that says how far it is ([UploadService]).
 */
object Uploads {
  const val CHANNEL = "uploads"

  // ---------- The pickers ----------

  /** [picked] gets a JSON array of texts; null, if it couldn't be shown. */
  fun pickPhotos(picked: (String?) -> Unit) = Phone.onMain {
    val shown =
      Phone.activity?.pickPhotos { chosen ->
        thread { picked(JSONArray(Photos.chosen(chosen)).toString()) }
      }
    if (shown != true) picked(null)
  }

  /** [picked] gets the paths of the copies made of them for the app. */
  fun pickFiles(picked: (String?) -> Unit) = Phone.onMain {
    val shown =
      Phone.activity?.pickFiles { chosen ->
        thread { picked(JSONArray(copies(chosen)).toString()) }
      }
    if (shown != true) picked(null)
  }

  /**
   * A file of another app is only lent while this one is open: a copy of
   * each, with its name and its date. One that can't be read is left out.
   */
  private fun copies(chosen: List<Uri>): List<String> {
    val root = File(Phone.app.cacheDir, "picked")
    // Left by a run that ended halfway: what was taken isn't there any more.
    if (chosen.isNotEmpty()) root.deleteRecursively()
    val resolver = Phone.app.contentResolver
    return chosen.mapNotNull { address ->
      var name = "archivo"
      var modified = 0L
      val folder = File(root, UUID.randomUUID().toString())
      try {
        resolver.query(address, null, null, null, null)?.use { row ->
          if (row.moveToFirst()) {
            val named = row.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            if (named >= 0) row.getString(named)?.let { name = it }
            val dated = row.getColumnIndex(DocumentsContract.Document.COLUMN_LAST_MODIFIED)
            if (dated >= 0) modified = row.getLong(dated)
          }
        }
        // Another app says it: never out of its folder.
        name = name.replace('/', '-').trim().ifEmpty { "archivo" }
        if (name == "." || name == "..") name = "archivo"
        folder.mkdirs()
        val copy = File(folder, name)
        val from = resolver.openInputStream(address) ?: throw IllegalStateException("no stream")
        from.use { copy.outputStream().use { to -> it.copyTo(to, 1 shl 20) } }
        if (modified > 0) copy.setLastModified(modified)
        copy.path
      } catch (error: Exception) {
        Log.w(Phone.TAG, "copy", error)
        folder.deleteRecursively()
        null
      }
    }
  }

  // ---------- The network ----------

  /** 0, none; 1, one that costs nothing; 2, mobile data, or another metered. */
  private fun kind(of: NetworkCapabilities?): Int =
    when {
      of == null || !of.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) -> 0
      of.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) -> 1
      else -> 2
    }

  fun watchNetwork() {
    val networks = Phone.app.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
    var said = kind(networks.getNetworkCapabilities(networks.activeNetwork))
    Phone.tellNetwork(said)
    fun say(now: Int) {
      // Told over and over, as its signal changes.
      if (now != said) Phone.tellNetwork(now)
      said = now
    }
    networks.registerDefaultNetworkCallback(
      object : ConnectivityManager.NetworkCallback() {
        override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) =
          say(kind(capabilities))

        override fun onLost(network: Network) = say(0)

        /** Android keeps it from an app out of sight, to save. */
        override fun onBlockedStatusChanged(network: Network, blocked: Boolean) =
          say(if (blocked) 0 else kind(networks.getNetworkCapabilities(network)))
      }
    )
  }

  // ---------- Going on behind ----------

  @Volatile var going = false
    private set

  @Volatile private var title = ""
  @Volatile private var text = ""
  @Volatile private var done = 0L
  @Volatile private var total = 0L
  /** The service is asked for, and it is in the foreground already. */
  private var running = false
  private var up = false

  /** Uploads begin: Android is asked to let them go on out of sight. */
  fun begin(title: String, text: String) = Phone.onMain {
    this.title = title
    this.text = text
    done = 0
    total = 0
    going = true
    askToNotify()
    startService()
  }

  fun progress(done: Long, total: Long, text: String) {
    this.done = done
    this.total = total
    this.text = text
    if (up) notifications().notify(UploadService.ID, notification())
  }

  fun end() = Phone.onMain {
    going = false
    stopService()
  }

  /** Android only lets them be started with the app in sight. */
  fun inSight() {
    if (going && !running) startService()
  }

  private fun startService() {
    if (running) return
    try {
      Phone.app.startForegroundService(Intent(Phone.app, UploadService::class.java))
      running = true
    } catch (error: IllegalStateException) {
      // Out of sight, or its hours of today used up: they go on while the
      // app is there, and the queue keeps the rest.
      Log.w(Phone.TAG, "No upload service", error)
    }
  }

  private fun stopService() {
    // Android ends an app whose service is stopped before it says what it is
    // for: one still starting sees by itself that they are over.
    if (!up) return
    up = false
    running = false
    Phone.app.stopService(Intent(Phone.app, UploadService::class.java))
  }

  /** Whether the service keeps the app there. */
  fun kept() = up

  /** The service is in the foreground. False: they are over already. */
  fun started(): Boolean {
    up = going
    running = going
    return going
  }

  /** Android wants no more of them behind. */
  fun cut() {
    stopService()
    if (going && !Phone.visible) Phone.tell(Phone.CUT)
  }

  private fun notifications() =
    Phone.app.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

  /** Once: without it they go on, but nothing says so. */
  private fun askToNotify() {
    if (Build.VERSION.SDK_INT < 33) return
    if (Phone.app.checkSelfPermission(POST_NOTIFICATIONS) == PERMISSION_GRANTED) return
    val asked = Phone.app.getSharedPreferences("uploads", Context.MODE_PRIVATE)
    if (asked.getBoolean("asked", false)) return
    val activity = Phone.activity?.takeIf { Phone.visible } ?: return
    if (activity.ask(arrayOf(POST_NOTIFICATIONS)) {}) asked.edit().putBoolean("asked", true).apply()
  }

  fun notification(): Notification {
    notifications()
      .createNotificationChannel(
        NotificationChannel(
          CHANNEL,
          Phone.app.getString(R.string.uploads),
          NotificationManager.IMPORTANCE_LOW,
        )
      )
    val open =
      PendingIntent.getActivity(
        Phone.app,
        0,
        Intent(Phone.app, MainActivity::class.java),
        PendingIntent.FLAG_IMMUTABLE,
      )
    val part = if (total > 0) (done * 1000 / total).toInt() else 0
    return Notification.Builder(Phone.app, CHANNEL)
      .setSmallIcon(R.drawable.ic_notification)
      .setContentTitle(title)
      .setContentText(text)
      .setContentIntent(open)
      .setProgress(1000, part, total <= 0)
      .setOngoing(true)
      .setOnlyAlertOnce(true)
      .setCategory(Notification.CATEGORY_PROGRESS)
      .build()
  }
}

/** Keeps the app alive, and the phone awake, while it uploads. */
class UploadService : Service() {
  private var awake: PowerManager.WakeLock? = null

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val type = if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0
    try {
      startForeground(ID, Uploads.notification(), type)
    } catch (error: Exception) {
      Log.w(Phone.TAG, "Not in the foreground", error)
      stopSelf()
      return START_NOT_STICKY
    }
    if (!Uploads.started()) {
      stopSelf()
      return START_NOT_STICKY
    }
    if (awake == null) {
      val power = getSystemService(Context.POWER_SERVICE) as PowerManager
      awake =
        power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "cumulo:uploads").apply {
          setReferenceCounted(false)
          acquire(MOST)
        }
    }
    return START_NOT_STICKY
  }

  /** From Android 15, so many hours a day. */
  override fun onTimeout(startId: Int, fgsType: Int) = Uploads.cut()

  override fun onDestroy() {
    awake?.release()
    awake = null
    super.onDestroy()
  }

  companion object {
    const val ID = 1
    /** As long as Android lets one go on. */
    private const val MOST = 6 * 60 * 60 * 1000L
  }
}
