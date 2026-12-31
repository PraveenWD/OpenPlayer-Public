package org.openplayer.app;

import android.app.Activity;
import android.content.Context;
import android.media.AudioFormat;
import android.media.AudioManager;
import android.media.MediaFormat;
import android.media.Spatializer;
import android.os.Build;
import android.view.Display;

import androidx.media3.common.C;
import androidx.media3.common.Format;
import androidx.media3.common.MimeTypes;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.analytics.AnalyticsListener;
import androidx.media3.exoplayer.audio.AudioSink;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/** Keep file metadata, connected display capabilities and the active audio track separate. */
@androidx.annotation.OptIn(markerClass = androidx.media3.common.util.UnstableApi.class)
final class Signals implements AnalyticsListener {
    private AudioSink.AudioTrackConfig sink;
    private Runnable newOutput;
    String videoDecoder = "", audioDecoder = "";
    private volatile boolean dynamic;
    private volatile int transfer = Format.NO_VALUE;

    void attach(ExoPlayer player) {
        player.addAnalyticsListener(this);
        // Runs on the playback thread. Only inspect changes to the codec descriptor.
        player.setVideoFrameMetadataListener(new androidx.media3.exoplayer.video.VideoFrameMetadataListener() {
            private MediaFormat previous;
            @Override public void onVideoFrameAboutToBeRendered(long t, long release, Format track, MediaFormat media) {
                if (media == null || previous == media) return;
                previous = media;
                if (media.containsKey(MediaFormat.KEY_COLOR_TRANSFER)) {
                    transfer = media.getInteger(MediaFormat.KEY_COLOR_TRANSFER);
                }
                dynamic = Build.VERSION.SDK_INT >= 29 && media.containsKey(MediaFormat.KEY_HDR10_PLUS_INFO);
            }
        });
    }

    void onOutputChanged(Runnable listener){newOutput=listener;}

    boolean hasOutput(){return sink!=null;}
    boolean pcmOutput(){return sink!=null && androidx.media3.common.util.Util.isEncodingLinearPcm(sink.encoding);}

    @Override public void onVideoDecoderInitialized(EventTime time, String name, long at, long duration) {
        videoDecoder = name;
    }

    @Override public void onAudioDecoderInitialized(EventTime time, String name, long at, long duration) {
        audioDecoder = name;
    }

    @Override public void onAudioTrackInitialized(EventTime time, AudioSink.AudioTrackConfig config) {
        sink = config;
        if(newOutput!=null)newOutput.run();
    }

    @Override public void onAudioTrackReleased(EventTime time, AudioSink.AudioTrackConfig config) {
        if (sink == config) sink = null;
    }

    @SuppressWarnings("deprecation")
    static int[] supported(Activity host) {
        Display d = host.getWindow().getDecorView().getDisplay();
        if (d == null) return new int[0];
        if (Build.VERSION.SDK_INT >= 34) return d.getMode().getSupportedHdrTypes();
        Display.HdrCapabilities caps = d.getHdrCapabilities();
        return caps == null ? new int[0] : caps.getSupportedHdrTypes();
    }

    static boolean vision(Activity host) {
        for (int type : supported(host)) {
            if (type == Display.HdrCapabilities.HDR_TYPE_DOLBY_VISION) return true;
        }
        return false;
    }

    static String display(Activity host) {
        List<String> names = new ArrayList<>();
        for (int type : supported(host)) {
            switch (type) {
                case Display.HdrCapabilities.HDR_TYPE_DOLBY_VISION: names.add("Dolby Vision"); break;
                case Display.HdrCapabilities.HDR_TYPE_HDR10: names.add("HDR10"); break;
                case Display.HdrCapabilities.HDR_TYPE_HDR10_PLUS: names.add("HDR10+"); break;
                case Display.HdrCapabilities.HDR_TYPE_HLG: names.add("HLG"); break;
            }
        }
        return names.isEmpty() ? "No HDR modes reported" : android.text.TextUtils.join("  ·  ",names);
    }

    static String video(Format format) {
        if (MimeTypes.VIDEO_DOLBY_VISION.equals(format.sampleMimeType)) return "Dolby Vision";
        if (format.colorInfo == null) return "Unspecified";
        int color = format.colorInfo.colorTransfer;
        if (color == C.COLOR_TRANSFER_HLG) return "HDR · HLG";
        if (color == C.COLOR_TRANSFER_ST2084) {
            return format.colorInfo.hdrStaticInfo != null ? "HDR10 · PQ" : "HDR · PQ";
        }
        return color == Format.NO_VALUE ? "Unspecified" : "SDR";
    }

    String videoSignal() {
        if (dynamic) return "HDR10+ metadata";
        if (transfer == MediaFormat.COLOR_TRANSFER_ST2084) return "PQ";
        if (transfer == MediaFormat.COLOR_TRANSFER_HLG) return "HLG";
        return transfer == MediaFormat.COLOR_TRANSFER_SDR_VIDEO ? "SDR" : "";
    }

    static String audio(Format f) {
        String mime = f.sampleMimeType;
        if (MimeTypes.AUDIO_E_AC3_JOC.equals(mime)) return "Dolby Atmos · E-AC-3 JOC";
        if (MimeTypes.AUDIO_TRUEHD.equals(mime)) return "Dolby TrueHD";
        if (MimeTypes.AUDIO_E_AC3.equals(mime)) return "Dolby Digital Plus";
        if (MimeTypes.AUDIO_AC3.equals(mime)) return "Dolby Digital";
        if (MimeTypes.AUDIO_DTS_HD.equals(mime)) return "DTS-HD";
        if (MimeTypes.AUDIO_AAC.equals(mime)) return "AAC";
        return mime == null ? "Audio" : mime.replace("audio/","").toUpperCase(Locale.ROOT);
    }

    String output() {
        if (sink == null) return "Waiting for audio";
        String format;
        switch (sink.encoding) {
            case C.ENCODING_E_AC3_JOC: format = "E-AC-3 JOC"; break;
            case C.ENCODING_DOLBY_TRUEHD: format = "Dolby TrueHD"; break;
            case C.ENCODING_AC3: format = "AC-3"; break;
            case C.ENCODING_E_AC3: format = "E-AC-3"; break;
            case C.ENCODING_DTS: format = "DTS"; break;
            case C.ENCODING_DTS_HD: format = "DTS-HD"; break;
            case C.ENCODING_PCM_16BIT: format = "PCM 16-bit"; break;
            case C.ENCODING_PCM_FLOAT: format = "PCM float"; break;
            default: format = "Audio track";
        }
        return format+"  ·  "+Integer.bitCount(sink.channelConfig)+" ch  ·  "+sink.sampleRate+" Hz";
    }

    String spatial(Context host, ExoPlayer player) {
        if (Options.spatial(host)==3) return "Off in player";
        if (Build.VERSION.SDK_INT < 32) return "Managed by device";
        if (sink == null) return "Waiting for audio";
        try {
            return Spatial.describe(host,player,sink);
        } catch (RuntimeException ignored) { return "Unavailable on this output"; }
    }

    @androidx.annotation.RequiresApi(32)
    private static final class Spatial {
        static String describe(Context host, ExoPlayer player, AudioSink.AudioTrackConfig config) {
            AudioManager audio = host.getSystemService(AudioManager.class);
            Spatializer spatial = audio.getSpatializer();
            if (spatial.getImmersiveAudioLevel() == Spatializer.SPATIALIZER_IMMERSIVE_LEVEL_NONE)
                return "Unsupported by device";
            if (!spatial.isAvailable()) return "Unavailable on this output";
            if (!spatial.isEnabled()) return "Off in system settings";
            AudioFormat format = new AudioFormat.Builder().setEncoding(config.encoding)
                    .setSampleRate(config.sampleRate).setChannelMask(config.channelConfig).build();
            return spatial.canBeSpatialized(player.getAudioAttributes().getPlatformAudioAttributes(),format)
                    ? "Enabled · compatible track" : "Unavailable for this track";
        }
    }
}
