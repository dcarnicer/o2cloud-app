package es.dabi.o2cloud

import android.annotation.SuppressLint
import android.app.Dialog
import android.content.Context
import android.content.res.Configuration
import android.graphics.Bitmap
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.inputmethod.InputMethodManager
import android.webkit.CookieManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.LinearLayout
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.webkit.CookieManagerCompat
import androidx.webkit.WebViewFeature
import com.google.android.material.appbar.MaterialToolbar
import org.json.JSONArray
import org.json.JSONObject

/**
 * The service's web login (ios_login.rs), in a web view of its own. It starts
 * hidden: while Telefónica remembers the user, the service gives a new
 * session with nothing to type; otherwise it is shown for the phone number
 * and the SMS.
 *
 * Android's web views keep their cookies on disk between runs, those without
 * an end included: nothing more has to be kept of the sign-in, as on iOS.
 */
object Login {
  private val SESSION = listOf("JSESSIONID", "validationKey")

  private class Attempt(val web: WebView, val url: String, val host: String) {
    /** `https://host/`, where the service's cookies are. */
    val site = url.split('/').take(3).joinToString("/") + "/"
    var dialog: Dialog? = null
    @Volatile var closed = false
    @Volatile var loading = true
    @Volatile var at = ""
    @Volatile var failure: String? = null
  }

  /** Touched on the main thread; `poll` reads it from any. */
  @Volatile private var current: Attempt? = null

  private class Watch(private val attempt: () -> Attempt?) : WebViewClient() {
    override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) {
      attempt()?.apply {
        at = url
        loading = true
        failure = null
      }
    }

    override fun onPageFinished(view: WebView, url: String) {
      attempt()?.apply {
        at = url
        loading = false
      }
    }

    /** Also a page that changes its address by itself. */
    override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
      attempt()?.at = url
    }

    override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
      if (request.isForMainFrame) attempt()?.failure = error.description.toString()
    }

    /** Only pages: a login doesn't open other apps. */
    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean =
      request.url.scheme !in listOf("https", "http")

    /** Android took the page's memory: as if closed, and not the whole app. */
    override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
      attempt()?.closed = true
      return true
    }
  }

  /**
   * Start a login at [url], hidden. The session cookies [host] has from the
   * last one go first, so that the ones seen are this login's.
   */
  @SuppressLint("SetJavaScriptEnabled")
  fun start(url: String, host: String) = Phone.onMain {
    finish()
    val activity = Phone.activity
    // Behind, with no window (Waking.kt), it is in none.
    val web = WebView(activity ?: Phone.app)
    val attempt = Attempt(web, url, host)
    current = attempt
    web.settings.javaScriptEnabled = true
    web.settings.domStorageEnabled = true
    web.webViewClient = Watch { current?.takeIf { it === attempt } }
    // Behind the app's page: a web view in no window doesn't run as it
    // should. Nor is it there for a screen reader or a keyboard.
    web.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
    web.isFocusable = false
    activity
      ?.findViewById<ViewGroup>(android.R.id.content)
      ?.addView(web, 0, ViewGroup.LayoutParams(MATCH_PARENT, MATCH_PARENT))
    forgetSession(attempt)
    web.loadUrl(url)
  }

  /** The cookies seen at [site], with where each one is good. */
  private fun cookies(attempt: Attempt): List<Map<String, String>> {
    val manager = CookieManager.getInstance()
    // Those of a path are only told for it.
    val pages = listOf(attempt.site, "${attempt.site}sapi/", "${attempt.site}ui/")
    val whole = WebViewFeature.isFeatureSupported(WebViewFeature.GET_COOKIE_INFO)
    return pages
      .flatMap { page ->
        if (whole) CookieManagerCompat.getCookieInfo(manager, page)
        else manager.getCookie(page).orEmpty().split(';')
      }
      .mapNotNull { text ->
        val parts = text.split(';').map { it.trim() }
        val name = parts[0].substringBefore('=')
        if (name !in SESSION) return@mapNotNull null
        val more =
          parts.drop(1).associate { it.substringBefore('=').lowercase() to it.substringAfter('=', "") }
        mapOf(
          "name" to name,
          "value" to parts[0].substringAfter('=', ""),
          "domain" to (more["domain"]?.ifEmpty { null } ?: attempt.host),
          "path" to (more["path"]?.ifEmpty { null } ?: "/"),
          "whole" to (more["domain"].orEmpty()),
        )
      }
      .distinct()
  }

  private fun forgetSession(attempt: Attempt) {
    val manager = CookieManager.getInstance()
    for (cookie in cookies(attempt)) {
      val gone = "${cookie["name"]}=; Max-Age=0; Path=${cookie["path"]}"
      manager.setCookie(attempt.site, gone)
      cookie["whole"]?.ifEmpty { null }?.let { manager.setCookie(attempt.site, "$gone; Domain=$it") }
    }
  }

  /** How it is, as `Snapshot` reads it (ios_login.rs). From any thread. */
  fun poll(): String {
    val attempt = current ?: return "{}"
    val cookies = JSONArray()
    for (cookie in cookies(attempt)) {
      cookies.put(JSONObject(cookie.filterKeys { it in listOf("name", "value", "domain") }))
    }
    return JSONObject()
      .put("closed", attempt.closed)
      .put("loading", attempt.loading)
      .put("url", attempt.at)
      .put("failure", attempt.failure ?: JSONObject.NULL)
      .put("cookies", cookies)
      .toString()
  }

  /** Show it over the app, for the user to go on with it. */
  @SuppressLint("ClickableViewAccessibility")
  fun show(title: String) = Phone.onMain {
    val attempt = current ?: return@onMain
    val activity = Phone.activity ?: return@onMain
    if (attempt.dialog != null) return@onMain
    val web = attempt.web
    (web.parent as? ViewGroup)?.removeView(web)
    web.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
    web.isFocusable = true
    web.isFocusableInTouchMode = true

    val dialog = Dialog(activity, R.style.Theme_Cumulo_Login)
    val bar =
      MaterialToolbar(activity).apply {
        this.title = title
        setNavigationIcon(R.drawable.ic_close)
        setNavigationContentDescription(R.string.cancel)
        setNavigationOnClickListener { dialog.cancel() }
        // A page that didn't load (no network for a moment) is loaded again.
        menu
          .add(R.string.reload)
          .setIcon(R.drawable.ic_reload)
          .setShowAsActionFlags(android.view.MenuItem.SHOW_AS_ACTION_ALWAYS)
          .setOnMenuItemClickListener {
            if (web.url.isNullOrEmpty()) web.loadUrl(attempt.url) else web.reload()
            true
          }
      }
    val whole =
      LinearLayout(activity).apply {
        orientation = LinearLayout.VERTICAL
        setBackgroundColor(ContextCompat.getColor(activity, R.color.background))
        addView(bar, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        addView(web, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
      }
    ViewCompat.setOnApplyWindowInsetsListener(whole) { view, insets ->
      val taken =
        insets.getInsets(
          WindowInsetsCompat.Type.systemBars() or
            WindowInsetsCompat.Type.displayCutout() or
            WindowInsetsCompat.Type.ime()
        )
      view.setPadding(taken.left, taken.top, taken.right, taken.bottom)
      WindowInsetsCompat.CONSUMED
    }
    // A web view that was in another window needs to be told to take the
    // keyboard.
    web.setOnTouchListener { view, event ->
      if (event.action == MotionEvent.ACTION_DOWN && !view.hasFocus()) view.requestFocus()
      false
    }
    dialog.setContentView(whole)
    dialog.window?.let {
      WindowCompat.setDecorFitsSystemWindows(it, false)
      val night =
        activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK ==
          Configuration.UI_MODE_NIGHT_YES
      WindowCompat.getInsetsController(it, it.decorView).apply {
        isAppearanceLightStatusBars = !night
        isAppearanceLightNavigationBars = !night
      }
    }
    dialog.setOnCancelListener { attempt.closed = true }
    attempt.dialog = dialog
    dialog.show()
    web.requestFocus()
  }

  /** It worked: to disk now, not when the web view sees fit. */
  fun keep() = Phone.onMain { CookieManager.getInstance().flush() }

  private fun finish() {
    val attempt = current ?: return
    current = null
    val web = attempt.web
    (web.context.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager)
      .hideSoftInputFromWindow(web.windowToken, 0)
    attempt.dialog?.dismiss()
    (web.parent as? ViewGroup)?.removeView(web)
    web.stopLoading()
    web.destroy()
  }

  fun end() = Phone.onMain { finish() }

  /** Forget Telefónica's sign-in too: the user logged out. */
  fun forget() = Phone.onMain {
    CookieManager.getInstance().apply {
      removeAllCookies(null)
      flush()
    }
  }
}
