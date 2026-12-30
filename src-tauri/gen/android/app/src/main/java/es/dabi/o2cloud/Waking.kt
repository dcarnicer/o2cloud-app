package es.dabi.o2cloud

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.MediaStore
import android.util.Log
import android.view.WindowManager
import androidx.lifecycle.ProcessLifecycleOwner

/**
 * The automatic copy with the app closed (ios_backup.rs): Android opens the
 * app behind when there are new photos, and now and then for what was left.
 * When, it is up to Android; never if the user stopped the app in Ajustes.
 */
object Waking {
  /** A photo or a video has come into the phone. */
  private const val NEW = 1
  /** Something was left without sending: with the network it asks for. */
  private const val LEFT = 2
  /** Whatever happens: a photo Android didn't tell of. */
  private const val NOW_AND_THEN = 3

  private const val MINUTE = 60_000L
  private const val HOUR = 60 * MINUTE

  /** What Android has open now: until all are over, the app is kept there. */
  private val open = HashMap<Int, Pair<WakeService, JobParameters>>()
  /** Rust has been told, and hasn't said it is done. */
  private var told = false

  private fun jobs() = Phone.app.getSystemService(Context.JOB_SCHEDULER_SERVICE) as JobScheduler

  private fun remembered() = Phone.app.getSharedPreferences("waking", Context.MODE_PRIVATE)

  /** Whether the copy is on, from now on. */
  fun want(on: Boolean) = Phone.onMain {
    remembered().edit().putBoolean("on", on).apply()
    if (on) plan() else listOf(NEW, LEFT, NOW_AND_THEN).forEach { jobs().cancel(it) }
  }

  private fun job(id: Int) = JobInfo.Builder(id, ComponentName(Phone.app, WakeService::class.java))

  private fun ask(job: JobInfo) {
    try {
      if (jobs().schedule(job) != JobScheduler.RESULT_SUCCESS) Log.w(Phone.TAG, "Job ${job.id} refused")
    } catch (error: Exception) {
      Log.w(Phone.TAG, "Job ${job.id}", error)
    }
  }

  /**
   * Ask for the next times. One of [NEW] is only good for once ([again]: the
   * last one is ending, though Android has it still): asked for before that
   * one is over, what comes into the phone meanwhile isn't missed.
   */
  fun plan(again: Boolean = false) {
    if (!remembered().getBoolean("on", false)) return
    if (again || jobs().getPendingJob(NEW) == null) {
      val media = { address: Uri ->
        JobInfo.TriggerContentUri(address, JobInfo.TriggerContentUri.FLAG_NOTIFY_FOR_DESCENDANTS)
      }
      ask(
        job(NEW)
          .addTriggerContentUri(media(MediaStore.Images.Media.EXTERNAL_CONTENT_URI))
          .addTriggerContentUri(media(MediaStore.Video.Media.EXTERNAL_CONTENT_URI))
          // Several in a row go together; a long day of them, not at the end.
          .setTriggerContentUpdateDelay(10_000)
          .setTriggerContentMaxDelay(5 * MINUTE)
          .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
          .build()
      )
    }
    if (jobs().getPendingJob(NOW_AND_THEN) == null) {
      ask(
        job(NOW_AND_THEN)
          .setPeriodic(8 * HOUR)
          .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
          .setPersisted(true)
          .build()
      )
    }
  }

  /** Android has opened the app for [params]. False: there is nothing to wait for. */
  fun start(service: WakeService, params: JobParameters): Boolean {
    // In sight it looks by itself: only told that there is something to see.
    if (Phone.visible) {
      Phone.tell(Phone.IN_SIGHT)
      if (params.jobId == NEW) Phone.onMainLater { plan(again = true) }
      return false
    }
    open[params.jobId] = service to params
    if (Phone.listening) tell() else Stand.start()
    return true
  }

  private fun tell() {
    if (told) return
    told = true
    Phone.tell(Phone.WOKEN)
  }

  /** Rust listens from now on: it was started for this. */
  fun listening() = Phone.onMain { if (open.isNotEmpty()) tell() }

  /** Android wants [params] back, done or not. True: to be tried again. */
  fun stop(params: JobParameters): Boolean {
    open.remove(params.jobId) ?: return false
    if (open.isEmpty() && told) {
      told = false
      Phone.tell(Phone.ASLEEP)
      rest()
    }
    if (params.jobId == NEW) plan(again = true)
    if (params.jobId != LEFT) left()
    return params.jobId == LEFT
  }

  /**
   * Rust is done. [whole]: nothing was left. [mobile]: what was left may go
   * with mobile data.
   */
  fun over(whole: Boolean, mobile: Boolean) = Phone.onMain {
    told = false
    val ended = open.toMap()
    open.clear()
    remembered().edit().putBoolean("mobile", mobile).apply()
    plan(again = NEW in ended)
    if (whole) jobs().cancel(LEFT) else if (LEFT !in ended) left()
    for ((id, one) in ended) {
      val (service, params) = one
      // Tried again, Android waits longer each time, up to some hours.
      service.jobFinished(params, !whole && id == LEFT)
    }
    rest()
  }

  /** What couldn't be sent is for another time. */
  private fun left() {
    if (jobs().getPendingJob(LEFT) != null) return
    val mobile = remembered().getBoolean("mobile", false)
    ask(
      job(LEFT)
        .setMinimumLatency(15 * MINUTE)
        .setBackoffCriteria(15 * MINUTE, JobInfo.BACKOFF_POLICY_EXPONENTIAL)
        .setRequiredNetworkType(if (mobile) JobInfo.NETWORK_TYPE_ANY else JobInfo.NETWORK_TYPE_UNMETERED)
        .setPersisted(true)
        .build()
    )
  }

  // ---------- What only the user can do ----------

  private const val CHANNEL = "copy"
  private const val NOTICE = 3

  private fun notices() =
    Phone.app.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

  /** O2 wants the SMS: the copy waits for it, and says so once a day. */
  fun askToEnter() {
    val now = System.currentTimeMillis()
    if (now - remembered().getLong("asked", 0) < 24 * HOUR) return
    remembered().edit().putLong("asked", now).apply()
    val text = { id: Int -> Phone.app.getString(id) }
    notices()
      .createNotificationChannel(
        NotificationChannel(CHANNEL, text(R.string.copy), NotificationManager.IMPORTANCE_DEFAULT)
      )
    val open =
      PendingIntent.getActivity(
        Phone.app,
        0,
        Intent(Phone.app, MainActivity::class.java),
        PendingIntent.FLAG_IMMUTABLE,
      )
    notices()
      .notify(
        NOTICE,
        Notification.Builder(Phone.app, CHANNEL)
          .setSmallIcon(R.drawable.ic_notification)
          .setContentTitle(text(R.string.copy_stopped))
          .setContentText(text(R.string.copy_enter))
          .setContentIntent(open)
          .setAutoCancel(true)
          .build(),
      )
  }

  /** The user is here: the app says it itself. */
  fun inSight() {
    remembered().edit().remove("asked").apply()
    notices().cancel(NOTICE)
  }

  /** Nothing keeps the app there: what goes up stops well, before Android stops it. */
  private fun rest() {
    if (!Phone.visible && !Uploads.kept()) Phone.tell(Phone.CUT)
  }
}

class WakeService : JobService() {
  override fun onStartJob(params: JobParameters): Boolean = Waking.start(this, params)

  override fun onStopJob(params: JobParameters): Boolean = Waking.stop(params)
}

/** The phone starts, or the app is another version: [Waking.plan] isn't kept. */
class StartReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    if (intent.action in listOf(Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED)) Waking.plan()
  }
}

/**
 * What Tauri starts with when Android opens the app behind: it asks an
 * activity for the app's folders, and there is none. This one is never shown,
 * nor does Android know of it: it only has what is asked of it. Once the app
 * has its window (`MainActivity`), it goes.
 */
@SuppressLint("Registered")
class Stand private constructor() : TauriActivity() {
  init {
    // Not the application's own: an activity leaves things in it.
    attachBaseContext(Phone.app.createConfigurationContext(Phone.app.resources.configuration))
    id = hashCode()
  }

  override fun getApplicationContext(): Context = Phone.app

  override fun getIntent() = Intent()

  override fun getLocalClassName() = "Stand"

  override fun getWindowManager() = Phone.app.getSystemService(Context.WINDOW_SERVICE) as WindowManager

  companion object {
    @SuppressLint("StaticFieldLeak") private var there: Stand? = null

    /** Start Rust as the first activity does. Once: the rest find it going. */
    fun start() {
      if (there != null || Phone.activity != null) return
      val stand = Stand()
      there = stand
      Rust.onCreate(stand)
      ProcessLifecycleOwner.get().lifecycle.addObserver(WryLifecycleObserver)
    }

    /** There is a real one. */
    fun leave() {
      val stand = there ?: return
      there = null
      Rust.onDestroy(stand)
      Rust.onWebviewDestroy(stand, "")
    }
  }
}
