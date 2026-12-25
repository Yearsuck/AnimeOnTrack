package com.animeontrack.app

import android.graphics.Color
import android.content.res.Configuration
import android.graphics.drawable.ColorDrawable
import android.os.Bundle
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  private var appWebView: WebView? = null

  override fun onWebViewCreate(webView: WebView) {
    appWebView = webView
    // The page tells us its theme so the system-bar strips match it.
    webView.addJavascriptInterface(object {
      @JavascriptInterface
      fun setLight(light: Boolean) = runOnUiThread { paintSystemBars(light) }
    }, "AotBars")
  }

  // Strips behind the system bars: --surface of the light theme or --bg of the dark one.
  private fun paintSystemBars(light: Boolean) {
    window.setBackgroundDrawable(ColorDrawable(Color.parseColor(if (light) "#ffffff" else "#0b1521")))
    WindowCompat.getInsetsController(window, window.decorView).apply {
      isAppearanceLightStatusBars = light
      isAppearanceLightNavigationBars = light
    }
  }

  // Reached when back has nothing left to close. Never finish: Tauri's plugins
  // stay bound to the first activity, so a second one in the same process hangs
  // on "loading". Leaving the app in the background is also what Android 12+
  // does for a launcher activity.
  @Deprecated("Called by Tauri's back callback")
  override fun onBackPressed() {
    moveTaskToBack(true)
  }

  // fontScale is in configChanges (no recreation, see above), so follow it here.
  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    appWebView?.settings?.textZoom = (newConfig.fontScale * 100).toInt()
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)

    // Dark until the page reports its theme
    paintSystemBars(false)

    // Apply system-bar, display-cutout, and IME (keyboard) insets so inputs stay visible
    ViewCompat.setOnApplyWindowInsetsListener(findViewById(android.R.id.content)) { v, insets ->
      val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
      val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
      val bottom = maxOf(bars.bottom, ime.bottom)
      v.setPadding(bars.left, bars.top, bars.right, bottom)
      // The page hides its tab bar while typing (mobile.css).
      appWebView?.evaluateJavascript(
        "document.documentElement.toggleAttribute('data-ime', ${ime.bottom > 0})",
        null
      )
      WindowInsetsCompat.CONSUMED
    }
  }
}
