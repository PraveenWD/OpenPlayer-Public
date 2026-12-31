package org.openplayer.app;

import android.app.Application;
import android.os.Build;
import androidx.media3.decoder.ffmpeg.FfmpegLibrary;

/** Choose the bundled audio extension before the first renderer is created. */
@androidx.annotation.OptIn(markerClass = androidx.media3.common.util.UnstableApi.class)
public final class OpenPlayerApplication extends Application {
    @Override public void onCreate() {
        super.onCreate();
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            FfmpegLibrary.setLibraries("ffmpegJNI26");
        }
    }
}
