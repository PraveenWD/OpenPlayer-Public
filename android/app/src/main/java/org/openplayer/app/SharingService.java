package org.openplayer.app;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Intent;
import android.graphics.drawable.Icon;
import android.net.ConnectivityManager;
import android.net.NetworkCapabilities;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;

import java.lang.ref.WeakReference;

/** Keep an explicitly started LAN session alive independently of the local
 * decoder. No file paths, pairing codes or restart tokens leave the process. */
public final class SharingService extends Service {
    interface Link {
        boolean guest();
        boolean hasPeerOrCode();
        String notificationTitle();
        void leave();
    }

    private static final String CHANNEL = "sharing";
    private static final int ID = 43;
    private static WeakReference<Link> current = new WeakReference<>(null);
    private static SharingService running;
    private static int generation;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final Runnable renew = this::keepConnected;
    private PowerManager.WakeLock cpu;
    private WifiManager.WifiLock wifi;

    static boolean owns(Link server) {
        return server != null && current.get() == server;
    }

    // Called only from a successful connection while the Activity is visible.
    static boolean begin(MainActivity activity, Link server) {
        if (owns(server)) return true;
        if (!activity.onScreen()) return false;
        current = new WeakReference<>(server);
        Intent start = new Intent(activity, SharingService.class).putExtra("generation", ++generation);
        try {
            if (Build.VERSION.SDK_INT >= 26) activity.startForegroundService(start);
            else activity.startService(start);
            return true;
        } catch (IllegalStateException | SecurityException denied) {
            current.clear();
            return false;
        }
    }

    static void changed(Link server) {
        if (owns(server) && running != null) running.keepConnected();
    }

    static void end(Link server) {
        if (!owns(server)) return;
        current.clear();
        if (running != null) running.finish();
    }

    @Override public void onCreate() {
        super.onCreate();
        if (Build.VERSION.SDK_INT >= 26) {
            NotificationChannel channel = new NotificationChannel(CHANNEL,"Local sharing",NotificationManager.IMPORTANCE_LOW);
            channel.setShowBadge(false);
            getSystemService(NotificationManager.class).createNotificationChannel(channel);
        }
    }

    private Notification notification(Link server) {
        Intent launch = new Intent(this, MainActivity.class)
                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_CLEAR_TOP);
        Intent disconnect = new Intent(this, SharingService.class).setAction("disconnect")
                .putExtra("generation",generation);
        int flags = PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT;
        PendingIntent stop = PendingIntent.getService(this,generation,disconnect,flags);
        Notification.Builder builder = Build.VERSION.SDK_INT >= 26
                ? new Notification.Builder(this, CHANNEL) : new Notification.Builder(this);
        boolean guest = server != null && server.guest();
        String title = server == null ? "Local Share" : server.notificationTitle();
        return builder.setSmallIcon(android.R.drawable.stat_sys_upload)
                .setContentTitle(title).setContentText("Connected over the local network")
                .setContentIntent(PendingIntent.getActivity(this,0,launch,flags))
                .setOnlyAlertOnce(true).setShowWhen(false).setOngoing(true)
                .setVisibility(Notification.VISIBILITY_PRIVATE)
                .addAction(new Notification.Action.Builder(
                        Icon.createWithResource(this,android.R.drawable.ic_menu_close_clear_cancel),
                        guest ? "Disconnect" : "Stop sharing",stop).build())
                .build();
    }

    private void releaseLocks() {
        main.removeCallbacks(renew);
        if (wifi != null && wifi.isHeld()) wifi.release();
        if (cpu != null && cpu.isHeld()) cpu.release();
    }

    // Older devices power down the radio separately from the CPU when
    // locked. Wired TVs and phones without a Wi-Fi service need only the CPU.
    @SuppressWarnings("deprecation")
    private void keepRadio() {
        try {
            if (wifi == null) {
                WifiManager manager = (WifiManager) getApplicationContext().getSystemService(WIFI_SERVICE);
                ConnectivityManager connection = getSystemService(ConnectivityManager.class);
                if (manager == null || connection == null) return;
                NetworkCapabilities caps = connection.getNetworkCapabilities(connection.getActiveNetwork());
                if (caps == null || !caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) return;
                wifi = manager.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF,"OpenPlayer:sharing");
                wifi.setReferenceCounted(false);
            }
            if (!wifi.isHeld()) wifi.acquire();
        } catch (SecurityException | UnsupportedOperationException unavailable) {
            // The CPU lease must still be renewed if this service is missing.
        }
    }

    private void keepConnected() {
        Link server = current.get();
        if (running != this || server == null || !server.hasPeerOrCode()) {
            releaseLocks();
            return;
        }
        try {
            if (cpu == null) {
                cpu = getSystemService(PowerManager.class).newWakeLock(
                        PowerManager.PARTIAL_WAKE_LOCK,"OpenPlayer:local-share");
                cpu.setReferenceCounted(false);
            }
            // A bounded lease protects the network worker with the display off.
            // A host without a peer or a live pairing code can sleep normally.
            cpu.acquire(120_000L);
            keepRadio();
            main.removeCallbacks(renew);
            main.postDelayed(renew,60_000L);
        } catch (SecurityException unavailable) {
            releaseLocks();
        }
    }

    @Override public int onStartCommand(Intent intent,int flags,int startId) {
        running = this;
        Link server = current.get();
        // Even an immediate Stop can race delivery of the original start.
        startForeground(ID,notification(server));
        if (server == null) finish();
        else if (intent != null && "disconnect".equals(intent.getAction())
                && generation == intent.getIntExtra("generation",-1)) server.leave();
        else keepConnected();
        return START_NOT_STICKY;
    }

    private void finish() {
        releaseLocks();
        stopForeground(STOP_FOREGROUND_REMOVE);
        stopSelf();
    }

    @Override public void onTaskRemoved(Intent intent) {
        Link server = current.get();
        if (running == this && server != null) server.leave();
        else finish();
    }

    @Override public void onDestroy() {
        releaseLocks();
        if (running == this) running = null;
        super.onDestroy();
    }

    @Override public IBinder onBind(Intent intent) { return null; }
}
