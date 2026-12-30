package es.dabi.o2cloud

import android.app.Application
import android.system.Os
import java.io.File

class CumuloApp : Application() {
  override fun onCreate() {
    super.onCreate()
    // Where Rust and the CLI look for their folders, as on Linux: Android
    // says none. Before any thread of theirs starts.
    val home = filesDir
    Os.setenv("HOME", home.path, true)
    Os.setenv("XDG_CONFIG_HOME", File(home, "config").path, true)
    Os.setenv("XDG_DATA_HOME", File(home, "data").path, true)
    Os.setenv("XDG_CACHE_HOME", cacheDir.path, true)
    Os.setenv("TMPDIR", cacheDir.path, true)
    // The made-up O2 of the tests (scripts/android-sim), which writes this
    // file: `NAME=value` in each line.
    if (BuildConfig.DEBUG) {
      val test = File(home, "test.env")
      if (test.exists()) test.forEachLine { line ->
        val at = line.indexOf('=')
        if (at > 0) Os.setenv(line.substring(0, at), line.substring(at + 1), true)
      }
    }
    Phone.app = this
    // Loads Rust, which finds the variables above.
    System.loadLibrary("o2cloud_app_lib")
    Phone.attach()
  }
}
