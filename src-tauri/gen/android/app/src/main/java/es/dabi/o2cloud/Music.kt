package es.dabi.o2cloud

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.drawable.Icon
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Build
import android.os.IBinder
import android.util.Base64
import android.util.Log
import java.net.HttpURLConnection
import java.net.URL
import kotlin.concurrent.thread
import org.json.JSONObject

/**
 * The music the page plays, for the rest of the phone: its controls in the
 * notifications, on the lock screen and on the headphones, and going on with
 * the app out of sight ([MusicService]). A web view has no `mediaSession`;
 * src-ios/android.ts gives the page one that ends here.
 *
 * One thing sounds at a time (a call, another app's music), but that the web
 * view does by itself: asking for the sound here too would take it from it.
 */
object Music {
  const val CHANNEL = "music"
  private const val ACTION = "es.dabi.o2cloud.MUSIC"

  var session: MediaSession? = null
    private set

  private var title = ""
  private var artist = ""
  private var album = ""
  private var artwork = ""
  private var cover: Bitmap? = null
  private var playing = false
  private var duration = 0.0
  private var position = 0.0
  /** The service is asked for, and it is in the foreground already. */
  private var running = false
  private var up = false

  /** What the page says of it. On the main thread. */
  fun tell(now: JSONObject) {
    val state = now.optString("state")
    if (state == "none") return stop()
    title = now.optString("title")
    artist = now.optString("artist")
    album = now.optString("album")
    duration = now.optDouble("duration", 0.0)
    position = now.optDouble("position", 0.0)
    playing = state == "playing"
    if (session == null) open()
    val picture = now.optString("artwork")
    if (picture != artwork) {
      artwork = picture
      cover = null
      if (picture.isNotEmpty()) fetch(picture)
    }
    show()
    if (playing && !running) start()
    if (up) notifications().notify(MusicService.ID, notification())
  }

  private fun page(action: String, value: Double? = null) = Phone.onMain {
    val said = JSONObject().put("action", action)
    value?.let { said.put("seekTime", it) }
    Phone.activity?.page?.evaluateJavascript("window.cumuloMusic?.($said)", null)
  }

  private fun open() {
    session =
      MediaSession(Phone.app, "Cúmulo").apply {
        setCallback(
          object : MediaSession.Callback() {
            override fun onPlay() = page("play")

            override fun onPause() = page("pause")

            override fun onStop() = page("pause")

            override fun onSkipToNext() = page("nexttrack")

            override fun onSkipToPrevious() = page("previoustrack")

            override fun onSeekTo(ms: Long) = page("seekto", ms / 1000.0)
          }
        )
        isActive = true
      }
    // Headphones that go out don't leave it playing out loud.
    Phone.app.registerReceiver(unplugged, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
    val pressed = IntentFilter(ACTION)
    if (Build.VERSION.SDK_INT >= 33) {
      Phone.app.registerReceiver(buttons, pressed, Context.RECEIVER_NOT_EXPORTED)
    } else {
      @Suppress("UnspecifiedRegisterReceiverFlag") Phone.app.registerReceiver(buttons, pressed)
    }
  }

  private val unplugged =
    object : BroadcastReceiver() {
      override fun onReceive(context: Context, intent: Intent) = page("pause")
    }

  /** The notification's buttons, where Android doesn't draw its own. */
  private val buttons =
    object : BroadcastReceiver() {
      override fun onReceive(context: Context, intent: Intent) {
        intent.getStringExtra("action")?.let { page(it) }
      }
    }

  // ---------- What is seen ----------

  private fun show() {
    val session = session ?: return
    session.setMetadata(
      MediaMetadata.Builder()
        .putString(MediaMetadata.METADATA_KEY_TITLE, title)
        .putString(MediaMetadata.METADATA_KEY_ARTIST, artist)
        .putString(MediaMetadata.METADATA_KEY_ALBUM, album)
        .putLong(MediaMetadata.METADATA_KEY_DURATION, (duration * 1000).toLong())
        .apply { cover?.let { putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it) } }
        .build()
    )
    session.setPlaybackState(
      PlaybackState.Builder()
        .setActions(
          PlaybackState.ACTION_PLAY or
            PlaybackState.ACTION_PAUSE or
            PlaybackState.ACTION_PLAY_PAUSE or
            PlaybackState.ACTION_SKIP_TO_NEXT or
            PlaybackState.ACTION_SKIP_TO_PREVIOUS or
            PlaybackState.ACTION_SEEK_TO
        )
        .setState(
          if (playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED,
          (position * 1000).toLong(),
          if (playing) 1f else 0f,
        )
        .build()
    )
  }

  /** The cover, of the page's own (`data:`) or a signed link of O2's. */
  private fun fetch(from: String) = thread {
    val picture =
      try {
        val bytes =
          if (from.startsWith("data:")) Base64.decode(from.substringAfter(','), Base64.DEFAULT)
          else
            (URL(from).openConnection() as HttpURLConnection).run {
              connectTimeout = 10_000
              readTimeout = 10_000
              inputStream.use { it.readBytes() }
            }
        Phone.smallPicture(bytes, 512)?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }
      } catch (error: Exception) {
        Log.w(Phone.TAG, "cover", error)
        null
      }
    Phone.onMain {
      if (from == artwork && picture != null && session != null) {
        cover = picture
        show()
        if (up) notifications().notify(MusicService.ID, notification())
      }
    }
  }

  private fun notifications() =
    Phone.app.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

  private fun button(icon: Int, name: Int, action: String) =
    Notification.Action.Builder(
        Icon.createWithResource(Phone.app, icon),
        Phone.app.getString(name),
        PendingIntent.getBroadcast(
          Phone.app,
          action.hashCode(),
          Intent(ACTION).setPackage(Phone.app.packageName).putExtra("action", action),
          PendingIntent.FLAG_IMMUTABLE,
        ),
      )
      .build()

  fun notification(): Notification {
    notifications()
      .createNotificationChannel(
        NotificationChannel(CHANNEL, Phone.app.getString(R.string.music), NotificationManager.IMPORTANCE_LOW)
      )
    val open =
      PendingIntent.getActivity(
        Phone.app,
        0,
        Intent(Phone.app, MainActivity::class.java),
        PendingIntent.FLAG_IMMUTABLE,
      )
    return Notification.Builder(Phone.app, CHANNEL)
      .setSmallIcon(R.drawable.ic_notification)
      .setContentTitle(title)
      .setContentText(artist)
      .setLargeIcon(cover)
      .setContentIntent(open)
      .setVisibility(Notification.VISIBILITY_PUBLIC)
      .setCategory(Notification.CATEGORY_TRANSPORT)
      .setOngoing(playing)
      .addAction(button(R.drawable.ic_previous, R.string.previous, "previoustrack"))
      .addAction(
        if (playing) button(R.drawable.ic_pause, R.string.pause, "pause")
        else button(R.drawable.ic_play, R.string.play, "play")
      )
      .addAction(button(R.drawable.ic_next, R.string.next, "nexttrack"))
      .setStyle(
        Notification.MediaStyle()
          .setMediaSession(session?.sessionToken)
          .setShowActionsInCompactView(0, 1, 2)
      )
      .build()
  }

  private fun start() {
    try {
      Phone.app.startForegroundService(Intent(Phone.app, MusicService::class.java))
      running = true
    } catch (error: IllegalStateException) {
      Log.w(Phone.TAG, "No music service", error)
    }
  }

  /** The service is in the foreground. False: the music is over already. */
  fun started(): Boolean {
    up = session != null
    running = up
    return up
  }

  private fun stop() {
    playing = false
    // As in Uploads: one still starting sees by itself that it is over.
    if (up) {
      running = false
      up = false
      Phone.app.stopService(Intent(Phone.app, MusicService::class.java))
    }
    val over = session ?: return
    session = null
    cover = null
    artwork = ""
    Phone.app.unregisterReceiver(unplugged)
    Phone.app.unregisterReceiver(buttons)
    over.isActive = false
    over.release()
  }
}

/** Keeps the app alive while there is something to play. */
class MusicService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    try {
      startForeground(ID, Music.notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
    } catch (error: Exception) {
      Log.w(Phone.TAG, "Not in the foreground", error)
      stopSelf()
      return START_NOT_STICKY
    }
    if (!Music.started()) stopSelf()
    return START_NOT_STICKY
  }

  companion object {
    const val ID = 2
  }
}
