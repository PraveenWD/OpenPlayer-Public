-keep class org.openplayer.app.Catalog { native <methods>; }
-keepclassmembers class org.openplayer.app.LocalInterface$Bridge {
    @android.webkit.JavascriptInterface <methods>;
}
-keep class org.openplayer.app.LocalSession { native <methods>; }

-keep class org.openplayer.app.TorrentStream {
    native <methods>;
    static byte[] protect(byte[],boolean);
}
