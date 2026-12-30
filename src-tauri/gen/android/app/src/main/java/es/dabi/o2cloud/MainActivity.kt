package es.dabi.o2cloud

import android.content.res.Configuration
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.view.ViewGroup
import android.webkit.JavascriptInterface
import android.webkit.WebView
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
  }

  override fun onPause() {
    super.onPause()
    Phone.inSight(false)
  }

  override fun onDestroy() {
    if (Phone.activity === this) Phone.activity = null
    super.onDestroy()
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
