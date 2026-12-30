package es.dabi.o2cloud

import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import android.view.ViewGroup
import android.webkit.JavascriptInterface
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.Keep
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import kotlin.math.roundToInt
import org.json.JSONObject

class MainActivity : TauriActivity() {
  /** The app's page, once Tauri has made it. */
  var page: WebView? = null
    private set

  @Volatile private var insets = "{}"
  private var theme = "auto"

  // One of each at a time: who waits for it.
  private var photosPicked: ((List<Uri>) -> Unit)? = null
  private var filesPicked: ((List<Uri>) -> Unit)? = null
  private var permissionsAnswered: (() -> Unit)? = null

  private val photoPicker =
    registerForActivityResult(ActivityResultContracts.PickMultipleVisualMedia()) { chosen ->
      photosPicked.also { photosPicked = null }?.invoke(chosen)
    }
  private val filePicker =
    registerForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { chosen ->
      filesPicked.also { filesPicked = null }?.invoke(chosen)
    }
  private val permissions =
    registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
      permissionsAnswered.also { permissionsAnswered = null }?.invoke()
    }

  override fun onCreate(savedInstanceState: Bundle?) {
    Phone.activity = this
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    Stand.leave()
    Phone.windowReady()
    // The page's own «volver» first: out of the viewer, a sheet or a folder.
    // At the start of a tab the app goes behind, and stays as it was.
    onBackPressedDispatcher.addCallback(
      this,
      object : OnBackPressedCallback(true) {
        override fun handleOnBackPressed() {
          val page = page ?: return leave()
          page.evaluateJavascript("!!window.cumuloBack?.()") { handled ->
            if (handled != "true") leave()
          }
        }
      },
    )
  }

  private fun leave() {
    moveTaskToBack(true)
  }

  override fun onResume() {
    super.onResume()
    Phone.activity = this
    Phone.inSight(true)
    if (pageGone) recreate()
  }

  override fun onPause() {
    super.onPause()
    Phone.inSight(false)
  }

  override fun onDestroy() {
    if (Phone.activity === this) Phone.activity = null
    // Android's doing, or taken off the recent ones: what goes up goes on, and
    // the next time there is another. The music went with the page.
    Phone.comesBack = !isFinishing
    silence()
    super.onDestroy()
  }

  private fun silence() = Music.tell(JSONObject().put("state", "none"))

  /** There is nothing left in [page]: another is made, once there is who sees it. */
  private var pageGone = false

  /** False: the page ends as it starts, and trying again won't do. */
  private fun remakePage(crashed: Boolean): Boolean {
    val now = SystemClock.elapsedRealtime()
    if (crashed && now - lastCrash < 30_000) return false
    if (crashed) lastCrash = now
    pageGone = true
    silence()
    if (Phone.visible) recreate()
    return true
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    dress()
    // The web view only looks at the size of the letters as it is made.
    page?.settings?.textZoom = (newConfig.fontScale * 100).roundToInt()
  }

  /** The bars' icons and what shows before the page is drawn: light or dark,
   * as the system goes or as chosen in the app. */
  private fun dress() {
    val system = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
    val dark = if (theme == "auto") system == Configuration.UI_MODE_NIGHT_YES else theme == "dark"
    val style =
      if (dark) SystemBarStyle.dark(Color.TRANSPARENT)
      else SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT)
    enableEdgeToEdge(style, style)
    page?.setBackgroundColor(getColor(if (dark) R.color.background_dark else R.color.background_light))
  }

  override fun onWebViewCreate(webView: WebView) {
    page = webView
    dress()
    // Once it has wry's own.
    webView.post { webView.webViewClient = Careful(webView.webViewClient, ::remakePage) }
    webView.overScrollMode = WebView.OVER_SCROLL_NEVER
    webView.addJavascriptInterface(Page(), "cumuloPhone")
    if (BuildConfig.DEBUG) WebView.setWebContentsDebuggingEnabled(true)
    ViewCompat.setOnApplyWindowInsetsListener(webView) { view, all ->
      val bars =
        all.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
      val keyboard = all.getInsets(WindowInsetsCompat.Type.ime()).bottom
      // The page is as tall as the keyboard leaves it, so what is being
      // written stays in sight. The bar below is then behind the keyboard.
      val params = view.layoutParams as ViewGroup.MarginLayoutParams
      if (params.bottomMargin != keyboard) {
        params.bottomMargin = keyboard
        view.layoutParams = params
      }
      val scale = view.resources.displayMetrics.density
      insets =
        JSONObject()
          .put("top", bars.top / scale)
          .put("bottom", if (keyboard > 0) 0 else bars.bottom / scale)
          .put("left", bars.left / scale)
          .put("right", bars.right / scale)
          .put("keyboard", keyboard > 0)
          .toString()
      webView.evaluateJavascript("window.cumuloInsets?.($insets)", null)
      // Said to the page: the web view isn't to make room for them again.
      WindowInsetsCompat.CONSUMED
    }
  }

  /**
   * Wry's client, and what wry doesn't see to: Android ends the page's process
   * when it wants its memory, and the whole app with it unless told not to.
   */
  private class Careful(val wry: WebViewClient, val gone: (crashed: Boolean) -> Boolean) : WebViewClient() {
    override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest) =
      wry.shouldInterceptRequest(view, request)

    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) =
      wry.shouldOverrideUrlLoading(view, request)

    override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) =
      wry.onPageStarted(view, url, favicon)

    override fun onPageFinished(view: WebView, url: String) = wry.onPageFinished(view, url)

    override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) =
      wry.onReceivedError(view, request, error)

    override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail) = gone(detail.didCrash())
  }

  private companion object {
    /** When the page last ended by itself. */
    var lastCrash = Long.MIN_VALUE / 2
  }

  /** What the page asks at once, without a round trip (src-ios/android.ts). */
  @Keep
  inner class Page {
    @JavascriptInterface fun insets(): String = insets

    @JavascriptInterface
    fun theme(chosen: String) {
      Phone.onMain {
        theme = chosen
        dress()
      }
    }

    @JavascriptInterface
    fun music(state: String) {
      Phone.onMain { Music.tell(JSONObject(state)) }
    }
  }

  /** `false`: there is another open already. */
  fun pickPhotos(picked: (List<Uri>) -> Unit): Boolean {
    if (photosPicked != null) return false
    photosPicked = picked
    photoPicker.launch(
      PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)
    )
    return true
  }

  fun pickFiles(picked: (List<Uri>) -> Unit): Boolean {
    if (filesPicked != null) return false
    filesPicked = picked
    filePicker.launch(arrayOf("*/*"))
    return true
  }

  fun ask(wanted: Array<String>, answered: () -> Unit): Boolean {
    if (permissionsAnswered != null) return false
    permissionsAnswered = answered
    permissions.launch(wanted)
    return true
  }
}
