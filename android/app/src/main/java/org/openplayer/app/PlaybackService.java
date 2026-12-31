package org.openplayer.app;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Intent;
import android.graphics.drawable.Icon;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import java.lang.ref.WeakReference;

/** Extends the current decoder's lifetime without opening a second file or
 * torrent. The service and player callbacks all run on the main looper. */
public final class PlaybackService extends Service {
    private static final String CHANNEL = "playback";
    private static final int ID = 42;
    private static WeakReference<PlayerScreen> selected = new WeakReference<>(null);
    private static PlaybackService running;
    private static int generation;
    private final Handler main = new Handler(Looper.getMainLooper());
    private MediaSession session;
    private final Runnable expire = () -> {
        PlayerScreen owner = selected.get();
        if (running == this && owner != null && !owner.audioRequested() && !owner.pairedPlayback()) stopPlayback();
    };

    static boolean begin(MainActivity activity, PlayerScreen owner) {
        if (selected.get() == owner) return true;
        selected = new WeakReference<>(owner);
        Intent start = new Intent(activity,PlaybackService.class).putExtra("generation",++generation);
        try {
            if (Build.VERSION.SDK_INT >= 26) activity.startForegroundService(start);
            else activity.startService(start);
            return true;
        } catch (IllegalStateException | SecurityException denied) {
            selected.clear();
            return false;
        }
    }

    static boolean owns(PlayerScreen owner) { return owner != null && selected.get() == owner; }

    static void end(PlayerScreen owner) {
        if (!owns(owner)) return;
        selected.clear();
        if (running != null) running.finish();
    }

    static void changed(PlayerScreen owner) {
        if (owns(owner) && running != null) running.publish(owner);
    }

    private void transport(boolean play) {
        PlayerScreen owner = selected.get();
        if (owner != null && running == this) owner.backgroundTransport(play);
    }

    private void stopPlayback() {
        PlayerScreen owner = selected.get();
        if (owner != null && running == this) owner.stopBackground();
        else finish();
    }

    @Override public void onCreate() {
        super.onCreate();
        if (Build.VERSION.SDK_INT >= 26) {
            NotificationChannel channel=new NotificationChannel(CHANNEL,"Playback",NotificationManager.IMPORTANCE_LOW);
            channel.setShowBadge(false);
            getSystemService(NotificationManager.class).createNotificationChannel(channel);
        }
        session = new MediaSession(this, "Open Player");
        session.setCallback(new MediaSession.Callback() {
            @Override public void onPlay() { transport(true); }
            @Override public void onPause() { transport(false); }
            @Override public void onStop() { stopPlayback(); }
        },main);
    }

    private PendingIntent command(String action) {
        Intent intent = new Intent(this,PlaybackService.class).setAction(action).putExtra("generation",generation);
        return PendingIntent.getService(this,generation,intent,PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private Notification notification(String title,boolean playing) {
        Intent launch = new Intent(this,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP|Intent.FLAG_ACTIVITY_CLEAR_TOP);
        PendingIntent open = PendingIntent.getActivity(this,0,launch,PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_UPDATE_CURRENT);
        Notification.Builder builder = Build.VERSION.SDK_INT >= 26 ?
                new Notification.Builder(this,CHANNEL) : new Notification.Builder(this);
        int icon = playing ? android.R.drawable.ic_media_pause : android.R.drawable.ic_media_play;
        return builder.setSmallIcon(android.R.drawable.ic_media_play)
                .setContentTitle(title).setContentText(playing?"Playing audio":"Paused")
                .setContentIntent(open).setVisibility(Notification.VISIBILITY_PRIVATE)
                .setOnlyAlertOnce(true).setShowWhen(false).setOngoing(playing)
                .addAction(new Notification.Action.Builder(Icon.createWithResource(this,icon),
                        playing?"Pause":"Play",command(playing?"pause":"play")).build())
                .addAction(new Notification.Action.Builder(Icon.createWithResource(this,android.R.drawable.ic_menu_close_clear_cancel),
                        "Stop",command("stop")).build())
                .setDeleteIntent(command("stop"))
                .setStyle(new Notification.MediaStyle().setMediaSession(session.getSessionToken()).setShowActionsInCompactView(0,1))
                .build();
    }

    private void publish(PlayerScreen owner) {
        boolean playing = owner.audioRequested();
        String title = owner.item.label();
        session.setMetadata(new MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE,title).build());
        session.setPlaybackState(new PlaybackState.Builder()
                .setActions(PlaybackState.ACTION_PLAY_PAUSE|PlaybackState.ACTION_PLAY|PlaybackState.ACTION_PAUSE|PlaybackState.ACTION_STOP)
                .setState(playing?PlaybackState.STATE_PLAYING:PlaybackState.STATE_PAUSED,
                        PlaybackState.PLAYBACK_POSITION_UNKNOWN,playing?1f:0f).build());
        session.setActive(true);
        startForeground(ID,notification(title,playing));
        main.removeCallbacks(expire);
        if (!playing && !owner.pairedPlayback()) main.postDelayed(expire,180_000);
    }

    @Override public int onStartCommand(Intent intent,int flags,int startId) {
        running = this;
        PlayerScreen owner = selected.get();
        // A rapid return to the app may precede delivery of the start intent.
        // Honour the foreground start contract even in this race.
        if (owner == null) {
            startForeground(ID,notification(getString(R.string.app_name),false));
            finish();
        } else {
            publish(owner);
            if (intent != null && intent.getIntExtra("generation",-1)==generation) {
                String action = intent.getAction();
                if ("stop".equals(action)) stopPlayback();
                else if ("play".equals(action)||"pause".equals(action)) transport("play".equals(action));
            }
        }
        return START_NOT_STICKY;
    }

    private void finish() {
        main.removeCallbacks(expire);
        session.setActive(false);
        stopForeground(STOP_FOREGROUND_REMOVE);
        stopSelf();
    }

    @Override public void onTaskRemoved(Intent intent) { stopPlayback(); }
    @Override public void onDestroy() {
        if (running == this) running = null;
        main.removeCallbacks(expire);
        session.release();
        super.onDestroy();
    }
    @Override public IBinder onBind(Intent intent) { return null; }
}
