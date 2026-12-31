package org.openplayer.app;

import android.app.ActivityManager;
import android.content.Context;
import android.os.Looper;
import android.os.Handler;

import androidx.media3.common.AudioAttributes;
import androidx.media3.common.C;
import androidx.media3.common.Format;
import androidx.media3.common.MimeTypes;
import androidx.media3.common.audio.AudioProcessor;
import androidx.media3.exoplayer.audio.AudioOffloadSupport;
import androidx.media3.exoplayer.audio.AudioSink;
import androidx.media3.exoplayer.audio.DefaultAudioSink;
import androidx.media3.exoplayer.audio.ForwardingAudioSink;
import androidx.media3.exoplayer.trackselection.DefaultTrackSelector;
import androidx.media3.exoplayer.DefaultLoadControl;
import androidx.media3.exoplayer.DefaultRenderersFactory;
import androidx.media3.exoplayer.ExoPlaybackException;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.ForwardingRenderer;
import androidx.media3.exoplayer.Renderer;
import androidx.media3.exoplayer.text.TextOutput;
import androidx.media3.exoplayer.video.VideoRendererEventListener;
import androidx.media3.exoplayer.video.MediaCodecVideoRenderer;
import androidx.media3.exoplayer.mediacodec.MediaCodecSelector;
import androidx.media3.exoplayer.mediacodec.MediaCodecInfo;


import java.util.ArrayList;

/** Real-time media takes a native path to the SurfaceView. */
@androidx.annotation.OptIn(markerClass = {
        androidx.media3.common.util.UnstableApi.class,
        androidx.media3.common.util.ExperimentalApi.class
})
final class Playback extends DefaultRenderersFactory {
    static final int AUDIO_DELAY_LIMIT_MS=2_000;
    private volatile int delayMs;
    private volatile int audioOffsetMs;
    private boolean softwareAudio;
    private HeadPose pose;
    private HeadphoneAudio headphones;
    private GraphicEqualizer graphic;
    private RestoreProcessor restoration;
    private DynamicsProcessor dynamics;
    void selectedTracks(androidx.media3.common.Tracks tracks){if(dynamics!=null)dynamics.tracks(tracks);}
    void metadata(androidx.media3.common.Metadata metadata){if(dynamics!=null)dynamics.metadata(metadata);}
    private GainSink gain;
    private boolean boostSound;
    boolean gainAvailable(){return gain!=null&&gain.available();}
    void gain(int percent){if(gain!=null)gain.level(percent);}
    String enhancement(){return restoration==null?"":restoration.description();}
    private int speakerCap;
    private boolean stereoRecovery;
    private int frameTiming = Options.DEVICE_TIMING;

    Playback(Context context) {
        super(context);
        setEnableDecoderFallback(true);
        softwareAudio = Options.index(context,"audioMode",0,2) == 1;
        if (Options.index(context,"videoMode",0,2) == 1) {
            setMediaCodecSelector((mime, secure, tunneled) -> {
                ArrayList<MediaCodecInfo> decoders = new ArrayList<>(
                        MediaCodecSelector.DEFAULT.getDecoderInfos(mime, secure, tunneled));
                if (mime.startsWith("video/")) {
                    decoders.sort((a,b) -> Boolean.compare(b.softwareOnly, a.softwareOnly));
                }
                return decoders;
            });
        }
    }

    int delay() { return delayMs; }
    void delay(int ms) { delayMs = Math.max(-600_000, Math.min(600_000, ms)); }

    // Leave the device audio clock untouched, including compressed surround
    // passthrough. Positive audio delay advances the picture and its captions.
    int audioDelay() { return audioOffsetMs; }
    void audioDelay(int ms) { audioOffsetMs = Math.max(-AUDIO_DELAY_LIMIT_MS, Math.min(AUDIO_DELAY_LIMIT_MS,ms)); }
    long captionTimeMs(long playbackMs) { return playbackMs + audioOffsetMs - delayMs; }

    String frameTiming() { return Options.FRAME_TIMING[frameTiming]; }

    /** Keep source timestamps, including two frames scheduled on the same display refresh.
     * Seek preroll, end-of-stream and an absent surface are still handled by Media3.
     * The OS compositor decides which submitted buffers reach the physical panel. */
    static final class SourceRenderer extends MediaCodecVideoRenderer {
        SourceRenderer(MediaCodecVideoRenderer.Builder builder) {
            super(builder.experimentalSetLateThresholdToDropDecoderInputUs(C.TIME_UNSET));
        }
        @Override protected boolean shouldDropOutputBuffer(long earlyUs, long elapsedUs, boolean last) {
            return false;
        }
        @Override protected boolean shouldDropBuffersToKeyframe(long earlyUs, long elapsedUs, boolean last) {
            return false;
        }
        @Override protected boolean shouldSkipBuffersWithIdenticalReleaseTime() {
            return false;
        }
    }

    @Override protected void buildVideoRenderers(Context context, int mode, MediaCodecSelector selector,
            boolean fallback, Handler handler, VideoRendererEventListener listener,
            long joining, ArrayList<Renderer> renderers) {
        int first = renderers.size();
        if (frameTiming == Options.KEEP_FRAMES) {
            // Our video codecs use MediaCodec. The optional native extension handles audio.
            renderers.add(new SourceRenderer(new MediaCodecVideoRenderer.Builder(context)
                    .setCodecAdapterFactory(getCodecAdapterFactory())
                    .setMediaCodecSelector(selector)
                    .setAllowedJoiningTimeMs(joining)
                    .setEnableDecoderFallback(fallback)
                    .setEventHandler(handler)
                    .setEventListener(listener)
                    .setMaxDroppedFramesToNotify(MAX_DROPPED_VIDEO_FRAME_COUNT_TO_NOTIFY)));
        } else {
            super.buildVideoRenderers(context,mode,selector,fallback,handler,listener,joining,renderers);
        }
        for (int i=first; i<renderers.size(); i++) {
            renderers.set(i,new ForwardingRenderer(renderers.get(i)) {
                @Override public void render(long positionUs,long elapsedUs) throws ExoPlaybackException {
                    super.render(positionUs + audioOffsetMs * 1000L,elapsedUs);
                }
                @Override public long getDurationToProgressUs(long positionUs,long elapsedUs) {
                    return super.getDurationToProgressUs(positionUs + audioOffsetMs * 1000L,elapsedUs);
                }
            });
        }
    }

    @Override protected void buildTextRenderers(Context context, TextOutput output, Looper looper,
                                                 int mode, ArrayList<Renderer> renderers) {
        int first = renderers.size();
        super.buildTextRenderers(context, output, looper, mode, renderers);
        for (int i = first; i < renderers.size(); i++) {
            renderers.set(i, new ForwardingRenderer(renderers.get(i)) {
                @Override public void render(long positionUs, long elapsedRealtimeUs) throws ExoPlaybackException {
                    super.render(positionUs + captionTimeMs(0) * 1000L, elapsedRealtimeUs);
                }
                @Override public long getDurationToProgressUs(long positionUs,long elapsedUs) {
                    return super.getDurationToProgressUs(positionUs + captionTimeMs(0) * 1000L,elapsedUs);
                }
            });
        }
    }

    @Override protected AudioSink buildAudioSink(Context context, boolean enableFloatOutput,
                                                   boolean enableAudioOutputPlaybackParameters) {
        AudioSink original=buildOriginalSink(context,enableFloatOutput,enableAudioOutputPlaybackParameters);
        gain=boostSound&&original!=null?new GainSink(original):null;
        return gain!=null?gain:original;
    }

    private AudioSink buildOriginalSink(Context context,boolean enableFloatOutput,boolean enableAudioOutputPlaybackParameters){
        if (headphones==null && speakerCap==0 && graphic==null && restoration==null && dynamics==null)
            return super.buildAudioSink(context,enableFloatOutput,enableAudioOutputPlaybackParameters);
        final int cap=speakerCap;
        ArrayList<AudioProcessor> processors=new ArrayList<>(2);
        if(headphones!=null)processors.add(headphones);
        else if(cap!=0)processors.add(new SpeakerMix(cap));
        // Apply the same curve to each output channel after any requested downmix.
        if(graphic!=null)processors.add(graphic);
        if(restoration!=null)processors.add(restoration);
        if(dynamics!=null)processors.add(dynamics);
        DefaultAudioSink sink=new DefaultAudioSink.Builder(context)
                .setEnableFloatOutput(false)
                .setEnableAudioOutputPlaybackParameters(enableAudioOutputPlaybackParameters)
                .setAudioProcessors(processors.toArray(new AudioProcessor[0])).build();
        // A custom EQ alone must never force an HDMI stream to be decoded.
        if(headphones==null && cap==0 && restoration==null && dynamics==null)return sink;
        // Headphones and TV speakers need PCM. Preserve compatible encoded
        // tracks within the surround limit for a connected receiver.
        return new ForwardingAudioSink(sink) {
            private boolean allowed(Format f) {
                return MimeTypes.AUDIO_RAW.equals(f.sampleMimeType) ||
                        (restoration==null && dynamics==null && cap>=6 && f.channelCount>0 && f.channelCount<=cap);
            }
            @Override public boolean supportsFormat(Format f) {
                return allowed(f) && super.supportsFormat(f);
            }
            @Override public int getFormatSupport(Format f) {
                return allowed(f)?super.getFormatSupport(f):SINK_FORMAT_UNSUPPORTED;
            }
            @Override public AudioOffloadSupport getFormatOffloadSupport(Format f) {
                return AudioOffloadSupport.DEFAULT_UNSUPPORTED;
            }
        };
    }

    void releasePose() {
        if(pose!=null)pose.close();
        pose=null;
        headphones=null;
        graphic=null;
        restoration=null;
        dynamics=null;
    }

    String customEqualizer() {
        if(graphic==null)return "Custom · Flat";
        return graphic.processing()?"Custom · PCM":"Custom · Inactive";
    }

    String spatial(Signals signals,Context context,ExoPlayer player) {
        return headphones==null?signals.spatial(context,player):headphones.description();
    }

    void recoverStereo() { stereoRecovery=true; }
    boolean stereoRecovery() { return stereoRecovery; }
    boolean softwareAudio() { return softwareAudio; }
    void softwareAudio(boolean enabled) { softwareAudio = enabled; }

    ExoPlayer create(Context context, boolean preview) {
        return create(context,preview,false);
    }

    ExoPlayer create(Context context, boolean preview, boolean localNetwork) {
        frameTiming = preview ? Options.DEVICE_TIMING :
                Options.index(context, "frameTiming", Options.KEEP_FRAMES, Options.FRAME_TIMING.length);
        experimentalSetLateThresholdToDropDecoderInputUs(frameTiming == Options.DEVICE_TIMING
                ? MediaCodecVideoRenderer.DEFAULT_LATE_THRESHOLD_TO_DROP_DECODER_INPUT_US : C.TIME_UNSET);
        boolean tv=Options.television(context);
        boolean direct=tv && Options.tvSound(context)==4 && !stereoRecovery;
        speakerCap=preview?0:stereoRecovery?2:Options.channelLimit(context);
        // For HDMI prefer platform passthrough, with the audio extension
        // available to decode a format the route cannot accept directly.
        setExtensionRendererMode(softwareAudio && !direct ? EXTENSION_RENDERER_MODE_PREFER : EXTENSION_RENDERER_MODE_ON);
        ActivityManager manager = context.getSystemService(ActivityManager.class);
        boolean low = preview || Options.enabled(context,"low",false) || manager.isLowRamDevice() || manager.getMemoryClass() <= 128
                || tv;
        // A custom opsession URI can be classified as local even when its
        // source is another device. Keep reading ahead through Wi-Fi jitter
        // without increasing the byte cap on older TVs.
        DefaultLoadControl.Builder loadControl = new DefaultLoadControl.Builder();
        if (localNetwork) {
            loadControl.setBufferDurationsMsForLocalPlayback(4000, 18000, 350, 1200)
                    .setBufferDurationsMsForStreaming(4000, 18000, 350, 1200);
        } else {
            loadControl.setBufferDurationsMsForLocalPlayback(1000, 7000, 60, 500)
                    .setBufferDurationsMsForStreaming(2500, 15000, 350, 900);
        }
        DefaultLoadControl buffers = loadControl
                .setTargetBufferBytes((low ? 16 : 24) * 1024 * 1024)
                .setBackBuffer(0, false)
                .setPrioritizeTimeOverSizeThresholdsForLocalPlayback(false).build();
        releasePose();
        boostSound=!preview&&Options.enabled(context,"boostSound",false);
        graphic=preview?null:GraphicEqualizer.selected(context);
        restoration=preview||direct?null:RestoreProcessor.selected(context);
        dynamics=preview||direct?null:DynamicsProcessor.selected(context);
        int mode=Options.spatial(context);
        if (!tv && !preview && (mode==1 || mode==2)) {
            if(mode==2)pose=new HeadPose(context);
            headphones=new HeadphoneAudio(pose);
        }
        AudioAttributes attributes = new AudioAttributes.Builder()
                .setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE)
                .setSpatializationBehavior(mode==0 && speakerCap!=2
                        ? C.SPATIALIZATION_BEHAVIOR_AUTO : C.SPATIALIZATION_BEHAVIOR_NEVER).build();
        try {
            ExoPlayer.Builder builder=new ExoPlayer.Builder(context, this)
                    .setLoadControl(buffers)
                    .setWakeMode(preview ? C.WAKE_MODE_NONE : C.WAKE_MODE_NETWORK)
                    .setAudioAttributes(attributes, !preview||Options.enabled(context,"previewSound",true))
                    .setHandleAudioBecomingNoisy(Options.enabled(context,"noisy",true))
                    .setVideoChangeFrameRateStrategy(Options.index(context,"refresh",0,3)==2 ?
                            C.VIDEO_CHANGE_FRAME_RATE_STRATEGY_OFF : C.VIDEO_CHANGE_FRAME_RATE_STRATEGY_ONLY_IF_SEAMLESS);
            if (headphones!=null) {
                DefaultTrackSelector selector=new DefaultTrackSelector(context);
                selector.setParameters(selector.buildUponParameters().setConstrainAudioChannelCountToDeviceCapabilities(false));
                builder.setTrackSelector(selector);
            }
            return builder.build();
        } catch (RuntimeException error) {
            releasePose();
            throw error;
        }
    }

}
