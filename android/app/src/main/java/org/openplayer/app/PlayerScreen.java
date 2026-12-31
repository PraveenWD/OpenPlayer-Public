package org.openplayer.app;

import android.media.MediaMetadataRetriever;
import android.os.Build;
import android.widget.ImageView;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.drawable.GradientDrawable;
import android.os.SystemClock;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.LayoutInflater;
import android.view.View;
import android.view.MotionEvent;
import androidx.media3.ui.AspectRatioFrameLayout;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.TextView;

import androidx.media3.common.C;
import androidx.media3.common.Format;
import androidx.media3.common.MediaItem;
import androidx.media3.common.text.Cue;
import androidx.media3.common.PlaybackException;
import androidx.media3.common.Player;
import androidx.media3.common.TrackSelectionOverride;
import androidx.media3.common.TrackSelectionParameters;
import androidx.media3.common.Tracks;
import androidx.media3.exoplayer.DecoderCounters;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.PlayerMessage;
import androidx.media3.ui.PlayerView;

import org.json.JSONArray;
import org.json.JSONObject;
import java.util.List;

import java.util.Locale;

@androidx.annotation.OptIn(markerClass = androidx.media3.common.util.UnstableApi.class)
final class PlayerScreen extends MenuPanel implements Player.Listener {
    private static final int VIDEO = C.TRACK_TYPE_VIDEO, AUDIO = C.TRACK_TYPE_AUDIO, TEXT = C.TRACK_TYPE_TEXT, INFO = 101;
    final Catalog.Video item;
    private final long streamTicket;
    private boolean savedStreamTracks;
    private Catalog.Video next;
    private long listId=-1,queuedMovie;
    private long rangeStart=-1,rangeEnd=-1;
    private PlayerMessage rangeMessage;
    private int rangeGeneration;
    private final PlayerView video;
    private final boolean sample;
    private String previewState;
    private int previewBottom;
    void previewBottom(int bottom) {
        previewBottom=Math.max(0,Math.min(1000,bottom));
    }
    boolean isPreview(){return sample;}
    boolean pipMedia(){
        if(sample||ended)return false;
        if(!item.audioOnly)return true;
        return item.id==LocalSession.GUEST && (item.serverMediaId>0
                ? host.server.playbackTicket(item.serverMediaId)>0 : host.session.guest());
    }
    boolean pipReady(){
        return pipMedia()&&player!=null&&player.getPlaybackState()==Player.STATE_READY
                &&player.getPlayerError()==null&&(item.audioOnly||firstFrame);
    }
    String spatialAudio(){return factory.spatial(signals,host,player);}
    String audioOutput(){return signals.output();}
    void previewSound(boolean on){
        if(player==null||!sample)return;
        player.setAudioAttributes(player.getAudioAttributes(),on);
        player.setVolume(on?volume/100f:0f);
    }
    private void finishPreview(){
        post(()->{if(host.player==this)host.cancelPreview();});
    }
    private final int chosenAudio,chosenText;
    private boolean applyChoices;
    private final java.util.Map<Format,JSONObject> streamLabels=new java.util.IdentityHashMap<>();
    private final VideoTracks angles=new VideoTracks();
    private final java.util.Map<JSONObject,String> fileLabels=new java.util.IdentityHashMap<>();
    boolean canPinScene(long ms) {
        return !sample && item.episode>=0 && player!=null && player.isCurrentMediaItemSeekable()
                && ms>=0 && ms<=player.getDuration() && ms<=604800000L;
    }
    private boolean previewStarted, boosting, audioRetried, restoringAudio;
    private boolean sharedReadRetried;
    // Re-arm recovery only after sustained decoding. Repeated failures before
    // playback stabilises must surface instead of spinning in prepare().
    private void sharedPlaybackRecovered() {
        if (host.player==this && player!=null && player.isPlaying())
            sharedReadRetried=false;
    }
    private final Runnable resetSharedRetry=this::sharedPlaybackRecovered;
    private boolean pictureActive, pictureBypassed, watchCredits, firstFrame;
    private long previewEnd;
    private float speed;
    private int clockEpoch;
    private final long skip;
    private TextView badge;
    private boolean resumeAfterBoost;
    private final boolean preservePitch;
    private int resizeMode;
    private final Playback factory;
    private Signals signals;
    private final RefreshRate refreshRate;
    private final MediaClock mediaClock = new MediaClock();
    private final RenderRate renderRate = new RenderRate();

    // Media3 reports buffers handed to the output, not physical display scans.
    // Keep this independent of the source frame rate and display refresh rate.
    static final class RenderRate {
        private long since=-1;
        private int baseline,last;
        private String measured="";
        void reset(){ since=-1;measured=""; }
        String sample(long now,int frames){
            if(since<0||now<since||frames<last||now-since>8000) {
                since=now;baseline=frames;measured="";
            }else if(now-since>=2000){
                measured=String.format(Locale.ROOT,"%.2f fps",1000.0*(frames-baseline)/(now-since));
                since=now;
                baseline=frames;
            }
            last=frames;
            return measured;
        }
    }
    // Read only on existing UI ticks. Sample actual media progress over
    // monotonic time independently of the speed the user requested.
    static final class MediaClock {
        private long start = -1, position;
        private String speed = "";
        void reset() { start=-1; speed=""; }
        String sample(long now,long time) {
            if(start<0 || now<start || time<position) {
                start=now;
                position=time;
                speed="";
            } else if(now-start>=2000) {
                speed=String.format(Locale.ROOT,"%.2f×",(double)(time-position)/(now-start));
                start=now;
                position=time;
            }
            return speed;
        }
    }
    private final Runnable sleepTask=this::onSleepTimer;
    private android.media.audiofx.Equalizer equalizer;
    private int effectSession,equalizerPreset;
    private boolean effectFailed;
    private final float initialBrightness;
    private int lightLevel;
    private float matchedFps;
    private ExoPlayer player;
    private JSONArray captions;
    private JSONArray chapters;
    private android.os.CancellationSignal chapterRead;
    private TrackSelectionParameters preferences;
    private boolean audioInBackground;
    private boolean silentRoom;
    private FrameLayout controls, menu;
    private LoadingRing nativeLoader;
    private LinearLayout panel, transport, heading;
    private TextView elapsed, total, metadata, nextButton, preview, error, offset;
    private Glyph play, audio, subtitles, speaker, unlock;
    private View info;
    private ListeningView listening;
    private boolean locked, interfaceLocked;
    private SeekBar volumeRail;
    private LinearLayout volumeShell;
    private TextView volumeText;
    private View lightButton;
    private static final int LIGHT=102, MOMENTS=103;
    private TextView momentsButton;
    private View panelOrigin;
    private NativeTouch touch;
    private ExoPlayer pausedForOverlay;
    private boolean controlsPaused;
    private int promptGeneration;
    private PictureFilter picture;
    private int boostLevel=100;
    private final int boostFlags;
    private int volume = 100, lastVolume = 100;
    int castFeedbackVolume(){return Math.min(volume,100);}
    private SeekBar seek;
    private ImageView previewPicture;
    private boolean previewBusy;
    private long previewTime = -1;
    private final Runnable previewTask = this::requestPreview;
    private long position, duration, lastWritten;
    private boolean ended, dragging, visible, openCaptions, scrubbing;
    private final Sidecars external;
    private int panelType;
    private final Runnable hideTask = this::hide;
    private final Runnable updateTask = this::tick;
    // The old decoder can reach EOF while a user-selected item is opening on disk.
    private final Runnable advanceTask = ()->{if(!host.changingVideo())advance();};

    PlayerScreen(MainActivity host, Catalog.Video item, JSONArray captions, boolean sample, boolean restart, JSONObject choices) {
        super(host);
        this.item = item;
        streamTicket=item.stream?host.torrent.ticket():0;
        this.captions = captions;
        this.sample = sample;
        chosenAudio=choices.optInt("audio");
        chosenText=sample?-1:StreamInfo.external(choices,captions);
        applyChoices=chosenAudio>0||chosenText>0;
        this.preservePitch=Options.enabled(host,"pitch",true);
        this.skip = Options.skip(host) * 1000L;
        this.speed = sample ? 1 : Options.rate(host);
        resizeMode = sample&&host.frontend!=null ? 1 : Options.index(host,"fit",0,3);
        next = sample ? null : host.library.next(item.id);
        position = sample || restart || (item.serverMediaId==0&&!Options.enabled(host,"resume",true))?0:item.position;
        refreshRate=new RefreshRate(host);
        boostFlags=Options.lightFlags(host);
        initialBrightness=host.getWindow().getAttributes().screenBrightness;
        if(!tv&&!sample){
            float level=initialBrightness;
            if(level<0){
                try {
                    int system=android.provider.Settings.System.getInt(host.getContentResolver(),
                            android.provider.Settings.System.SCREEN_BRIGHTNESS,140);
                    level=system/255f;
                } catch (SecurityException unavailable) { level=.55f; }
            }
            lightLevel=Math.max(3,Math.min(100,Math.round(level*100)));
        }
        if(Options.enabled(host,"volumeSave",false))volume=lastVolume=Math.max(1,Options.index(host,"videoVolume",100,101));
        duration = item.duration;
        factory = new Playback(host);
        setBackgroundColor(Color.BLACK);
        video = (PlayerView) LayoutInflater.from(host).inflate(R.layout.video_surface, this, false);
        ((VideoSurface)video).configure(host,sample);
        video.setUseController(false);
        resize();
        video.setDescendantFocusability(FOCUS_BLOCK_DESCENDANTS);
        video.setFocusable(false);
        video.setClickable(false);
        addView(video);
        external = new Sidecars(host, video, factory);
        // The content frame may resize after rotation or after the decoder
        // reports the video's aspect ratio. Recompute from the final bounds.
        View content = video.findViewById(androidx.media3.ui.R.id.exo_content_frame);
        content.addOnLayoutChangeListener((v, l, t, r, b, oldL, oldT, oldR, oldB) -> {
            if (visible) placeCaptions(dragging || scrubbing);
        });
        setOnClickListener(v -> {
            if (locked) { unlock.setVisibility(unlock.isShown() ? GONE : VISIBLE); return; }
            if (menu != null) closePanel();
            else if (visible) hide();
            else revealFromUser();
        });
        setFocusable(false);
        setOnLongClickListener(v -> startBoost());
        layoutControls();
    }

    @Override protected void onMeasure(int widthSpec,int heightSpec) {
        if(sample&&host.frontend!=null&&video!=null){
            int w=MeasureSpec.getSize(widthSpec),h=MeasureSpec.getSize(heightSpec);
            // Keep the surface behind the title art on a portrait phone. The
            // controls and audio picker remain in the embedded interface.
            int sheetHeight=Math.round(Math.min(h*.54f,w*1.15f));
            int coverHeight=(int)Math.ceil(h*(previewBottom/1000.0));
            video.getLayoutParams().height=h>w?Math.max(sheetHeight,coverHeight):FILL;
        }
        super.onMeasure(widthSpec,heightSpec);
    }

    void prepare(boolean autoplay) {
        if (player != null) return;
        firstFrame=false;
        player = factory.create(host, sample, item.serverMediaId > 0);
        picture=sample||pictureBypassed?null:PictureFilter.selected(host);
        if(picture!=null)picture.light(boostLevel,boostFlags);
        pictureActive=picture!=null;
        if (pictureActive) {
            try { player.setVideoEffects(java.util.Collections.singletonList(picture)); }
            catch (IllegalStateException | UnsupportedOperationException unavailable) {
                pictureActive=false;
                pictureBypassed=true;
                host.toast("Picture filters unavailable. Using original video.");
            }
        }
        if(sample)player.setVolume(Options.enabled(host,"previewSound",true)?Math.min(volume,100)/100f:0f);
        else refreshCastAudio();
        factory.gain(volume);
        signals = new Signals();
        equalizerPreset=sample?0:GraphicEqualizer.preset(host);
        signals.onOutputChanged(()->{
            if (player==null)return;
            if(volume>volumeLimit())setAppVolume(volumeLimit());
            if(volumeRail!=null)volumeRail.setMax(volumeLimit());
            if(equalizerPreset>0 && equalizerPreset!=GraphicEqualizer.CUSTOM)applyEqualizer();
        });
        signals.attach(player);
        video.setPlayer(player);
        player.addListener(this);
        setSpeed(speed);
        player.setSkipSilenceEnabled(!sample&&Options.enabled(host,"silence",false));
        if(!sample&&rangeStart<0&&!host.session.joined()&&Options.index(host,"repeat",0,3)==1)
            player.setRepeatMode(Player.REPEAT_MODE_ONE);
        startSleepTimer();
        String preferred = Options.language(host, "text");
        boolean showCaptions = !sample && chosenText!=-1 && (chosenText!=0||Options.enabled(host,"captions",true));
        if (preferences != null) player.setTrackSelectionParameters(preferences);
        else {
            TrackSelectionParameters.Builder params = player.getTrackSelectionParameters().buildUpon()
                    .setTrackTypeDisabled(AUDIO,false).setTrackTypeDisabled(TEXT,!showCaptions);
            String language = Options.language(host,"audio");
            if (!language.isEmpty()) params.setPreferredAudioLanguage(language);
            int cap=Options.channelLimit(host);
            if(cap>0)params.setMaxAudioChannelCount(cap);
            if (Signals.vision(host)) params.setPreferredVideoMimeType(androidx.media3.common.MimeTypes.VIDEO_DOLBY_VISION);
            if (!sample && Options.enabled(host,"surround",true)) {
                params.setPreferredAudioMimeTypes(androidx.media3.common.MimeTypes.AUDIO_E_AC3_JOC,
                        androidx.media3.common.MimeTypes.AUDIO_TRUEHD);
            }
            if (!preferred.isEmpty() && showCaptions) params.setPreferredTextLanguage(preferred);
            player.setTrackSelectionParameters(params.build());
        }
        external.attach(player);
        if(preferences==null && showCaptions && chosenText< -1)chooseFile(captions.optJSONObject(-chosenText-2));
        else if (preferences == null && showCaptions && chosenText==0 && captions.length() > 0) {
            JSONObject best = preferred.isEmpty() ? captions.optJSONObject(0) : null;
            for (int i=0; !preferred.isEmpty() && i<captions.length(); i++) {
                JSONObject candidate = captions.optJSONObject(i);
                if (candidate != null && preferred.equals(candidate.optString("language"))) { best=candidate; break; }
            }
            if (best != null) chooseFile(best);
        }
        else if (external.active()) {
            for (int i = 0; i < captions.length(); i++) {
                JSONObject track = captions.optJSONObject(i);
                if (track != null && external.matches(track)) chooseFile(track);
            }
        }
        if(item.audioOnly && item.serverMediaId>0)
            player.setTrackSelectionParameters(player.getTrackSelectionParameters().buildUpon().setTrackTypeDisabled(VIDEO,true).build());
        if(streamTicket>0)player.setMediaSource(LocalSession.media(-streamTicket),position);
        else if(item.serverMediaId>0) player.setMediaSource(LocalSession.media(host.server.playbackTicket(item.serverMediaId)), position);
        else if(item.id==LocalSession.GUEST) player.setMediaSource(host.session.media(),position);
        else player.setMediaItem(MediaItem.fromUri(item.uri), position);
        player.setPlayWhenReady(autoplay && !ended && (item.id!=LocalSession.GUEST || item.serverMediaId>0 || streamTicket>0));
        player.prepare();
        reveal();
    }

    void replaceTracks(JSONArray tracks) {
        captions = tracks;
        fileLabels.clear();
        if(host.frontend!=null){publish();return;}
        if (player == null) { openCaptions = true; return; }
        if (menu != null) closePanel();
        showPanel(TEXT);
    }

    List<Cue> activeCues() {
        return external.active() ? external.cues() : player.getCurrentCues().cues;
    }

    private void chooseFile(JSONObject track) {
        if (player == null || track == null) return;
        player.setTrackSelectionParameters(player.getTrackSelectionParameters().buildUpon()
                .clearOverridesOfType(TEXT).setTrackTypeDisabled(TEXT, true).build());
        external.choose(track);
        if (menu != null) closePanel();
    }

    private void persist() {
        if (player == null || ended) return;
        position = Math.max(0, player.getCurrentPosition());
        if (item.serverMediaId > 0) {
            lastWritten = SystemClock.elapsedRealtime();
            if (Options.enabled(host,"resume",true)) host.server.remember(item.serverMediaId, position);
            return;
        }
        if (sample || item.id==LocalSession.GUEST || !Options.enabled(host,"resume",true)) return;
        if (player.getDuration() > 0) duration = player.getDuration();
        if (duration <= 0 || position <= 0) return;
        long time = position, length = duration;
        lastWritten = SystemClock.elapsedRealtime();
        host.work(() -> Catalog.progress(item.id, time, length, false));
    }

    boolean pairedPlayback() {
        return host.player == this && (host.session.connectedInBackground()
                || host.server.keepsClock(item.id) || host.server.playbackTicket(item.serverMediaId) > 0);
    }

    boolean audioRequested() {
        return player != null && !sample && !ended && player.getPlayerError() == null
                && player.getPlayWhenReady() && player.getPlaybackState() != Player.STATE_IDLE;
    }

    void enterBackgroundAudio() {
        if (player == null || audioInBackground || !(PlaybackService.owns(this) || host.keepRoomClock())) return;
        silentRoom = !PlaybackService.owns(this);
        refreshCastAudio();
        if (touch != null) touch.cancel();
        stopBoost();
        removeCallbacks(advanceTask);
        persist();
        setKeepScreenOn(false);
        // Keep the same reader, position and audio track while releasing the video decoder.
        if (!player.getTrackSelectionParameters().disabledTrackTypes.contains(VIDEO)) {
            audioInBackground = true;
            player.setTrackSelectionParameters(player.getTrackSelectionParameters().buildUpon()
                    .setTrackTypeDisabled(VIDEO, true).build());
        }
    }

    private TrackSelectionParameters foregroundTracks() {
        TrackSelectionParameters tracks = player.getTrackSelectionParameters();
        if (!audioInBackground) return tracks;
        audioInBackground = false;
        return tracks.buildUpon().setTrackTypeDisabled(VIDEO, false).build();
    }

    void foregroundPlayback() {
        PlaybackService.end(this);
        if (player == null) return;
        if (audioInBackground) player.setTrackSelectionParameters(foregroundTracks());
        silentRoom = false;
        refreshCastAudio();
        setKeepScreenOn(player.isPlaying());
        publish();
    }

    void backgroundTransport(boolean play) {
        if (!PlaybackService.owns(this) || host.player != this || player == null || ended) return;
        if (play == player.getPlayWhenReady()) return;
        host.server.transport(this, !play);
        player.setPlayWhenReady(play);
    }

    void stopBackground() {
        if (!PlaybackService.owns(this) || host.player != this) return;
        PlaybackService.end(this);
        if (item.serverMediaId > 0 && host.server.playbackTicket(item.serverMediaId) > 0) host.server.leave();
        else host.closePlayer();
    }

    boolean suspendPlayback() {
        forgetOverlayPause();
        if (touch!=null) touch.cancel();
        stopBoost();
        if (player == null) return false;
        boolean resume = player.getPlayWhenReady() && !ended;
        player.pause();
        removeCallbacks(advanceTask);
        persist();
        return resume;
    }

    void resumePlayback() {
        if (player != null && !ended) player.play();
    }

    void release() {
        silentRoom=false;
        PlaybackService.end(this);
        removeCallbacks(resetSharedRetry);
        forgetOverlayPause();
        if (touch!=null) touch.cancel();
        if(listening!=null) listening.update(false,true);
        stopBoost();
        removeCallbacks(sleepTask);
        detachRange();
        if(chapterRead!=null){chapterRead.cancel();chapterRead=null;}
        if(signals!=null)signals.onOutputChanged(null);
        stopEffects();
        refreshRate.reset();
        matchedFps=0;
        android.view.WindowManager.LayoutParams p=host.getWindow().getAttributes();
        if(p.screenBrightness!=initialBrightness){p.screenBrightness=initialBrightness;host.getWindow().setAttributes(p);}
        removeCallbacks(hideTask);
        removeCallbacks(updateTask);
        removeCallbacks(advanceTask);
        removeCallbacks(previewTask);
        if (dragging || scrubbing) {
            dragging = scrubbing = false;
            preview.setVisibility(GONE);
            dismissPreview();
        }
        setKeepScreenOn(false);
        if (player == null) return;
        persist();
        preferences = foregroundTracks();
        external.detach();
        player.removeListener(this);
        video.setPlayer(null);
        player.release();
        factory.releasePose();
        player = null;
    }

    long activeListId(){return listId;}
    boolean canContinueInList(){return !ended&&player!=null&&player.getPlayerError()==null;}

    void followList(long id) {
        if(sample)return;
        JSONObject list=host.library.playlist(id,item.id);
        listId=list==null?-1:id;
        next=list==null?host.library.next(item.id):host.library.following(list,item.id);
        if(player!=null)publish();
    }

    void refreshList(){if(listId>=0)followList(listId);}

    private Catalog.Video movieTarget(long target) {
        if(player==null||host.player!=this||sample||listId>=0||host.session.joined()
                ||item.stream||item.episode>=0||item.audioOnly||item.id==LocalSession.GUEST||item.id<=0
                ||target==item.id||target<=0||target==LocalSession.GUEST
                ||!Options.enabled(host,"nextMovie",false)||Options.index(host,"repeat",0,3)!=0)return null;
        Catalog.Video movie=host.library.find(target);
        return movie!=null&&!movie.stream&&movie.episode<0&&!movie.audioOnly?movie:null;
    }

    void chooseMovie(long origin,long target,boolean play) {
        if(item.id!=origin||host.changingVideo())return;
        Catalog.Video movie=movieTarget(target);
        if(!play)queuedMovie=movie==null?0:movie.id;
        else if(movie!=null)host.restart(movie);
    }

    void nextEpisode(long origin) {
        if(host.player==this && player!=null && !sample && !host.session.joined() && item.id==origin && origin>0 && next!=null)advance();
    }

    private void advance() {
        if(host.player!=this || player==null)return;
        if(next!=null&&listId>=0)host.playList(next,listId);
        else if (next != null) host.restart(next);
        else host.closePlayer();
    }

    @Override public void onPlaybackStateChanged(int state) {
        if (player == null) return;
        if (state == Player.STATE_ENDED && !ended) {
            long endDuration=player.getDuration()>0?player.getDuration():duration;
            if(streamTicket>0&&(!firstFrame&&!item.audioOnly&&!audioInBackground||
                    TorrentStream.interruptedAtEnd(streamTicket,player.getCurrentPosition(),endDuration))){
                // A failed stream read is never a completion or an auto-next.
                post(()->{
                    if(host.player==this&&player!=null&&host.torrent.ticket()==streamTicket){
                        host.toast("Stream interrupted. Resume to try again.");
                        host.closePlayer();
                    }
                });
                return;
            }
            // B may equal the duration. Handle EOF before recording completion or advancing.
            if(rangeStart>=0&&!host.session.busy()){
                player.seekTo(rangeStart);
                publish();
                return;
            }
            ended = true;
            forgetOverlayPause();
            stopBoost();
            if(sample){finishPreview();return;}
            if(item.id==LocalSession.GUEST) {
                if(item.serverMediaId>0)host.server.remember(item.serverMediaId,0);
                post(()->{if(host.player==this)host.closePlayer();});
                return;
            }
            if(host.session.joined()){
                queuedMovie=0;
                host.session.end();
            }
            if (player.getDuration() > 0) duration = player.getDuration();
            long length = duration;
            host.work(() -> Catalog.progress(item.id, 0, length, true));
            if (PlaybackService.owns(this)) {
                post(() -> { if (host.player == this && ended) host.closePlayer(); });
                return;
            }
            if(listId<0&&Options.index(host,"repeat",0,3)==2) {
                Catalog.Video first=item;
                for(Catalog.Row row:host.library.rows)if(row.entries.contains(item)) {first=row.entries.get(0);break;}
                Catalog.Video target=next==null?first:next;
                post(()->{if(player!=null&&ended&&!host.changingVideo())host.restart(target);});
                return;
            }
            if(!watchCredits&&movieTarget(queuedMovie)!=null){
                post(()->{if(ended)chooseMovie(item.id,queuedMovie,true);});
                return;
            }
            if (next == null && (host.frontend==null || host.floating())) { post(advanceTask); return; }
            if (next!=null && !watchCredits && Options.enabled(host,"autonext",true)) {
                // The React countdown tracks media time. Only the native end
                // event advances, including in picture-in-picture.
                post(advanceTask);
                return;
            }
            if(host.frontend!=null) {
                removeCallbacks(sleepTask);
                creditWindow(null);
                host.finishedPlayback();
                publish();
                return;
            }
            if (menu != null) closePanel();
            reveal();
            nextButton.setText(host.getString(R.string.up_next, next.episode));
            nextButton.requestFocus();

        } else if (state == Player.STATE_READY) {
            restoringAudio = false;
            if(streamTicket>0&&host.frontend==null)host.torrent.nativeReady(this);
            applyEqualizer();
            if(rangeStart>=0&&rangeMessage==null)armRange();
            loadChapters();
            if(error!=null)error.setVisibility(GONE);
            if (sample && !previewStarted) {
                previewStarted = true;
                long start = player.isCurrentMediaItemSeekable() && player.getDuration() > 20000
                        ? Math.min(90_000,player.getDuration()/6) : 0;
                previewEnd = start + 12000;
                if (start > 0) player.seekTo(start);
            }
            if (openCaptions) {
                openCaptions = false;
                if (menu != null) closePanel();
                showPanel(TEXT);
            }
        }
        tick();
    }

    @Override public void onRenderedFirstFrame(){
        if(player==null||firstFrame)return;
        firstFrame=true;
        if(host.player==this&&player.isPlaying())host.floatingPolicy(true);
        if (nativeLoader != null) tick();
        else publish();
        loadChapters();
    }

    private void loadChapters(){
        if(sample||item.stream||item.id==LocalSession.GUEST||host.frontend==null||!firstFrame
                ||player==null||chapterRead!=null||chapters!=null
                ||!player.isCurrentMediaItemSeekable()||player.getDuration()<=0)return;
        long length=player.getDuration();
        android.os.CancellationSignal request=new android.os.CancellationSignal();
        chapterRead=request;
        host.thumbnail(()->{
            JSONArray found=Chapters.read(host,item.uri,length,request);
            if(request.isCanceled())return;
            host.runOnUiThread(()->{
                if(chapterRead!=request||player==null||host.player!=this)return;
                chapterRead=null;
                chapters=found;
                if(found.length()>0)publish();
            });
        });
    }

    @Override public void onIsPlayingChanged(boolean playing) {
        if (sharedReadRetried) {
            removeCallbacks(resetSharedRetry);
            if (playing) postDelayed(resetSharedRetry,5000);
        }
        clockEpoch++;
        mediaClock.reset();
        renderRate.reset();
        setKeepScreenOn(playing && !PlaybackService.owns(this));
        if(host.player==this)host.floatingPolicy(playing);
        if (!playing && player != null && !player.getPlayWhenReady()) {
            persist();
            reveal();
        } else if (playing && visible) scheduleHide();
        // A synced resume can arrive with the controls hidden. The WebView
        // still needs that state change to dismiss the paused title.
        tick(true);
    }

    @Override public void onPlayWhenReadyChanged(boolean ready,int reason) {
        PlaybackService.changed(this);
        // A pause during buffering does not change isPlaying.
        if (player != null && player.getPlaybackState() == Player.STATE_BUFFERING) tick(true);
        // A real transport change, audio focus loss or unplug event supersedes our pause.
        if (pausedForOverlay!=null && !boosting &&
                (ready || reason!=Player.PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)) forgetOverlayPause();
    }

    @Override public void onPositionDiscontinuity(Player.PositionInfo from,Player.PositionInfo to,int reason) {
        clockEpoch++;
        mediaClock.reset();
        renderRate.reset();
        if(rangeStart>=0&&reason==Player.DISCONTINUITY_REASON_SEEK
                &&(to.positionMs<rangeStart||to.positionMs>=rangeEnd))clearRange();
    }

    boolean canUsePlaybackTools(long id){
        return host.player==this&&player!=null&&!sample&&!ended&&item.id==id&&id>0&&id!=LocalSession.GUEST
                &&!host.session.busy()&&player.isCurrentMediaItemSeekable()&&player.getDuration()>0;
    }

    boolean canAddMark(long position){
        return position>=0&&position<player.getDuration();
    }

    boolean canManageMoments() {
        return host.frontend==null && !item.stream && item.serverMediaId==0
                && ("content".equals(item.uri.getScheme()) || "file".equals(item.uri.getScheme()))
                && !host.server.engaged() && !host.changingVideo() && canUsePlaybackTools(item.id)
                && player.getPlayerError()==null;
    }

    private void shareWithRoom(long time) {
        if (!canManageMoments() || !canShareMoment(item.id,time)) return;
        FrameLayout active=menu;
        AppPrompt.confirm(host,"Share with room?",
                "Playback will pause at "+Catalog.formatTime(time)+". Paired guests can access this entire file.",
                "Share with room","Cancel",false,()->{
            if (menu!=active || !canManageMoments() || !canShareMoment(item.id,time)) return;
            host.session.shareMoment(item,time);
            if (host.session.busy()) {
                forgetOverlayPause();
                closePanel();
                host.toast("Starting room…");
            }
        });
    }

    // The interval belongs to this video screen. Only its scheduled callback belongs
    // to a decoder, so recovery can attach a new callback without losing A and B.
    private void detachRange(){
        rangeGeneration++;
        if(rangeMessage!=null){rangeMessage.cancel();rangeMessage=null;}
    }

    void clearRange(){
        if(rangeStart<0)return;
        detachRange();
        rangeStart=rangeEnd=-1;
        if(player==null)return;
        if(!host.session.busy()&&Options.index(host,"repeat",0,3)==1)
            player.setRepeatMode(Player.REPEAT_MODE_ONE);
        publish();
    }

    void repeatRange(long start,long end){
        if(!canUsePlaybackTools(item.id)||start<0||end<start||end-start<500||end>player.getDuration())return;
        detachRange();
        rangeStart=start;
        rangeEnd=end;
        player.setRepeatMode(Player.REPEAT_MODE_OFF);
        player.seekTo(start);
        if(rangeMessage==null)armRange();
        publish();
    }

    private void armRange(){
        if(rangeStart<0||rangeMessage!=null)return;
        if(!canUsePlaybackTools(item.id)||rangeEnd>player.getDuration()){clearRange();return;}
        int generation=rangeGeneration;
        rangeMessage=player.createMessage((type,payload)->{
            if(generation!=rangeGeneration||player==null||host.player!=this)return;
            if(host.session.busy()){clearRange();return;}
            player.seekTo(rangeStart);
            publish();
        }).setLooper(player.getApplicationLooper()).setPosition(0,rangeEnd)
                .setDeleteAfterDelivery(false).send();
    }

    @Override public void onPlayerError(PlaybackException problem) {
        if (player == null || host.player != this || host.changingVideo()) return;
        forgetOverlayPause();
        if(sample){finishPreview();return;}
        stopBoost();
        // One re-prepare per interruption on the same paired session.
        // Never resurrect a revoked title or a replaced playback ticket.
        if (!sharedReadRetried && item.serverMediaId>0 && !ended &&
                (problem.errorCode==PlaybackException.ERROR_CODE_IO_UNSPECIFIED ||
                 problem.errorCode==PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED ||
                 problem.errorCode==PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT)) {
            long ticket=host.server.playbackTicket(item.serverMediaId);
            if (ticket>0) {
                sharedReadRetried=true;
                ExoPlayer decoder=player;
                postDelayed(()->{
                    if (host.player==this && player==decoder && !host.changingVideo()
                            && decoder.getPlaybackState()==Player.STATE_IDLE
                            && host.server.playbackTicket(item.serverMediaId)==ticket)
                        decoder.prepare();
                },350);
                return;
            }
        }
        if (PlaybackService.owns(this)) {
            // Only an explicit Stop should end the independent connection.
            post(()->{
                if (PlaybackService.owns(this) && host.player==this && !host.changingVideo())
                    host.closePlayer();
            });
            return;
        }
        boolean audioError = problem.errorCode == PlaybackException.ERROR_CODE_AUDIO_TRACK_INIT_FAILED
                || problem.errorCode == PlaybackException.ERROR_CODE_AUDIO_TRACK_WRITE_FAILED;
        if (problem instanceof androidx.media3.exoplayer.ExoPlaybackException) {
            Format track = ((androidx.media3.exoplayer.ExoPlaybackException)problem).rendererFormat;
            audioError |= track != null && track.sampleMimeType != null && track.sampleMimeType.startsWith("audio/");
        }
        if (!audioError && pictureActive && !pictureBypassed
                && (problem.errorCode==PlaybackException.ERROR_CODE_VIDEO_FRAME_PROCESSING_FAILED
                || problem.errorCode>=4000 && problem.errorCode<5000)) {
            pictureBypassed=true;
            post(()->{
                if(player==null||host.player!=this)return;
                long retryAt=player.getCurrentPosition();
                release();
                position=retryAt;
                host.toast("Picture filters unavailable. Using original video.");
                prepare(true);
            });
            return;
        }
        if (audioError && !audioRetried && !sample) {
            audioRetried = true;
            if (tv)factory.recoverStereo();
            post(() -> restartAudio(tv || !factory.softwareAudio()));
            return;
        }
        setKeepScreenOn(false);
        if (item.stream||item.id==LocalSession.GUEST) {
            host.toast(streamTicket>0?TorrentStream.failure(streamTicket):"Shared title unavailable");
            post(()->{if(host.player==this)host.closePlayer();});
            return;
        }
        host.session.end();
        if (menu != null) closePanel();
        reveal();
        if(host.frontend!=null){publish();return;}
        error.setText(host.getString(R.string.playback_error, problem.getErrorCodeName()));
        error.setVisibility(VISIBLE);
        play.update("play", "Retry");
        publish();
    }

    private void chooseSize(int value){
        if(sample || item.audioOnly || value<0 || value>=Options.FIT.length)return;
        resizeMode=value;
        resize();
        // Keep the selected mode local to this player. A size change must not
        // restart a decoder, seek, change the default, or update the room.
        video.requestLayout();
    }

    private void resize() {
        video.setResizeMode(resizeMode == 1 ? AspectRatioFrameLayout.RESIZE_MODE_ZOOM
                : resizeMode == 2 ? AspectRatioFrameLayout.RESIZE_MODE_FILL : AspectRatioFrameLayout.RESIZE_MODE_FIT);
    }

    private void setSpeed(float rate){
        mediaClock.reset();
        renderRate.reset();
        player.setPlaybackParameters(new androidx.media3.common.PlaybackParameters(rate,preservePitch?1f:rate));
    }

    private int posterAttempts;
    private static final long[] POSTER_INTERVALS={650,1500,3000,5000,7000,10000,15000,20000};
    private long lastPosterPosition,tunedDuration;
    private boolean posterPending,posterDone;
    private void streamArtwork(){
        if(posterDone||posterPending||posterAttempts>=16||sample||streamTicket<=0
                ||!firstFrame||!player.isPlaying()||host.player!=this||host.floating()
                ||!(video.getVideoSurfaceView() instanceof android.view.SurfaceView))return;
        long positionMs=player.getCurrentPosition();
        long step=posterAttempts<POSTER_INTERVALS.length?POSTER_INTERVALS[posterAttempts]:30000;
        if(positionMs<0||Math.abs(positionMs-lastPosterPosition)<step)return;
        final boolean publishInView=host.frontend!=null;
        lastPosterPosition=positionMs;
        posterAttempts++;
        posterPending=true;
        androidx.media3.common.VideoSize size=player.getVideoSize();
        // PixelCopy reads this video surface without pausing the player or
        // rendering controls or opening the source again. Only the reduced
        // cover enters the encrypted local cache.
        FrameExport.copy((android.view.SurfaceView)video.getVideoSurfaceView(),size.width,size.height,
                Options.enabled(host,"low",false)?256:448,frame->{
            if(frame==null){posterPending=false;return;}
            if(host.player!=this||host.torrent.ticket()!=streamTicket){frame.recycle();posterPending=false;return;}
            host.thumbnail(()->{
                String data=null;
                try {
                    int max=0,min=255,lit=0;
                    for(int y=1;y<=10;y++)for(int x=1;x<=16;x++){
                        int rgb=frame.getPixel(x*frame.getWidth()/17,y*frame.getHeight()/11);
                        int value=(android.graphics.Color.red(rgb)+2*android.graphics.Color.green(rgb)+android.graphics.Color.blue(rgb))/4;
                        max=Math.max(value,max);min=Math.min(value,min);
                        if(value>=28&&value<=228)lit++;
                    }
                    if(lit>=40&&max-min>=24){
                        java.io.ByteArrayOutputStream jpg=new java.io.ByteArrayOutputStream();
                        if(frame.compress(Bitmap.CompressFormat.JPEG,82,jpg)){
                            byte[] image=jpg.toByteArray();
                            if(TorrentStream.saveCover(item.id,image)){
                                data=publishInView?android.util.Base64.encodeToString(image,android.util.Base64.NO_WRAP):"";
                            }
                        }
                    }
                }finally{frame.recycle();}
                final String body=data;
                host.runOnUiThread(()->{
                    posterPending=false;
                    if(body==null||host.player!=this||player==null||host.torrent.ticket()!=streamTicket)return;
                    posterDone=true;
                    if(host.frontend==null||body.isEmpty())return;
                    host.frontend.emit(LocalInterface.object("streamArt",LocalInterface.object("id",item.id,"mime","image/jpeg","body",body)));
                });
            });
        });
    }

    void copyFrame(java.util.function.Consumer<Bitmap> reply){
        if(player==null || sample || item.id==LocalSession.GUEST ||
                !(video.getVideoSurfaceView() instanceof android.view.SurfaceView)){
            reply.accept(null);return;
        }
        player.pause();
        androidx.media3.common.VideoSize size=player.getVideoSize();
        FrameExport.copy((android.view.SurfaceView)video.getVideoSurfaceView(),size.width,size.height,
                Options.enabled(host,"low",false)?1280:1920,reply);
    }

    private void restartAudio(boolean software) {
        if (player == null || restoringAudio) return;
        boolean resume = player.getPlayWhenReady() || player.getPlayerError() != null ||
                (pausedForOverlay==player && allowOverlayPause());
        forgetOverlayPause();
        if (menu != null) closePanel();
        restoringAudio = true;
        release();
        factory.softwareAudio(software);
        TrackSelectionParameters.Builder recovery=preferences.buildUpon().clearOverridesOfType(AUDIO).setTrackTypeDisabled(AUDIO,false);
        if (factory.stereoRecovery()) recovery.setMaxAudioChannelCount(2);
        preferences=recovery.build();
        prepare(resume);
    }

    private boolean startBoost() {
        if (locked || host.session.guest() || player == null || ended || sample || boosting || dragging || scrubbing || menu != null
                || !Options.enabled(host,"hold",true) || !player.isCurrentMediaItemSeekable()) return false;
        resumeAfterBoost = player.getPlayWhenReady();
        if (touch!=null) touch.clearTip();
        boosting = true;
        setSpeed(2f);
        player.play();
        if(host.frontend!=null){publish();return true;}
        badge.getBackground().setAlpha(255);
        badge.setText("▶▶   2×");
        badge.setVisibility(VISIBLE);
        badge.setAlpha(0);
        badge.setTranslationY(-dp(6));
        revealControl(badge,260);
        return true;
    }

    private void stopBoost() {
        if (!boosting) return;
        boosting = false;
        if (player != null) {
            setSpeed(speed);
            if (!resumeAfterBoost) player.pause();
        }
        if (badge != null) { badge.animate().cancel(); badge.setVisibility(GONE); }
    }

    /** Receives only touches left over after Android has dispatched to the
     * transport buttons, sliders and menus. The WebView owns its own gestures. */
    private final class NativeTouch implements View.OnTouchListener {
        private static final int TAP=0, SEEK=1, VOLUME=2, BRIGHTNESS=3, IGNORE=4;
        private int mode, startVolume, startLight;
        private long startTime,target,tapAt;
        private float x,y,tapX;
        private boolean active,swipes,doubleTap;
        private final Runnable singleTap=()->{
            tapAt=0;
            if (accepts()) performClick();
        };
        private final Runnable hold=()->{
            if (active && mode==TAP && accepts() && startBoost()) mode=IGNORE;
        };
        private final Runnable dismissTip=()->{
            if (badge!=null && !boosting) badge.setVisibility(GONE);
        };

        private boolean accepts() {
            return host.frontend==null && host.player==PlayerScreen.this && player!=null
                    && !tv && !sample && !locked && !host.floating() && host.onScreen()
                    && !host.changingVideo() && !ended && menu==null && host.prompt==null
                    && !dragging && !scrubbing && player.getPlayerError()==null;
        }

        private boolean seekable() {
            return !host.session.busy()
                    && player.isCurrentMediaItemSeekable() && player.getDuration()>0;
        }

        private void tip(String text) {
            tip(text, false);
        }

        private void tip(String text, boolean skipDelta) {
            removeCallbacks(dismissTip);
            badge.getBackground().setAlpha(skipDelta ? 0 : 255);
            badge.setText(text);
            badge.setTranslationY(0);
            badge.setAlpha(1);
            badge.setVisibility(VISIBLE);
            postDelayed(dismissTip,720);
        }

        private void clearTip() {
            removeCallbacks(dismissTip);
            dismissTip.run();
        }

        private void clearTap() {
            removeCallbacks(singleTap);
            tapAt=0;
        }

        private void cancel() {
            active=false;
            removeCallbacks(hold);
            clearTap();
            clearTip();
        }

        @Override public boolean onTouch(View v,MotionEvent e) {
            int action=e.getActionMasked();
            if (action==MotionEvent.ACTION_DOWN) {
                if (!accepts() || e.getToolType(0)==MotionEvent.TOOL_TYPE_MOUSE) return false;
                swipes=Options.enabled(host,"gestures",true);
                doubleTap=Options.enabled(host,"doubleTap",true) && seekable();
                if (!swipes && !doubleTap) return false;
                active=true;
                mode=TAP;
                x=e.getX();
                y=e.getY();
                startTime=target=player.getCurrentPosition();
                startVolume=volume;
                startLight=lightLevel;
                removeCallbacks(hideTask);
                removeCallbacks(singleTap);
                postDelayed(hold,android.view.ViewConfiguration.getLongPressTimeout());
                return true;
            }
            if (!active) return false;
            if (action==MotionEvent.ACTION_POINTER_DOWN || action==MotionEvent.ACTION_CANCEL || !accepts()) {
                cancel();
                scheduleHide();
                return true;
            }
            if (action==MotionEvent.ACTION_MOVE && mode!=IGNORE) {
                float dx=e.getX()-x,dy=e.getY()-y;
                if (mode==TAP) {
                    if (Math.max(Math.abs(dx),Math.abs(dy))<dp(12)) return true;
                    removeCallbacks(hold);
                    clearTap();
                    if (!swipes) mode=IGNORE;
                    else if (Math.abs(dx)>Math.abs(dy)) mode=seekable()?SEEK:IGNORE;
                    else mode=x<getWidth()/2f ? BRIGHTNESS : VOLUME;
                }
                if (mode==SEEK && seekable()) {
                    long length=player.getDuration();
                    long delta=Math.round(dx/Math.max(1,getWidth())*Math.min(length,120000));
                    target=Math.max(0,Math.min(length,startTime+delta));
                    tip(Catalog.formatTime(target));
                } else if (mode==BRIGHTNESS || mode==VOLUME) {
                    int delta=Math.round(-dy/Math.max(1,getHeight())*130f);
                    if (mode==BRIGHTNESS) {
                        int level=Math.max(3,Math.min(100,startLight+delta));
                        if (level!=lightLevel) windowBrightness(level);
                        tip("Brightness   "+lightLevel+"%");
                    } else {
                        volumeRail.setMax(volumeLimit());
                        volumeRail.setProgress(Math.max(0,Math.min(volumeRail.getMax(),startVolume+delta)));
                        tip("Volume   "+volume+"%");
                    }
                }
                return true;
            }
            if (action!=MotionEvent.ACTION_UP) return true;
            active=false;
            removeCallbacks(hold);
            if (mode==SEEK && seekable()) userSeek(target);
            if (mode==TAP && doubleTap && seekable()) {
                long now=e.getEventTime();
                if (tapAt>0 && now-tapAt<280 && Math.abs(tapX-x)<dp(90)
                        && (tapX<getWidth()/2f)==(x<getWidth()/2f)) {
                    clearTap();
                    boolean forward=x>getWidth()/2f;
                    jump(forward?skip:-skip);
                    tip((forward?"+":"−")+(skip/1000)+" s", true);
                } else {
                    tapAt=now;
                    tapX=x;
                    postDelayed(singleTap,280);
                }
            } else if (mode==TAP) {
                clearTap();
                performClick();
            } else {
                clearTap();
                if (mode!=IGNORE) reveal();
            }
            scheduleHide();
            return true;
        }
    }

    @Override public boolean dispatchTouchEvent(MotionEvent event) {
        int action = event.getActionMasked();
        if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL ||
                action == MotionEvent.ACTION_POINTER_DOWN) stopBoost();
        boolean handled=super.dispatchTouchEvent(event);
        if (touch!=null && action==MotionEvent.ACTION_DOWN && !touch.active) touch.clearTap();
        return handled;
    }

    @Override public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (!focused) {
            if (touch!=null) touch.cancel();
            stopBoost();
        }
    }

    private float margin() {
        return new float[]{.045f,.082f,.145f}[Options.index(host,"position",1,3)];
    }

    private void startSleepTimer() {
        removeCallbacks(sleepTask);
        if(!sample&&host.sleepDeadline>0)
            postDelayed(sleepTask,Math.max(0,host.sleepDeadline-android.os.SystemClock.elapsedRealtime()));
    }

    private void onSleepTimer() {
        if(host.player!=this||sample||player==null||host.sleepDeadline==0)return;
        if(android.os.SystemClock.elapsedRealtime()<host.sleepDeadline){startSleepTimer();return;}
        host.sleepDeadline=0;
        forgetOverlayPause();
        stopBoost();
        player.pause();
        host.toast("Sleep timer ended");
        publish();
    }

    private void stopEffects() {
        if(equalizer!=null){
            try{equalizer.release();}catch(RuntimeException ignored){}
            equalizer=null;
        }
        effectSession=0;
        effectFailed=false;
    }

    @Override public void onAudioSessionIdChanged(int audioSessionId) {
        if(effectSession!=audioSessionId)stopEffects();
        applyEqualizer();
    }

    private void applyEqualizer() {
        int preset=equalizerPreset;
        if(player==null||preset==0||preset==GraphicEqualizer.CUSTOM)return;
        int session=player.getAudioSessionId();
        if(!signals.pcmOutput()||session<=0||effectSession!=session)stopEffects();
        if(!signals.pcmOutput()||session<=0||equalizer!=null||effectFailed)return;
        effectSession=session;
        try{
            equalizer=new android.media.audiofx.Equalizer(0,session);
            short[] range=equalizer.getBandLevelRange();
            short count=equalizer.getNumberOfBands();
            if(count<=0||!equalizer.hasControl())throw new IllegalStateException();
            for(short band=0;band<count;band++){
                int hz=equalizer.getCenterFreq(band)/1000;
                int value;
                switch(preset) {
                    case 1:value=hz>=500&&hz<=4000?270:-170; break;
                    case 2:value=hz<=250?320:-80;break;
                    case 3:value=hz>3000?270:-100;break;
                    default:value=hz<=250||hz>4000?-440:-150;
                }
                equalizer.setBandLevel(band,(short)Math.max(range[0],Math.min(range[1],value)));
            }
            if(equalizer.setEnabled(true)!=android.media.audiofx.AudioEffect.SUCCESS)
                throw new IllegalStateException();
        }catch(RuntimeException unavailable){
            stopEffects();
            effectSession=session;
            effectFailed=true;
            host.toast("Equalizer unavailable on this output");
        }
    }

    private String equalizerStatus(){
        if(!signals.hasOutput())return "Waiting for audio";
        if(!signals.pcmOutput())return "Bypassed · Encoded audio";
        if(equalizerPreset==GraphicEqualizer.CUSTOM)return factory.customEqualizer();
        if(effectFailed)return "Unavailable on this output";
        return equalizer==null?"Inactive":GraphicEqualizer.PRESETS[equalizerPreset];
    }

    private int volumeLimit(){
        return !sample && factory.gainAvailable() && signals!=null && signals.pcmOutput()?200:100;
    }
    // A synced audio receiver owns this title's sound. Keep the user's
    // playback level intact for disconnect, independent playback and retry.
    void refreshCastAudio(){
        if(sample||player==null)return;
        boolean muted=silentRoom||host.server.muteSender(item.id);
        player.setVolume(muted?0f:Math.min(100,volume)/100f);
        if(muted&&volumeShell!=null&&volumeShell.getVisibility()==VISIBLE)collapseVolume();
        if(speaker!=null)speaker.update(muted||volume==0?"muted":"volume",muted?"Audio on receiver":"Volume");
    }
    private void setAppVolume(int value) {
        if(sample||player==null||host.server.muteSender(item.id))return;
        volume=Math.max(0,Math.min(volumeLimit(),value));
        if(volume>0)lastVolume=volume;
        refreshCastAudio();
        factory.gain(volume);
        if(Options.enabled(host,"volumeSave",false)&&volume>0)
            Options.store(host).edit().putInt("videoVolume",Math.min(100,volume)).apply();
    }

    private void windowBrightness(int value) {
        if(tv)return;
        android.view.WindowManager.LayoutParams p=host.getWindow().getAttributes();
        lightLevel=Math.max(3,Math.min(100,value));
        p.screenBrightness=lightLevel/100f;
        host.getWindow().setAttributes(p);
    }

    private void creditWindow(JSONArray box) {
        if(sample || video==null)return;
        int x=0,y=0,w=10000,h=10000;
        if(box!=null && box.length()==4 && !ended && !host.floating()){
            x=box.optInt(0,-1);y=box.optInt(1,-1);w=box.optInt(2,0);h=box.optInt(3,0);
            if(w<500||h<500||w>10000||h>10000||x<0||y<0||x>10000-w||y>10000-h)return;
        }
        FrameLayout.LayoutParams params=new FrameLayout.LayoutParams(
                w==10000?FILL:Math.max(1,Math.round(getWidth()*(w/10000f))),
                h==10000?FILL:Math.max(1,Math.round(getHeight()*(h/10000f))));
        // CSS returns a physical x from the left even in an RTL locale.
        int start=getLayoutDirection()==View.LAYOUT_DIRECTION_RTL ? 10000-x-w : x;
        params.gravity=Gravity.TOP|Gravity.START;
        params.setMarginStart(Math.round(getWidth()*(start/10000f)));
        params.topMargin=Math.round(getHeight()*(y/10000f));
        video.setLayoutParams(params);
    }

    void command(String action, JSONObject data) throws org.json.JSONException {
        if(player==null)return;
        if(data.has("mediaId")&&(item.serverMediaId<=0||host.player!=this||host.changingVideo()
                ||LocalInterface.exactNumber(data,"mediaId")!=item.serverMediaId))return;
        if(host.session.guest()&&("pause".equals(action)||"mediaPlaying".equals(action)
                ||"rate".equals(action)||"boost".equals(action)||"sleep".equals(action)))return;
        switch(action){
            case "stop":host.closePlayer();return;
            case "mediaPlaying":
                if(sample||interfaceLocked||host.player!=this||host.changingVideo()
                        ||item.id!=LocalInterface.exactNumber(data,"id")||!(data.opt("value") instanceof Boolean))return;
                player.setPlayWhenReady(data.getBoolean("value"));
                break;
            case "pause":toggle();break;
            case "cue":
                if(host.frontend!=null&&!sample&&host.player==this&&data.optLong("id")==item.id){
                    host.frontend.emit(LocalInterface.object("cue",LocalInterface.object("id",item.id,
                            "request",data.getLong("value"),"stamp",player.isPlaying()
                            ?new JSONArray().put(player.getCurrentPosition()).put(clockEpoch):JSONObject.NULL)));
                }
                return;
            case "seekBy": {
                long delta=data.optLong("value",0);
                if(!sample&&!host.session.guest()&&host.player==this&&data.optLong("id")==item.id
                        &&delta!=0&&delta>=-60000&&delta<=60000)jump(delta);
                break;
            }
            case "seek":
                if(player.isCurrentMediaItemSeekable()&&!sample&&!host.session.guest()){
                    long t=Math.max(0,Math.min(duration,data.getLong("value")));
                    userSeek(t);
                }
                break;
            case "pictureLight":
                if(!sample&&pictureActive&&picture!=null&&picture.advanced&&item.id==data.optLong("id",-1)){
                    int value=data.getInt("value");
                    if(value>=0&&value<=200){
                        boostLevel=value;
                        picture.light(value,boostFlags);
                    }
                }
                break;
            case "volume":setAppVolume(data.getInt("value"));break;
            case "mute":setAppVolume(volume==0?lastVolume:0);break;
            case "brightness":{
                if(!tv)windowBrightness(data.getInt("value"));
                break;
            }
            case "sleep": {
                int minutes=data.optInt("value",-1);
                if(!sample&&item.id>0&&data.optLong("id")==item.id&&minutes>=0&&minutes<=180){
                    host.sleepDeadline=minutes==0?0:android.os.SystemClock.elapsedRealtime()+minutes*60000L;
                    startSleepTimer();
                    host.toast(minutes==0?"Sleep timer off":"Sleep timer set");
                }
                break;
            }
            case "rate":
                if(!sample){
                    float next=(float)data.getDouble("value");
                    if(Float.isFinite(next)&&next>=.25f&&next<=3f){speed=next;setSpeed(speed);}
                }
                break;
            case "boost":if(data.getBoolean("value")) startBoost();else stopBoost(); break;
            case "pip":
                if(host.player==this&&LocalInterface.exactNumber(data,"id")==item.id)host.floatVideo();
                break;
            case "snapshot":if(!sample&&item.id!=LocalSession.GUEST&&host.canSaveFrame())host.frames.save(this);break;
            case "share":if(!tv&&item.id!=LocalSession.GUEST)shareVideo();break;
            case "fit":{
                long value=LocalInterface.exactNumber(data,"value");
                if(host.player==this && !host.changingVideo() && item.id==LocalInterface.exactNumber(data,"id")
                        && value>=0 && value<Options.FIT.length)chooseSize((int)value);
                break;
            }
            case "videoTrack":
                if(item.id<=0||LocalInterface.exactNumber(data,"item")!=item.id
                        ||!selectVideo(LocalInterface.exactNumber(data,"id")))return;
                break;
            case "track": {
                Object kind=data.opt("kind");
                if(!"audio".equals(kind)&&!"subtitles".equals(kind))return;
                int id=data.getInt("id");
                panelType="audio".equals(kind)?AUDIO:TEXT;
                if(id==-1 && panelType==TEXT)choose(null,0);
                else if(id<=-2 && panelType==TEXT)chooseFile(captions.optJSONObject(-id-2));
                else if(id>=0) {
                    List<Tracks.Group> groups=player.getCurrentTracks().getGroups();
                    int group=id/65536,index=id%65536;
                    if(group>=groups.size())break;
                    Tracks.Group g=groups.get(group);
                    if(g.getType()==panelType&&index<g.length&&g.isTrackSupported(index))choose(g,index);
                }
                break;
            }
            case "recoverAudio":restartAudio(!factory.softwareAudio());break;
            case "audioDelay":
                factory.audioDelay(data.getInt("value"));
                if(external.active())external.sync();
                break;
            case "delay": {
                int target=Math.max(-600000,Math.min(600000,data.getInt("value")));
                factory.delay(target);
                if(external.active())external.sync();
                else if(player.isCurrentMediaItemSeekable())player.seekTo(player.getCurrentPosition());
                break;
            }
            case "watchCredits":
                if(item.id==data.optLong("id") && !sample){watchCredits=true;creditWindow(null);}
                return;
            case "creditsWindow":
                if(item.id==data.optLong("id") && !sample)creditWindow(data.optJSONArray("rect"));
                return;
            case "controls":
                if(data.has("locked"))interfaceLocked=data.optBoolean("locked");
                visible=data.optBoolean("value",true);
                if(visible)placeCaptions(data.optBoolean("seeking"));
                else {
                    external.setPadding(margin());
                }
                tick();
                return;
            default:return;
        }
        publish();
    }

    private boolean selectVideo(long id){
        if(sample||item.audioOnly||ended||player==null||host.player!=this||host.changingVideo()
                ||player.getPlayerError()!=null||player.getPlaybackState()==Player.STATE_IDLE
                ||player.getPlaybackState()==Player.STATE_ENDED
                ||!player.isCommandAvailable(Player.COMMAND_SET_TRACK_SELECTION_PARAMETERS))return false;
        TrackSelectionOverride chosen=VideoTracks.selection(player.getCurrentTracks(),id);
        if(chosen==null)return false;
        // Replace only the video override on this decoder. Keep playback
        // position, playWhenReady, audio, text, sidecars and both sync offsets.
        player.setTrackSelectionParameters(player.getTrackSelectionParameters().buildUpon()
                .setTrackTypeDisabled(VIDEO,false).setOverrideForType(chosen).build());
        return true;
    }

    JSONArray tracks(int type) {
        if(type==VIDEO)return sample||item.audioOnly?new JSONArray():angles.rows(player.getCurrentTracks());
        JSONArray out=new JSONArray();
        if(type==TEXT) {
            out.put(LocalInterface.object("id",-1,"name","Off","selected",!external.active()&&!player.getCurrentTracks().isTypeSelected(TEXT)));
            for(int i=0;i<captions.length();i++){
                JSONObject track=captions.optJSONObject(i);
                if(track!=null)out.put(LocalInterface.object("id",-2-i,"name",fileName(track,i+1),
                        "selected",external.matches(track)));
            }
        }
        List<Tracks.Group> groups=player.getCurrentTracks().getGroups();
        for(int g=0;g<groups.size();g++){
            Tracks.Group group=groups.get(g);
            if(group.getType()!=type)continue;
            for(int i=0;i<group.length;i++) {
                Format format=group.getTrackFormat(i);
                String name=streamName(format,type==AUDIO,out.length()+1);
                out.put(LocalInterface.object("id",g*65536+i,"name",name,
                        "selected",group.isTrackSelected(i)&&(type!=TEXT||!external.active()),
                        "unsupported",!group.isTrackSupported(i)));
            }
        }
        return out;
    }

    private static void line(JSONArray info,String key,String value){
        if(value!=null&&!value.isEmpty())info.put(new JSONArray().put(key).put(value));
    }

    long streamForSharing(long id){
        return host.player==this&&item.id==id&&item.stream&&item.serverMediaId==0&&streamTicket>0
                &&host.torrent.ticket()==streamTicket&&!host.changingVideo()?streamTicket:0;
    }
    long castPosition(long id){
        if(player==null || item.serverMediaId!=0 || !item.stream&&!("content".equals(item.uri.getScheme())||"file".equals(item.uri.getScheme())))return -1;
        long at=player.getCurrentPosition();
        return canShareMoment(id,at)?at:-1;
    }
    boolean canShareMoment(long id,long at){
        // A local seek publishes its new position while Media3 is still
        // filling the buffer. The timeline is already known and seekable.
        return (!item.stream||streamForSharing(id)>0)&&!sample&&!ended&&player!=null&&item.id==id&&id!=LocalSession.GUEST&&id>0
                &&(player.getPlaybackState()==Player.STATE_READY||(!item.stream&&player.getPlaybackState()==Player.STATE_BUFFERING))
                &&player.isCurrentMediaItemSeekable()
                &&at>=0&&at<player.getDuration();
    }
    void shareMoment(LocalSession room,long at){
        if(!canShareMoment(item.id,at)||!room.joined()||room.guest())return;
        forgetOverlayPause();
        clearRange();
        player.setRepeatMode(Player.REPEAT_MODE_OFF);
        host.floatingPolicy(false);
        player.pause();
        player.seekTo(at);
        room.adjust(at,false,speed);
        publish();
        if (host.frontend==null) post(()->{
            if (host.player==this && host.onScreen() && host.prompt==null && room.joined()) {
                layoutControls();
                room.partyScreen();
            }
        });
    }
    void resumeHere(){
        if(player!=null&&!ended&&!sample)player.play();
    }
    void pauseForCast(){
        forgetOverlayPause();
        if(player!=null && !ended && !sample && player.getPlayWhenReady()){
            player.pause();
            publish();
        }
    }
    void castTick(long ticket){
        if(player==null || ended || player.getPlaybackState()!=Player.STATE_READY)return;
        String json=LocalSession.castTick(ticket,player.getCurrentPosition(),player.isPlaying(),speed);
        if(json==null)return;
        try { applySync(new JSONObject(json)); } catch(org.json.JSONException ignored) { }
    }
    void sessionTick(LocalSession room){
        if(player==null || ended || player.getPlaybackState()!=Player.STATE_READY)return;
        applySync(room.adjust(player.getCurrentPosition(),player.isPlaying(),boosting?2f:speed));
    }
    private void applySync(JSONObject changes){
        if(changes==null)return;
        forgetOverlayPause();
        if(changes.has("speed")){
            speed=(float)changes.optDouble("speed",1.0);
            setSpeed(speed);
        }
        if(changes.has("seek")&&player.isCurrentMediaItemSeekable()){
            long target=Math.max(0,changes.optLong("seek"));
            long end=player.getDuration();
            player.seekTo(end>0?Math.min(end,target):target);
        }
        if(changes.has("pause"))player.setPlayWhenReady(!changes.optBoolean("pause"));
    }

    private String playbackState() {
        String state=player.getPlayerError()!=null?"error":ended?"ended":player.isPlaying()?"playing":
                !player.getPlayWhenReady()?"paused":"loading";
        if(!firstFrame && player.getVideoFormat()!=null && state.equals("playing"))state="loading";
        return state;
    }

    void publish() {
        if(host.frontend==null||player==null||host.floating())return;
        String state=playbackState();
        if(sample){
            if(!state.equals(previewState)){
                previewState=state;
                host.frontend.playback(LocalInterface.object("id",item.id,"state",state,"sample",true));
            }
            return;
        }
        Format picture=player.getVideoFormat(),sound=player.getAudioFormat();
        DecoderCounters counters=player.getVideoDecoderCounters();
        int w=0,h=0,dropped=0;
        float fps=0;
        JSONArray info=new JSONArray();
        if(pictureActive)line(info,"Picture filter","GPU");
        else if(pictureBypassed)line(info,"Picture filter","Unavailable · Original picture");
        if(picture!=null){
            androidx.media3.common.VideoSize size=player.getVideoSize();
            boolean dimensions=picture.width>0&&picture.height>0;
            w=dimensions?picture.width:Math.max(0,size.width);
            h=dimensions?picture.height:Math.max(0,size.height);
            String resolution=w>0&&h>0?w+" × "+h:"";
            String codec=picture.sampleMimeType==null?"":picture.sampleMimeType;
            line(info,"Video",resolution.isEmpty()?codec:codec.isEmpty()?resolution:resolution+" · "+codec);
            if(Float.isFinite(picture.frameRate)&&picture.frameRate>0){
                fps=picture.frameRate;
                line(info,"Source frame rate",String.format(Locale.ROOT,"%.2f fps",fps));
            }
            line(info,"Source range",Signals.video(picture));
            if (picture.colorInfo!=null && picture.colorInfo.lumaBitdepth>0)
                line(info,"Source bit depth",picture.colorInfo.lumaBitdepth+"-bit");
            line(info,"Video decoder",signals.videoDecoder);
            line(info,"Frame timing",factory.frameTiming());
            line(info,"Decoder transfer",signals.videoSignal());
        }
        if(player.isPlaying()){
            String measured=mediaClock.sample(SystemClock.elapsedRealtime(),player.getCurrentPosition());
            if(!measured.isEmpty())line(info,"Measured speed",measured);
        }
        android.view.Display display=getDisplay();
        if(display!=null)line(info,"Current display",String.format(Locale.ROOT,"%.2f Hz",display.getRefreshRate()));
        line(info,"Display HDR modes",Signals.display(host));
        if(sound!=null){
            line(info,"Audio source",Signals.audio(sound)+(sound.channelCount>0?"   ·   "+sound.channelCount+" ch":""));
            line(info,"Audio decoder",signals.audioDecoder);
            if(sound.sampleRate>0)line(info,"Audio sample rate",sound.sampleRate+" Hz");
            if(sound.bitrate>0)line(info,"Audio bitrate",Math.round(sound.bitrate/1000f)+" kbps");
            line(info,"Audio output",audioOutput());
            if(!factory.enhancement().isEmpty())line(info,"Audio enhancement",factory.enhancement());
            if(equalizerPreset!=0)line(info,"Equalizer",equalizerStatus());
            if(tv)line(info,"Surround sound",factory.stereoRecovery()?"Stereo recovery":Options.TV_SOUND[Options.tvSound(host)]);
            else line(info,"Spatial audio",spatialAudio());
        }
        if(counters!=null){
            counters.ensureUpdated();
            dropped=counters.droppedBufferCount;
            if(player.isPlaying())line(info,"Render rate",
                    renderRate.sample(SystemClock.elapsedRealtime(),counters.renderedOutputBufferCount));
            line(info,"Rendered frames",Integer.toString(counters.renderedOutputBufferCount));
            line(info,"Dropped frames",Integer.toString(dropped));
            line(info,"Skipped buffers",Integer.toString(counters.skippedInputBufferCount+counters.skippedOutputBufferCount));
        }
        host.frontend.playback(LocalInterface.object("id",item.id,"listId",listId<0?null:listId,"sharedTitle",item.id==LocalSession.GUEST?item.title:null,"audioOnly",item.audioOnly,"state",state,"sample",sample,"time",player.getCurrentPosition(),
                "torrent",streamTicket>0?true:null,
                "openingMessage",streamTicket>0&&"loading".equals(state)?TorrentStream.opening(streamTicket):null,
                "pictureSize",resizeMode,"localServer",item.serverMediaId>0?true:null,"mediaId",item.serverMediaId>0?item.serverMediaId:null,
                "sleepSeconds",Math.max(0,host.sleepDeadline-android.os.SystemClock.elapsedRealtime()+999)/1000,
                "duration",Math.max(duration,player.getDuration()),"volume",volume,"volumeLimit",volumeLimit(),"lightAvailable",pictureActive&&this.picture!=null&&this.picture.advanced,"brightness",tv||sample?null:lightLevel,"rate",speed,"boost",boosting,
                "delay",factory.delay(),"audio_delay",factory.audioDelay(),"seekable",player.isCurrentMediaItemSeekable(),
                "width",w,"height",h,"fps",fps,"lost",counters==null?JSONObject.NULL:dropped,"video",tracks(VIDEO),
                "audio",tracks(AUDIO),"subtitles",tracks(TEXT),
                "chapters",chapters!=null&&chapters.length()>0?chapters:null,
                "repeatRange",rangeStart<0?null:new JSONArray().put(rangeStart).put(rangeEnd),
                "info",info,"message",player.getPlayerError()==null?"":streamTicket>0?TorrentStream.failure(streamTicket):"Playback failed. Check file access or decoder settings."));
    }

    @Override public void onMetadata(androidx.media3.common.Metadata metadata) {
        factory.metadata(metadata);
    }

    @Override public void onTracksChanged(Tracks tracks) {
        factory.selectedTracks(tracks);
        if(item.stream&&!savedStreamTracks&&player!=null&&!tracks.getGroups().isEmpty()){
            savedStreamTracks=true;
            long video=item.id;
            host.work(()->StreamInfo.remember(video,tracks));
        }
        if(applyChoices && player!=null && !tracks.getGroups().isEmpty()){
            applyChoices=false;
            TrackSelectionParameters.Builder selection=player.getTrackSelectionParameters().buildUpon();
            int sound=0,text=0;
            for(Tracks.Group g:tracks.getGroups()){
                int type=g.getType();
                if(type!=AUDIO&&type!=TEXT)continue;
                for(int i=0;i<g.length;i++){
                    boolean requested=type==AUDIO?++sound==chosenAudio:++text==chosenText;
                    if(!requested)continue;
                    if(!g.isTrackSupported(i)){host.toast("Selected track unavailable. Using automatic selection.");continue;}
                    selection.setTrackTypeDisabled(type,false).clearOverridesOfType(type)
                            .setOverrideForType(new TrackSelectionOverride(g.getMediaTrackGroup(),i));
                }
            }
            player.setTrackSelectionParameters(selection.build());
        }
        publish();
    }

    private boolean requestRoomControl(String operation,long value) {
        if(!host.session.guest())return false;
        if(host.session.canControl()){
            host.session.transport(LocalInterface.object("action","partyControl",
                    "device",host.session.status().optInt("deviceId"),"operation",operation,"value",value));
        }
        return true;
    }

    private void toggle() {
        if (player == null || requestRoomControl("pause",player.getPlayWhenReady()?1:0)) return;
        if (resumeOverlayPause()) { hide(); return; }
        if (ended) { advance(); return; }
        if (player.getPlayerError() != null) {
            if(error!=null)error.setVisibility(GONE);
            player.prepare();
            player.play();
        } else {
            boolean pause = player.getPlayWhenReady();
            host.server.transport(this,pause);
            player.setPlayWhenReady(!pause);
        }
        reveal();
    }

    private void jump(long ms) {
        if (player == null || !player.isCurrentMediaItemSeekable() || ended || requestRoomControl("seekBy",ms)) return;
        userSeek(Math.min(duration, Math.max(0, player.getCurrentPosition() + ms)));
        reveal();
    }

    // Clock corrections and decoder recovery use seekTo directly, so they
    // never feed a second seek back to the paired receiver.
    private void userSeek(long time) {
        host.server.seek(this,time);
        player.seekTo(time);
    }

    private void tick() {
        tick(false);
    }
    private void tick(boolean stateChanged) {
        removeCallbacks(updateTask);
        if (player == null) return;
        if(listening!=null) listening.update(player.isPlaying(),visible);
        if (nativeLoader != null) {
            boolean waiting = !host.floating() && "loading".equals(playbackState());
            nativeLoader.setVisibility(waiting ? VISIBLE : GONE);
        }
        if (player.getDuration() > 0) duration = player.getDuration();
        if (sample && previewEnd > 0 && player.getCurrentPosition() >= previewEnd) {
            finishPreview();
            return;
        }
        if(streamTicket>0&&duration>0&&tunedDuration!=duration){
            TorrentStream.tunePlayback(streamTicket,duration,Options.enabled(host,"low",false));
            tunedDuration=duration;
        }
        if(streamTicket>0&&!sample&&!posterDone)streamArtwork();
        Format decoded=player.getVideoFormat();
        if(!sample && decoded!=null && decoded.frameRate>0 && decoded.frameRate!=matchedFps && !host.floating()) {
            matchedFps=decoded.frameRate;
            refreshRate.match(matchedFps);
        }
        if (host.frontend!=null) {
            if(stateChanged || visible || !player.isPlaying() || boosting || sample || (duration>0&&duration-player.getCurrentPosition()<=15000))publish();
        } else if (visible) {
            long now = player.getCurrentPosition();
            if (momentsButton!=null) momentsButton.setVisibility(canManageMoments()?VISIBLE:GONE);
            if (!dragging) {
                elapsed.setText(Catalog.formatTime(now));
                seek.setProgress(duration > 0 ? (int) Math.min(10000L, now * 10000 / duration) : 0);
            }
            total.setText(Catalog.formatTime(duration));
            if (scrubbing) preview.setText(Catalog.formatTime(now));
            boolean pause = player.getPlayWhenReady() && !ended && player.getPlayerError() == null;
            // Leave the play target focusable while the ring replaces its glyph.
            if (nativeLoader != null && nativeLoader.getVisibility() == VISIBLE)
                play.update("waiting", sample ? "Play full video" : "Pause");
            else if (sample) play.update("play","Play full video");
            else play.update(pause ? "pause" : "play", pause ? "Pause" : "Play");
            Format format = player.getVideoFormat();
            Format track = player.getAudioFormat();
            String line = item.audioOnly && track!=null ? Signals.audio(track) :
                    format != null && format.width > 0 ? format.width + " × " + format.height : "Opening…";
            if (track != null && track.language != null && !"und".equals(track.language)) line += "    ·    " + streamName(track,true,1);
            if (item.episode >= 0) line = "Season " + item.season + "   ·   Episode " + item.episode;
            metadata.setText(line);
        }
        if (player.isPlaying()) {
            if (sample) { postDelayed(updateTask, 320); return; }
            if (SystemClock.elapsedRealtime() - lastWritten >= 5000) persist();
            postDelayed(updateTask, visible || duration>0 && duration-player.getCurrentPosition()<=15000 ? 350 : 5000);
        }
    }

    // Only the same active, local decoder that we paused may be resumed. The
    // WebView has its own pause controller and LAN playback follows the room.
    private boolean allowOverlayPause() {
        return host.frontend==null && host.player==this && player!=null && !sample && !ended
                && !locked && !boosting && !host.floating() && host.onScreen() && !host.changingVideo()
                && !host.session.busy() && !host.server.engaged() && item.id!=LocalSession.GUEST
                && player.getPlayerError()==null && player.getPlaybackSuppressionReason()==Player.PLAYBACK_SUPPRESSION_REASON_NONE
                && (host.sleepDeadline==0 || host.sleepDeadline>SystemClock.elapsedRealtime());
    }

    private void forgetOverlayPause() {
        pausedForOverlay=null;
        controlsPaused=false;
    }

    private boolean resumeOverlayPause() {
        if (pausedForOverlay==null) return false;
        boolean resume = pausedForOverlay==player && allowOverlayPause() && !player.getPlayWhenReady();
        forgetOverlayPause();
        if (resume) player.play();
        return resume;
    }

    private void pauseForOverlay(String key,boolean controls) {
        if (!allowOverlayPause()) return;
        if (!Options.enabled(host,key,false)) {
            // A transition such as Info → Speed can have a different policy.
            if (!controlsPaused) resumeOverlayPause();
            return;
        }
        if (pausedForOverlay!=null || !player.isPlaying()) return;
        pausedForOverlay=player;
        controlsPaused=controls;
        player.pause();
    }

    private void revealFromUser() {
        if (!visible && menu==null) pauseForOverlay(tv?"pauseControls":"pausePhoneControls",true);
        reveal();
    }

    private void panelDismissed() {
        boolean dismissControls=controlsPaused;
        if (resumeOverlayPause() && dismissControls) hide();
        else scheduleHide();
    }

    private Runnable promptClosed(String key) {
        int token=++promptGeneration;
        pauseForOverlay(key,false);
        removeCallbacks(hideTask);
        return ()->{
            // A nested dialog (for example Audio quality → Equalizer) takes
            // ownership before the first dialog's onDismiss callback runs.
            if (token==promptGeneration && host.player==this && menu==null && host.prompt==null)
                panelDismissed();
        };
    }

    private void scheduleHide() {
        removeCallbacks(hideTask);
        if (host.frontend!=null || player==null || (!player.isPlaying()&&!controlsPaused)
                || dragging || scrubbing || menu!=null || host.prompt!=null || boosting) return;
        long delay=Options.hideDelayMs(host);
        if (delay>0) postDelayed(hideTask,delay);
    }

    // Keep the native controls usable when a system WebView is unavailable.
    // Motion preferences never change playback clocks or the hide timeout.
    private void revealControl(View view, int baseMs) {
        view.animate().cancel();
        int duration=motionMs(baseMs);
        if (duration==0) {
            view.setAlpha(1f);
            view.setTranslationY(0);
            view.setScaleX(1f);
            return;
        }
        if (!smoothMotion()) {
            view.setTranslationY(0);
            view.setScaleX(1f);
        }
        view.animate().alpha(1f).translationY(0).scaleX(1f).setDuration(duration)
                .setInterpolator(EASE).start();
    }

    private void reveal() {
        if (locked || host.floating()) return;
        if(host.frontend!=null){tick();return;}
        if (!visible) {
            visible = true;
            controls.setVisibility(VISIBLE);
            revealControl(controls,340);
            if (!isInTouchMode() && menu == null) play.requestFocus();
        }
        placeCaptions(dragging || scrubbing);
        scheduleHide();
        tick();
    }

    private void placeCaptions(boolean seeking) {
        // Reserve the part of the video occupied by the controls or thumbnail.
        float space = seeking ? (tv ? 218f : tall ? 204f : 181f) : (tv ? 184f : tall ? 145f : 133f);
        View content = video.findViewById(androidx.media3.ui.R.id.exo_content_frame);
        float fraction;
        if (content != null && content.getHeight() > 0 && getHeight() > 0) {
            float bars = Math.max(0, getHeight() - content.getHeight()) / 2f;
            fraction = (dp(space) - bars) / content.getHeight();
        } else {
            fraction = tall ? .09f : space / Math.max(1, height);
        }
        float padding = Math.min(.68f, Math.max(margin(), fraction));
        external.setPadding(padding);
    }

    private void seekLayout(boolean seeking) {
        heading.setVisibility(seeking ? INVISIBLE : VISIBLE);
        if (transport != null) transport.setVisibility(seeking ? INVISIBLE : VISIBLE);
        placeCaptions(seeking);
    }

    private void hide() {
        if (host.frontend!=null || !visible || menu!=null || host.prompt!=null || dragging || scrubbing || player==null) return;
        if (!resumeOverlayPause() && !player.getPlayWhenReady()) return;
        removeCallbacks(hideTask);
        collapseVolume();
        visible = false;
        controls.animate().cancel();
        int duration=motionMs(340);
        if (duration==0) {
            controls.setAlpha(0);
            controls.setTranslationY(0);
            controls.setVisibility(INVISIBLE);
        } else {
            controls.animate().alpha(0).translationY(smoothMotion()?dp(12):0)
                    .setDuration(duration).setInterpolator(EASE)
                    .withEndAction(() -> { if (!visible) controls.setVisibility(INVISIBLE); }).start();
        }
        external.setPadding(margin());
        tick();
    }

    private GradientDrawable glass(float radius) {
        GradientDrawable layer = new GradientDrawable(GradientDrawable.Orientation.TL_BR,
                new int[]{0x62ffffff, 0x63393939, 0x90181818, 0x68494949});
        layer.setCornerRadius(dp(radius));
        layer.setStroke(Math.max(1,dp(.7f)),0x47ffffff);
        return layer;
    }

    private void lens(View view, int radius) {
        android.graphics.drawable.StateListDrawable skin = new android.graphics.drawable.StateListDrawable();
        skin.addState(new int[]{android.R.attr.state_pressed},rounded(0x88ffffff,radius,WHITE,1.5f));
        skin.addState(new int[]{android.R.attr.state_focused},rounded(0x75333333,radius,WHITE,2));
        skin.addState(new int[]{android.R.attr.state_hovered},rounded(CARD_HOVER,radius,WHITE,1));
        skin.addState(new int[]{}, glass(radius));
        view.setBackground(skin);
        view.setOnFocusChangeListener((v,on)->{
            v.animate().cancel();
            if (!smoothMotion()) {
                v.setScaleX(1f);
                v.setScaleY(1f);
                return;
            }
            float scale=on?1.045f:1f;
            v.animate().scaleX(scale).scaleY(scale).setDuration(motionMs(180)).setInterpolator(EASE).start();
        });
    }

    private TextView pill(String title, String accessibility, Runnable perform) {
        TextView result = button(title,false,perform);
        result.setContentDescription(accessibility);
        result.setTextSize(tall && width < 380 ? 11 : compact ? 13 : 15);
        int padding = dp(tall ? 11 : compact ? 17 : 22);
        result.setPadding(padding,0,padding,0);
        result.setBackground(null);
        return result;
    }

    private void shareVideo() {
        if (!"content".equals(item.uri.getScheme())) return;
        android.content.Intent intent = new android.content.Intent(android.content.Intent.ACTION_SEND)
                .setType(item.audioOnly?"audio/*":"video/*").putExtra(android.content.Intent.EXTRA_STREAM,item.uri)
                .addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION);
        intent.setClipData(android.content.ClipData.newRawUri(item.title,item.uri));
        try { host.startActivity(android.content.Intent.createChooser(intent,item.audioOnly?"Share audio":"Share video")); }
        catch (SecurityException | android.content.ActivityNotFoundException e) {
            host.toast("Couldn’t share this file");
        }
    }

    private void collapseVolume(){
        if(volumeShell==null||volumeShell.getVisibility()!=VISIBLE)return;
        volumeRail.animate().cancel();
        if(volumeRail.isFocused())speaker.requestFocus();
        volumeShell.setVisibility(GONE);
    }

    private void soundLevel(LinearLayout header, int side) {
        LinearLayout group = stack(true);
        group.setPadding(0,0,0,0);
        put(header,group,WRAP,side,0,0);
        volumeRail = new PlaybackRail(host, WHITE, true);
        volumeRail.setContentDescription("Video volume");
        volumeRail.setMax(volumeLimit());
        volumeRail.setProgress(volume);
        volumeShell=stack(true);
        volumeShell.setGravity(Gravity.CENTER_VERTICAL);
        volumeShell.setBackground(rounded(0xee141414,28,0x23ffffff,1));
        volumeShell.setPadding(dp(12),0,dp(10),0);
        put(volumeShell,volumeRail,tv?155:121,FILL,0,0);
        volumeText=label(volume+"%",14,WHITE,true);
        volumeText.setGravity(Gravity.CENTER);
        put(volumeShell,volumeText,53,FILL,3,0);
        controls.addView(volumeShell,place(WRAP,side,Gravity.TOP|Gravity.END,0,
                (tall?29:tv?21:13)+side+6,tall?14:tv?gutter:Math.max(24,Math.min(width/16,55)),0));
        volumeShell.setVisibility(GONE);
        speaker = glyph(host.server.muteSender(item.id)||volume==0?"muted":"volume","Volume",() -> {
            if(host.server.muteSender(item.id)){host.toast("Audio on receiver");return;}
            if(volumeShell.getVisibility()==VISIBLE){collapseVolume();return;}
            volumeRail.setMax(volumeLimit());
            volumeShell.setVisibility(VISIBLE);
            volumeRail.setPivotX(volumeRail.getWidth());
            volumeRail.setScaleX(.8f);volumeRail.setAlpha(0);
            revealControl(volumeRail,260);
            if(tv)volumeRail.requestFocus();
            scheduleHide();
        });
        speaker.setOnLongClickListener(v->{if(!host.server.muteSender(item.id))volumeRail.setProgress(volume==0?lastVolume:0);return true;});
        put(group,speaker,side,side,0,0);
        volumeRail.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override public void onStartTrackingTouch(SeekBar bar) { removeCallbacks(hideTask); }
            @Override public void onStopTrackingTouch(SeekBar bar) { scheduleHide(); }
            @Override public void onProgressChanged(SeekBar bar, int value, boolean user) {
                setAppVolume(value);
                volumeText.setText(volume+"%");
                scheduleHide();
            }
        });
    }

    private void setLocked(boolean value) {
        if (value) resumeOverlayPause();
        if (touch!=null) touch.cancel();
        locked = value;
        if (value) {
            stopBoost();
            removeCallbacks(hideTask);
            controls.setVisibility(INVISIBLE);
            controls.setDescendantFocusability(FOCUS_BLOCK_DESCENDANTS);
            unlock.setVisibility(VISIBLE);
            if (!isInTouchMode()) unlock.requestFocus();
            visible = false;
            external.setPadding(margin());
        } else {
            unlock.setVisibility(GONE);
            controls.setDescendantFocusability(FOCUS_AFTER_DESCENDANTS);
            reveal();
        }
    }

    void floatingMode(boolean enabled) {
        if (!enabled) { layoutControls(); return; }
        if (nativeLoader != null) nativeLoader.setVisibility(GONE);
        // The WebView is hidden in PiP. Received audio needs its native visual layer.
        if(item.audioOnly&&pipMedia()){
            if(listening==null){
                listening=new ListeningView(host,item.label());
                addView(listening,new LayoutParams(FILL,FILL));
            }
            listening.update(player!=null&&player.isPlaying(),false);
        }
        forgetOverlayPause();
        if (touch!=null) touch.cancel();
        creditWindow(null);
        matchedFps=0;
        refreshRate.reset();
        if (menu != null) closePanel();
        stopBoost();
        if(controls!=null){controls.animate().cancel();controls.setVisibility(INVISIBLE);}
        if(badge!=null)badge.setVisibility(GONE);
        if (unlock != null) unlock.setVisibility(GONE);
        visible = false;
        removeCallbacks(hideTask);
        external.setPadding(margin());
    }

    private void episodeChoices() {
        java.util.List<Catalog.Video> videos = new java.util.ArrayList<>();
        for (Catalog.Row row : host.library.rows) {
            for (Catalog.Video entry : row.entries) {
                if (entry.id == item.id) { videos.addAll(row.entries); break; }
            }
        }
        if (videos.isEmpty()) { host.toast("No episodes available."); return; }
        String[] names = new String[videos.size()];
        int selected = -1;
        for (int i=0;i<videos.size();i++) {
            Catalog.Video entry = videos.get(i);
            if (entry.id == item.id) selected = i;
            names[i] = entry.label();
        }
        AppPrompt.choose(host, "Episodes", names, selected, index -> {
            if (videos.get(index).id != item.id) {
                forgetOverlayPause();
                host.play(videos.get(index));
            }
        }, promptClosed("pauseEpisodes"));
    }

    private void audioQuality() {
        audioQuality(false);
    }

    private void audioQuality(boolean advanced) {
        if(player==null)return;
        PreferencesModel settings = new PreferencesModel(tv);
        java.util.List<PreferencesModel.Field> fields = new java.util.ArrayList<>();
        java.util.List<String> labels = new java.util.ArrayList<>();
        for (PreferencesModel.Field field : settings.controls("Audio")) {
            switch(field.id) {
                case "channels": case "tvSound": case "audioVisual": case "restore":
                    if(advanced)continue;
                    break;
                case "spatialMode": case "surround":
                case "audioNoise": case "eq": case "gain": case "compressor":
                case "normalize": case "boostSound":
                    if(!advanced)continue;
                    break;
                default:continue;
            }
            fields.add(field);
            labels.add(field.title+"   ·   "+field.labels[PreferencesModel.current(host,field)]);
        }
        labels.add(advanced?"Fewer options":"More options");
        Format track=player.getAudioFormat();
        String title="Audio quality";
        if(advanced&&track!=null){
            title+=" · "+Signals.audio(track);
            if(track.sampleRate>0)title+=" · "+track.sampleRate+" Hz";
        }
        removeCallbacks(hideTask);
        AppPrompt.choose(host,title,labels.toArray(new String[0]),-1,i->{
            if(i==fields.size()){audioQuality(!advanced);return;}
            PreferencesModel.Field field=fields.get(i);
            removeCallbacks(hideTask);
            boolean visual="audioVisual".equals(field.id);
            AppPrompt.choose(host,visual?field.title:field.title+" · Next playback",field.labels,PreferencesModel.current(host,field),
                    selected->{
                        settings.set(host,field.id,selected);
                        if(visual&&listening!=null)listening.visual(selected);
                    },promptClosed("pauseInfo"));
        },promptClosed("pauseInfo"));
    }

    private void speedMenu() {
        if (host.session.guest()) { host.session.partyScreen(); return; }
        int selected = -1;
        Integer[] order=new Integer[Options.RATES.length];
        for (int i=0;i<order.length;i++) order[i]=i;
        java.util.Arrays.sort(order,(a,b)->Float.compare(Options.RATES[a],Options.RATES[b]));
        String[] rates=new String[order.length];
        for (int i=0;i<order.length;i++) {
            rates[i]=Options.SPEEDS[order[i]];
            if (speed==Options.RATES[order[i]]) selected=i;
        }
        AppPrompt.choose(host, "Playback speed", rates, selected, i -> {
            if (player != null) {
                speed = Options.RATES[order[i]];
                setSpeed(speed);
            }
        }, promptClosed("pauseSpeed"));
    }

    void layoutControls() {
        stopBoost();
        if (nativeLoader != null) { removeView(nativeLoader); nativeLoader = null; }
        if (touch!=null) { touch.cancel(); setOnTouchListener(null); touch=null; }
        if(listening!=null){removeView(listening);listening=null;}
        if (badge != null) removeView(badge);
        dimensions();
        readAppearance();
        momentsButton=null;
        removeCallbacks(previewTask);
        if (menu != null) closePanel();
        if (controls != null) {
            controls.animate().cancel();
            removeView(controls);
        }
        dragging = false;
        scrubbing = false;
        visible = false;
        // The embedded interface owns these controls. Inflate the alternate
        // native controls only if the local WebView isn't available.
        if(host.frontend!=null){
            visible=!host.floating();
            if(visible)placeCaptions(false);
            tick();
            return;
        }
        if(item.audioOnly&&!sample){
            listening=new ListeningView(host,item.label());
            addView(listening,new LayoutParams(FILL,FILL));
        }
        controls = new FrameLayout(host);
        controls.setAlpha(0);
        controls.setTranslationY(dp(12));
        addView(controls, new LayoutParams(FILL, FILL));
        shade(controls, GradientDrawable.Orientation.TOP_BOTTOM,
                0x87000000,0x36000000,0x38000000,0x63000000,0xb7000000);
        int gap = tall ? 14 : tv ? gutter : Math.max(24,Math.min(width/16,55));
        int top = tall ? 29 : tv ? 21 : 13;
        int bottom = tall ? 32 : tv ? 25 : 11;
        int side = tall && width < 370 ? 38 : compact ? 42 : 48;
        LinearLayout header = stack(true);
        controls.addView(header, place(FILL, side, Gravity.TOP, gap, top, gap, 0));
        Glyph close = glyph("close","Back to library",host::closePlayer);
        put(header, close, side, side, 0, 0);
        if (!tall) {
            put(header,label(item.label(),compact ? 14 : 16,WHITE,true),0,FILL,8,1);
        }
        if (!tv && !sample) {
            LinearLayout tools = stack(true);
            put(header,tools,WRAP,FILL,8,0);
            if (pipMedia() && host.canFloat()) put(tools,glyph("pip","Picture-in-picture",host::floatVideo),side,FILL,0,0);
            if ((!tall || width >= 374) && "content".equals(item.uri.getScheme()))
                put(tools,glyph("share",item.audioOnly?"Share audio":"Share video",this::shareVideo),side,FILL,0,0);
            if (!tall || width >= 410)
                put(tools,glyph("unlocked","Lock controls",()->setLocked(true)),side,FILL,0,0);
        }
        if (tall) put(header,new View(host),0,1,0,1);
        info = glyph("more","Playback info",()->showPanel(INFO));
        if (!sample) put(header,info,side,FILL,0,0);
        if (!sample && (host.server.casting() ||
                (item.id!=LocalSession.GUEST && !host.session.busy() && !host.server.engaged())))
            put(header,glyph("cast",host.server.casting()?"Casting":"Cast",()->{
                resumeOverlayPause();
                host.server.castScreen();
            }),side,FILL,0,0);
        if(!sample&&host.session.joined())
            put(header,glyph("cast","Watch Party",host.session::partyScreen),side,FILL,0,0);
        if(!sample&&!item.audioOnly&&Options.enabled(host,"advancedBrightness",false)){
            lightButton=glyph("sun","Brightness boost",()->showPanel(LIGHT));
            put(header,lightButton,side,FILL,0,0);
        }
        if (!sample) soundLevel(header,side);
        if (unlock != null) removeView(unlock);
        unlock = glyph("locked","Unlock controls",()->setLocked(false));
        lens(unlock,28);
        addView(unlock,place(48,48,Gravity.TOP|Gravity.END,0,top,gap,0));
        unlock.setVisibility(GONE);

        play = glyph("play", "Play", this::toggle);
        play.setId(View.generateViewId());
        play.setOnLongClickListener(v -> startBoost());
        transport = stack(true);
        transport.setGravity(Gravity.CENTER);
        int center = compact && !tall ? Math.min(76,Math.max(55,height/5)) : tv ? 80 : 74;
        int smaller = center * 73 / 100;
        int centerInset = tall || tv ? 0 : Math.max(0,390-height)/2+14;
        controls.addView(transport,place(WRAP,center+8,Gravity.CENTER,0,0,0,centerInset));
        nativeLoader = new LoadingRing(host);
        nativeLoader.setVisibility(GONE);
        int ringSize = Math.min(46, Math.max(24, Math.min(width, height)*12/100));
        addView(nativeLoader,place(ringSize,ringSize,Gravity.CENTER,0,0,0,centerInset));
        Glyph previous = glyph("rewind", "Back " + skip/1000 + " seconds", () -> jump(-skip));
        Glyph forward = glyph("forward", "Forward " + skip/1000 + " seconds", () -> jump(skip));
        Glyph[] buttons = {previous,play,forward};
        int between = tall ? 28 : Math.min(67,width/14);
        for (int i=0;i<3;i++) {
            int size = i==1 ? center : smaller;
            // Keep the full hit area without the circular surface from glyph().
            buttons[i].setBackground(null);
            buttons[i].setOnFocusChangeListener((button,focused)->focusFeedback(button,focused,1.09f));
            put(transport,buttons[i],size,size,i==0 ? 0 : between,0);
        }

        LinearLayout footer = stack(false);
        controls.addView(footer,place(FILL,WRAP,Gravity.BOTTOM,gap,0,gap,bottom));
        heading = stack(true);
        put(footer,heading,FILL,WRAP,0,0);
        LinearLayout caption = stack(false);
        put(heading,caption,0,WRAP,4,1);
        metadata = label("",compact ? 12 : 14,WHITE,true);
        metadata.setShadowLayer(3,0,1,BLACK);
        put(caption,metadata,FILL,compact ? 17 : 20,0,0);
        TextView title = label(item.title,compact ? 20 : 25,WHITE,true);
        title.setTypeface(android.graphics.Typeface.DEFAULT_BOLD);
        title.setShadowLayer(4,0,1,0xdd000000);
        put(caption,title,FILL,compact ? 25 : 30,0,0);
        if (!tall) caption.setVisibility(INVISIBLE);
        LinearLayout tracks = stack(true);
        put(heading,tracks,WRAP,side,7,0);
        subtitles = glyph("captions","Subtitles",()->showPanel(TEXT));
        audio = glyph("wave","Audio",()->showPanel(AUDIO));
        if(!item.audioOnly)put(tracks,subtitles,side,FILL,1,0);
        put(tracks,audio,side,FILL,0,0);
        if (!sample) put(tracks,glyph("speed","Playback speed",this::speedMenu),side,FILL,0,0);
        else tracks.setVisibility(GONE);

        int chipHeight = compact ? 37 : 43;
        int lineHeight = compact ? 32 : 40;
        int railHeight = chipHeight + lineHeight;
        seek = new PlaybackRail(host,RED,false);
        seek.setContentDescription(tv ? "Seek. Select to skip with left or right." : "Seek");
        seek.setOnFocusChangeListener((v,focused)->{
            if (!focused && scrubbing) setScrubbing(false);
            v.setBackground(focused ? rounded(0x15ffffff,21,WHITE,1.6f) : null);
        });
        put(footer,seek,FILL,lineHeight,0,0);
        LinearLayout actions = stack(true);
        put(footer,actions,FILL,chipHeight,0,0);
        if(!sample && item.stream && !host.server.engaged() && !host.session.busy())
            put(actions,pill("Watch Party","Watch Party",host.session::partyScreen),WRAP,FILL,0,0);
        if (!sample && !item.stream && item.id!=LocalSession.GUEST && item.serverMediaId==0
                && (!tall || item.episode<0 || width>=440)) {
            momentsButton=pill("Moments","Moments",()->showPanel(MOMENTS));
            momentsButton.setVisibility(canManageMoments()?VISIBLE:GONE);
            put(actions,momentsButton,WRAP,FILL,0,0);
        }
        if (!sample && item.audioOnly)
            put(actions,pill("Audio quality","Audio quality",this::audioQuality),WRAP,FILL,1,0);
        else if (!sample && item.episode >= 0)
            put(actions,pill("Episodes","Episodes",this::episodeChoices),WRAP,FILL,6,0);
        if (next != null) {
            String nextLabel=host.getString(R.string.next_episode);
            nextButton = pill(tall ? "Next" : nextLabel,nextLabel,this::advance);
            put(actions,nextButton,WRAP,FILL,6,0);
        }
        put(actions,new View(host),0,1,0,1);
        elapsed = label(Catalog.formatTime(position),compact ? 12 : 15,WHITE,true);
        total = label(Catalog.formatTime(duration),compact ? 12 : 15,PAPER,false);
        put(actions,elapsed,WRAP,FILL,3,0);
        put(actions,label(" / ",compact ? 12 : 15,SECONDARY,false),WRAP,FILL,0,0);
        put(actions,total,WRAP,FILL,0,0);
        if (tall && width < 374 && item.episode >= 0) {
            total.setVisibility(GONE);
            actions.getChildAt(actions.getChildCount()-2).setVisibility(GONE);
        }
        previewPicture = new ImageView(host);
        previewPicture.setScaleType(ImageView.ScaleType.CENTER_CROP);
        previewPicture.setBackground(rounded(CARD, 12, WHITE, 1));
        previewPicture.setClipToOutline(true);
        previewPicture.setVisibility(GONE);
        controls.addView(previewPicture, place(164, 96, Gravity.BOTTOM | Gravity.START, 0, 0, 0, bottom + railHeight + 4));
        preview = label("", 15, WHITE, true);
        preview.setGravity(Gravity.CENTER);
        preview.setBackground(rounded(0xc0000000, 16, 0x30ffffff, .6f));
        preview.setVisibility(GONE);
        controls.addView(preview, place(98, 38, Gravity.BOTTOM | Gravity.START, 0, 0, 0, bottom + railHeight + 6));
        seek.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override public void onStartTrackingTouch(SeekBar bar) {
                dragging = true;
                seekLayout(true);
                removeCallbacks(hideTask);
                preview.setVisibility(VISIBLE);
            }
            @Override public void onStopTrackingTouch(SeekBar bar) {
                dragging = false;
                preview.setVisibility(GONE);
                dismissPreview();
                long time=duration*bar.getProgress()/10000;
                if (player!=null&&player.isCurrentMediaItemSeekable()&&!requestRoomControl("seek",time)) userSeek(time);
                reveal();
            }
            @Override public void onProgressChanged(SeekBar bar, int value, boolean user) {
                if (!user || player == null || duration == 0) return;
                long time = duration * value / 10000;
                elapsed.setText(Catalog.formatTime(time));
                preview.setText(Catalog.formatTime(time));
                float x = dp(gap) + bar.getX() + bar.getPaddingLeft()
                        + (bar.getWidth() - bar.getPaddingLeft() - bar.getPaddingRight()) * value / 10000f;
                preview.setTranslationX(Math.max(0, Math.min(x - dp(49), getWidth() - dp(98))));
                if (dragging) queuePreview(time, x);
                else if (player.isCurrentMediaItemSeekable()&&!requestRoomControl("seek",time)) userSeek(time);
            }
        });
        error = label("", 15, WHITE, false);
        error.setGravity(Gravity.CENTER);
        error.setMaxLines(5);
        if(error!=null)error.setVisibility(GONE);
        error.setBackground(rounded(CARD, 19, 0x28ffffff, 1));
        controls.addView(error, place(Math.min(430, width - 48), 104, Gravity.CENTER, 0, 0, 0, 0));
        badge = label(sample ? "Preview" : "",14,WHITE,true);
        badge.setGravity(Gravity.CENTER);
        badge.setBackground(rounded(0xdd141414,22,0x44ffffff,.7f));
        addView(badge,place(sample ? 164 : 178,40,Gravity.CENTER_HORIZONTAL|Gravity.TOP,
                0,tall ? 90 : top + 2,0,0));
        badge.setVisibility(sample ? VISIBLE : GONE);
        if (!tv && !sample) { touch=new NativeTouch(); setOnTouchListener(touch); }
        if (sample) {
            audio.setVisibility(GONE);
            subtitles.setVisibility(GONE);
            seek.setEnabled(false);
            play.setOnClickListener(v -> host.play(item));
            badge.setOnClickListener(v -> host.play(item));
            badge.setContentDescription("Play full video");
        }
        if (locked) setLocked(true);
        else if (host.floating()) floatingMode(true);
        else reveal();
    }

    private void dismissPreview() {
        seekLayout(false);
        removeCallbacks(previewTask);
        previewTime = -1;
        previewPicture.setVisibility(GONE);
        previewPicture.setImageDrawable(null);
    }

    private void queuePreview(long time, float x) {
        if (Build.VERSION.SDK_INT < 27 || player == null || Options.enabled(host,"low",false)) return;
        Format format = player.getVideoFormat();
        if (format == null || format.width <= 0 || format.height <= 0 ||
                format.width > 1920 || format.height > 1080) return;
        previewTime = time;
        previewPicture.setTranslationX(Math.max(0, Math.min(x - dp(82), getWidth() - dp(164))));
        previewPicture.setVisibility(GONE);
        removeCallbacks(previewTask);
        postDelayed(previewTask, 250);
    }

    private void requestPreview() {
        if (Build.VERSION.SDK_INT < 27 || previewTime < 0 || previewBusy || player == null) return;
        final long time = previewTime;
        previewBusy = true;
        host.thumbnail(() -> {
            Bitmap bitmap = null;
            MediaMetadataRetriever decoder = new MediaMetadataRetriever();
            try {
                decoder.setDataSource(host, item.uri);
                bitmap = decoder.getScaledFrameAtTime(time * 1000, MediaMetadataRetriever.OPTION_CLOSEST_SYNC, 256, 144);
            } catch (RuntimeException ignored) {
                // Unsupported media still has the exact target time.
            } finally {
                try { decoder.release(); } catch (Exception ignored) { }
            }
            Bitmap frame = bitmap;
            host.runOnUiThread(() -> {
                previewBusy = false;
                if (player == null || !(dragging || scrubbing)) return;
                if (previewTime != time) { removeCallbacks(previewTask); postDelayed(previewTask, 160); return; }
                if (frame != null) {
                    previewPicture.setImageBitmap(frame);
                    previewPicture.setVisibility(VISIBLE);
                }
            });
        });
    }

    private void setScrubbing(boolean enabled) {
        scrubbing = enabled;
        preview.setText(Catalog.formatTime(player == null ? 0 : player.getCurrentPosition()));
        preview.setTranslationX((getWidth() - dp(98)) / 2f);
        preview.setVisibility(enabled ? VISIBLE : GONE);
        if (enabled) {
            seekLayout(true);
            removeCallbacks(hideTask);
            if (player != null) queuePreview(player.getCurrentPosition(), getWidth() / 2f);
        } else {
            dismissPreview();
            scheduleHide();
        }
    }

    boolean back() {
        if (volumeShell!=null && volumeShell.getVisibility()==VISIBLE) { collapseVolume();return true; }
        if (locked) { setLocked(false); return true; }
        if (scrubbing) { setScrubbing(false); return true; }
        if (menu != null) { closePanel(); return true; }
        if (visible && player != null && (controlsPaused || tv && player.isPlaying())) { hide(); return true; }
        return false;
    }

    boolean key(KeyEvent event) {
        int key = event.getKeyCode();
        if(volumeRail!=null&&volumeRail.isFocused()&&volumeRail.getVisibility()==VISIBLE
                &&(key==KeyEvent.KEYCODE_DPAD_LEFT||key==KeyEvent.KEYCODE_DPAD_RIGHT))return false;
        boolean activate = key == KeyEvent.KEYCODE_DPAD_CENTER || key == KeyEvent.KEYCODE_ENTER || key == KeyEvent.KEYCODE_SPACE;
        if (event.getAction() == KeyEvent.ACTION_UP && activate && boosting) {
            stopBoost();
            if(play!=null)play.setPressed(false);
            return true;
        }
        if (event.getAction() != KeyEvent.ACTION_DOWN) return false;
        if (key == KeyEvent.KEYCODE_BACK || key == KeyEvent.KEYCODE_ESCAPE) {
            if (key == KeyEvent.KEYCODE_ESCAPE) { if (!back()) host.closePlayer(); return true; }
            return false;
        }
        if ((locked || interfaceLocked || host.session.guest()&&!host.session.canControl()) && MainActivity.transportKey(key)!=null) return true;
        if (locked) { unlock.setVisibility(VISIBLE); return false; }
        if (key == KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE || key == KeyEvent.KEYCODE_HEADSETHOOK || key == KeyEvent.KEYCODE_SPACE) {
            if (event.getRepeatCount() == 0) toggle();
            return true;
        }
        if (key == KeyEvent.KEYCODE_MEDIA_PLAY || key == KeyEvent.KEYCODE_MEDIA_PAUSE) {
            boolean playNow=key==KeyEvent.KEYCODE_MEDIA_PLAY;
            forgetOverlayPause();
            if (player!=null&&!requestRoomControl("pause",playNow?0:1))player.setPlayWhenReady(playNow);
            reveal();
            return true;
        }
        if (menu != null) return false;
        boolean sideways = key == KeyEvent.KEYCODE_DPAD_LEFT || key == KeyEvent.KEYCODE_DPAD_RIGHT;
        boolean confirm = key == KeyEvent.KEYCODE_DPAD_CENTER || key == KeyEvent.KEYCODE_ENTER;
        boolean arrow = sideways || key == KeyEvent.KEYCODE_DPAD_UP || key == KeyEvent.KEYCODE_DPAD_DOWN;
        if (key == KeyEvent.KEYCODE_MEDIA_REWIND || key == KeyEvent.KEYCODE_MEDIA_FAST_FORWARD) {
            jump(key == KeyEvent.KEYCODE_MEDIA_REWIND ? -skip : skip);
            return true;
        }
        if (key == KeyEvent.KEYCODE_CAPTIONS) { showPanel(TEXT); return true; }
        if (!visible && (confirm || arrow)) {
            if (sideways) jump(key == KeyEvent.KEYCODE_DPAD_LEFT ? -skip : skip);
            else revealFromUser();
            return true;
        }
        if (tv && confirm && seek.hasFocus()) {
            if (event.getRepeatCount() == 0) setScrubbing(!scrubbing);
            return true;
        }
        if (sideways && seek.hasFocus()) {
            if (!tv || scrubbing || event.isShiftPressed()) {
                jump(key == KeyEvent.KEYCODE_DPAD_LEFT ? -skip : skip);
                if (scrubbing && player != null) queuePreview(player.getCurrentPosition(), getWidth() / 2f);
                return true;
            }
            if (key == KeyEvent.KEYCODE_DPAD_LEFT) play.requestFocus(); else audio.requestFocus();
            scheduleHide();
            return true;
        }
        if (arrow || confirm) scheduleHide();
        return false;
    }

    private String streamName(Format f,boolean audio,int number) {
        JSONObject info=streamLabels.get(f);
        if(info==null){
            if(streamLabels.size()>=256)streamLabels.clear();
            info=StreamInfo.label(f,audio,number);
            streamLabels.put(f,info);
        }
        return info.optString("name","Track "+number)+(info.optBoolean("atmos")?" · Atmos":"");
    }

    private String fileName(JSONObject file,int number) {
        String result=fileLabels.get(file);
        if(result==null){
            result=StreamInfo.fileLabel(file,number).optString("name","Track "+number)+" · File";
            fileLabels.put(file,result);
        }
        return result;
    }

    private void closePanel() {
        closePanel(true);
    }

    private void closePanel(boolean resume) {
        if (menu == null) return;
        removeView(menu);
        menu = null;
        panel = null;
        controls.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_AUTO);
        controls.setDescendantFocusability(FOCUS_AFTER_DESCENDANTS);
        if (!isInTouchMode()) {
            View origin = panelOrigin!=null && panelOrigin.isShown() ? panelOrigin : info;
            origin.requestFocus();
        }
        panelOrigin=null;
        reveal();
        if (resume) panelDismissed();
    }

    private TextView choice(String name, boolean selected, Runnable action) {
        TextView row = label((selected ? "✓    " : "") + name,unit,selected?surface:ink,selected);
        row.setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
        row.setMaxLines(3);
        row.setMinHeight(dp(48));
        row.setPadding(dp(15),dp(10),dp(15),dp(10));
        menuAction(row,action,selected?ink:rowFill,corners(25));
        if (selected) row.setTextColor(new android.content.res.ColorStateList(
                new int[][]{{android.R.attr.state_focused},{android.R.attr.state_pressed},{android.R.attr.state_hovered},{}},
                new int[]{ink,ink,ink,surface}));
        put(panel, row, FILL, WRAP, 6, 0);
        return row;
    }

    private void choose(Tracks.Group group, int index) {
        if (player == null) return;
        if (panelType == TEXT) external.choose(null);
        TrackSelectionParameters.Builder selection = player.getTrackSelectionParameters().buildUpon()
                .clearOverridesOfType(panelType).setTrackTypeDisabled(panelType, group == null);
        if (group != null) selection.setOverrideForType(new TrackSelectionOverride(group.getMediaTrackGroup(), index));
        player.setTrackSelectionParameters(selection.build());
        closePanel();
    }

    private void adjust(int delta) {
        factory.delay(delta == 0 ? 0 : factory.delay() + delta);
        offset.setText(String.format(Locale.ROOT, "Subtitle sync    %+d ms", factory.delay()));
        if (external.active()) external.sync();
        else if (player != null && player.isCurrentMediaItemSeekable()) player.seekTo(player.getCurrentPosition());
    }

    private View brightnessPanel(View fallback) {
        if(!pictureActive || picture==null || !picture.advanced){
            stat("Picture","Original · Effects unavailable");
            return fallback;
        }
        PlaybackRail rail=new PlaybackRail(host,RED,true);
        rail.setContentDescription("Brightness boost");
        rail.setMax(200);
        rail.setKeyProgressIncrement(5);
        rail.setProgress(boostLevel);
        TextView percent=label(boostLevel+"%",20,WHITE,true);
        LinearLayout row=stack(true);
        put(row,rail,0,FILL,0,1);
        put(row,percent,63,FILL,9,0);
        put(panel,row,FILL,48,0,0);
        rail.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener(){
            public void onStartTrackingTouch(SeekBar s){}
            public void onStopTrackingTouch(SeekBar s){}
            public void onProgressChanged(SeekBar s,int value,boolean user){
                boostLevel=value;percent.setText(value+"%");
                if(picture!=null)picture.light(value,boostFlags);
            }
        });
        choice("Reset to 100%",false,()->rail.setProgress(100));
        return rail;
    }

    private void showPanel(int type) {
        if (player == null || menu != null || host.frontend!=null) return;
        if (type==MOMENTS && !canManageMoments()) return;
        if (scrubbing) setScrubbing(false);
        collapseVolume();
        if (touch!=null) touch.cancel();
        panelType = type;
        panelOrigin=type==MOMENTS?momentsButton:type==LIGHT?lightButton:type==TEXT?subtitles:type==AUDIO?audio:info;
        if (type==LIGHT) resumeOverlayPause();
        else pauseForOverlay(type==MOMENTS?"pauseMoments":type==INFO?"pauseInfo":"pauseTracks",false);
        reveal();
        removeCallbacks(hideTask);
        controls.setDescendantFocusability(FOCUS_BLOCK_DESCENDANTS);
        controls.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        MenuPanel overlay=new MenuPanel(host) {
            @Override protected void onMeasure(int w,int h) {
                if (type!=LIGHT) fitPanel(MeasureSpec.getSize(w),MeasureSpec.getSize(h));
                super.onMeasure(w,h);
            }
        };
        menu=overlay;
        menu.setBackgroundColor(type==LIGHT?0x00000000:0x44000000);
        menu.setOnClickListener(v -> closePanel());
        menu.setFocusable(false);
        addView(menu, new LayoutParams(FILL, FILL));
        ScrollView scroll = new ScrollView(host);
        scroll.setFillViewport(false);
        scroll.setFocusable(false);
        scroll.setOverScrollMode(OVER_SCROLL_NEVER);
        scroll.setSmoothScrollingEnabled(smoothMotion());
        scroll.setVerticalScrollBarEnabled(false);
        LinearLayout column=stack(false);
        int edge=dp(tall ? 1.1f*unit : 1.25f*unit);
        column.setPadding(edge,dp(4),edge,edge);
        if(type==LIGHT) {
            column.setClickable(true);
            column.setBackground(rounded(surface,corners(23),divider,1));
            menu.addView(column,place(Math.min(390,width-26),WRAP,Gravity.BOTTOM|Gravity.CENTER_HORIZONTAL,0,8,0,17));
        } else overlay.framePanel(column);
        String title = type==LIGHT?"Brightness":type==MOMENTS?"Moments":type==TEXT?"Subtitles":type==AUDIO?"Audio":"Playback info";
        LinearLayout heading=panelHeader(title,this::closePanel);
        put(column,heading,FILL,WRAP,0,0);
        View start=heading.getChildAt(heading.getChildCount()-1);
        start.setContentDescription("Close "+title);
        put(column,scroll,FILL,WRAP,0,1);
        panel = stack(false);
        scroll.addView(panel);
        if(type==LIGHT){start=brightnessPanel(start);}
        else if (type==MOMENTS) {
            long at=Math.max(0,Math.min(player.getCurrentPosition(),player.getDuration()-1));
            NativeMoments moments=new NativeMoments(this,at,time->{
                if (menu!=overlay || !canManageMoments() || !canAddMark(time)) return;
                userSeek(time);
                closePanel();
            },()->shareWithRoom(at));
            put(panel,moments,FILL,WRAP,0,0);
        }
        else if (type == INFO) {
            if (!sample) {
                if (canManageMoments()) choice("Moments",false,()->{
                    closePanel(false);
                    showPanel(MOMENTS);
                });
                choice("Speed    " + speed + "×", false, () -> {
                    closePanel(false);
                    speedMenu();
                });
                if(!item.audioOnly)for(int n=0;n<Options.FIT.length;n++){
                    int value=n;
                    choice("Picture    " + Options.FIT[n],resizeMode==n,()->{
                        chooseSize(value);
                        closePanel();
                    });
                }
                JSONArray videos=tracks(VIDEO);
                if(videos.length()>1)for(int i=0;i<videos.length();i++){
                    JSONObject row=videos.optJSONObject(i);
                    String name=row.optString("name");
                    if(row.optBoolean("unsupported")){
                        put(panel,label(name+"   ·   Unsupported",14,SECONDARY,false),FILL,42,3,0);
                    }else{
                        int id=row.optInt("id",-1);
                        choice(name,row.optBoolean("selected"),()->{if(selectVideo(id))closePanel();});
                    }
                }
            }
            Format format = player.getVideoFormat(), sound = player.getAudioFormat();
            DecoderCounters counters = player.getVideoDecoderCounters();
            if (format != null) {
                stat("Video", format.width + " × " + format.height + "    " + format.sampleMimeType);
                if (format.frameRate > 0) stat("Frame rate", String.format(Locale.ROOT, "%.2f fps", format.frameRate));
            }
            if (format != null) stat("Source range", Signals.video(format));
            if (!signals.videoDecoder.isEmpty()) stat("Video decoder",signals.videoDecoder);
            stat("Frame timing",factory.frameTiming());
            if (!signals.videoSignal().isEmpty()) stat("Decoder transfer",signals.videoSignal());
            stat("Display modes",Signals.display(host));
            if (sound != null) {
                stat("Audio source", Signals.audio(sound) + (sound.channelCount > 0 ? "    ·    " + sound.channelCount + " ch" : ""));
                if (!signals.audioDecoder.isEmpty()) stat("Audio decoder",signals.audioDecoder);
                stat("Audio output",audioOutput());
                if(!factory.enhancement().isEmpty())stat("Audio enhancement",factory.enhancement());
                if(equalizerPreset!=0)stat("Equalizer",equalizerStatus());
                if(tv)stat("Surround sound",factory.stereoRecovery()?"Stereo recovery":Options.TV_SOUND[Options.tvSound(host)]);
                else stat("Spatial audio",spatialAudio());
            }
            if (counters != null) {
                counters.ensureUpdated();
                stat("Rendered frames", String.valueOf(counters.renderedOutputBufferCount));
                stat("Dropped frames", String.valueOf(counters.droppedBufferCount));
                stat("Skipped buffers", String.valueOf(counters.skippedInputBufferCount+counters.skippedOutputBufferCount));
            }
        } else {
            int count = 0;
            Tracks tracks = player.getCurrentTracks();
            if (type == TEXT) {
                boolean off = !external.active() && !tracks.isTypeSelected(TEXT);
                TextView row = choice("Off", off, () -> choose(null, 0));
                if (off) start = row;
                for (int i = 0; i < captions.length(); i++) {
                    JSONObject caption = captions.optJSONObject(i);
                    if (caption == null) continue;
                    count++;
                    boolean selected = external.matches(caption);
                    String name = fileName(caption,i+1);
                    View option = choice(name, selected, () -> chooseFile(caption));
                    if (selected) start = option;
                }
            }
            for (Tracks.Group group : tracks.getGroups()) {
                if (group.getType() != type) continue;
                for (int i = 0; i < group.length; i++) {
                    int index = i;
                    Format track = group.getTrackFormat(i);
                    count++;
                    String name = streamName(track,type==AUDIO,count);
                    if (!group.isTrackSupported(i)) {
                        put(panel, label(name + "   ·   Unsupported", 14, SECONDARY, false), FILL, 42, 3, 0);
                        continue;
                    }
                    boolean selected = group.isTrackSelected(i);
                    View option = choice(name, selected, () -> choose(group, index));
                    if (selected) start = option;
                }
            }
            if (type == AUDIO && !sample) {
                choice(factory.softwareAudio() ? "Use automatic audio" : "Try software audio",false,
                        () -> restartAudio(!factory.softwareAudio()));
            }
            if (count == 0) put(panel, label("No tracks found", 15, SECONDARY, false), FILL, 42, 3, 0);
            if (type == TEXT) {
                choice("+   Add subtitle files", false, () -> {
                    closePanel();
                    host.pick(MainActivity.PICK_SUBTITLE);
                });
                offset = label(String.format(Locale.ROOT, "Subtitle sync    %+d ms", factory.delay()), 14, SECONDARY, false);
                put(panel, offset, FILL, 38, 9, 0);
                LinearLayout delays = stack(true);
                put(panel, delays, FILL, 46, 3, 0);
                for (int amount : new int[]{-50, 0, 50}) {
                    TextView option = button(amount < 0 ? "−50 ms" : amount > 0 ? "+50 ms" : "Reset", false, () -> adjust(amount));
                    option.setPadding(0, 0, 0, 0);
                    put(delays, option, 0, FILL, amount < 0 ? 0 : 6, 1);
                }
            }
        }
        if (!isInTouchMode()) start.requestFocus();
        overlay.enterPanel(column);
    }

    private void stat(String key, String value) {
        put(panel, label(key,.88f*unit,secondary,false), FILL, WRAP, 12, 0);
        TextView line = label(value,unit,ink,true);
        line.setMinHeight(dp(25));
        line.setMaxLines(3);
        put(panel,line,FILL,WRAP,0,0);
    }
}
