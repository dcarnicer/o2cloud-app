# Rust finds `Phone` by its name (src-tauri/src/phone_android.rs).
-keep class es.dabi.o2cloud.Phone {
  native <methods>;
  public static *** call(...);
  public static *** smallPicture(...);
}
# And the page, what MainActivity gives it.
-keepclassmembers class es.dabi.o2cloud.MainActivity$Page {
  @android.webkit.JavascriptInterface <methods>;
}
