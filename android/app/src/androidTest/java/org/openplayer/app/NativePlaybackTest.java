package org.openplayer.app;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

import android.app.Instrumentation;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.SystemClock;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;

import androidx.media3.common.Player;
import androidx.media3.ui.PlayerView;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;

import org.json.JSONArray;
import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;

import java.util.Map;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.BooleanSupplier;
import java.util.function.Supplier;

/** Opt-in test for an isolated install. Supply -e nativePlayback with an
 * explicit MediaStore video URI, app cache filename or existing fixture name.
 * No scan, network or deletion of device files is involved. */
@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
@RunWith(AndroidJUnit4.class)
public final class NativePlaybackTest {
    private final Instrumentation harness=InstrumentationRegistry.getInstrumentation();
    private MainActivity host;
    private Catalog.Video sample;
    private boolean imported;
    private SharedPreferences preferences;
    private Map<String,?> before;
    private final String[] flags={"asked","doubleTap","gestures","pauseControls","pausePhoneControls",
            "pauseMoments","pauseSpeed","pauseTracks","pauseInfo","pauseEpisodes"};
    private final String[] disabled={"resume","online","autoscan","volumeSave","previews","autoPip"};
    private final String[] settings={"hide","skip","rate","sleep","backgroundAudio"};

    private <T> T main(Supplier<T> call) {
        AtomicReference<T> result=new AtomicReference<>();
        harness.runOnMainSync(()->result.set(call.get()));
        return result.get();
    }

    private void await(String description,BooleanSupplier ready) {
        long deadline=SystemClock.elapsedRealtime()+30000;
        do {
            if (main(ready::getAsBoolean)) return;
            SystemClock.sleep(60);
        } while (SystemClock.elapsedRealtime()<deadline);
        fail("Timed out waiting for "+description);
    }

    private static View find(View v,String name) {
        if (v==null || v.getVisibility()!=View.VISIBLE) return null;
        if (name.contentEquals(String.valueOf(v.getContentDescription())) ||
                (v instanceof TextView && name.contentEquals(((TextView)v).getText()))) return v;
        if (v instanceof ViewGroup) {
            ViewGroup group=(ViewGroup)v;
            for (int i=0;i<group.getChildCount();i++) {
                View found=find(group.getChildAt(i),name);
                if (found!=null) return found;
            }
        }
        return null;
    }

    private void press(String name) {
        assertTrue("Missing control "+name,main(()->{
            View v=find(host.player,name);
            return v!=null && v.isEnabled() && v.performClick();
        }));
    }

    private Player decoder() {
        return host.player==null?null:((PlayerView)host.player.getChildAt(0)).getPlayer();
    }

    private void playing() {
        await("decoded playback",()->decoder()!=null && decoder().isPlaying()
                && decoder().isCurrentMediaItemSeekable() && decoder().getDuration()>=20000);
    }

    private void proof(String stage) {
        if (!"1".equals(InstrumentationRegistry.getArguments().getString("capture"))) return;
        SystemClock.sleep(700);
        android.util.Log.i("OPChecks","native "+stage);
        SystemClock.sleep(2400);
    }

    @Before public void open() throws Exception {
        String spec=InstrumentationRegistry.getArguments().getString("nativePlayback");
        assumeTrue("An explicit test video is required",spec!=null && !spec.isEmpty());
        preferences=Options.store(harness.getTargetContext());
        before=preferences.getAll();
        SharedPreferences.Editor setup=preferences.edit();
        for(String key:flags) setup.putBoolean(key,true);
        for(String key:disabled) setup.putBoolean(key,false);
        setup.putInt("hide",Options.storedIndex("hide",Options.HIDE_TIMES.length-1))
                .putInt("rate",2).putInt("skip",1).putInt("sleep",0).apply();
        MainActivity.testNativeControls=true;
        Intent launch=new Intent(harness.getTargetContext(),MainActivity.class);
        launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK|Intent.FLAG_ACTIVITY_CLEAR_TASK);
        host=(MainActivity)harness.startActivitySync(launch);
        await("native Home",()->find(host.findViewById(android.R.id.content),"Home")!=null);
        for(Catalog.Video item:host.library.videos) {
            if (item.name.equals(spec) || item.uri.toString().equals(spec)) { sample=item; break; }
        }
        if(sample==null) {
            Uri uri=Uri.parse(spec);
            if(uri.getScheme()==null && !spec.contains("/") && !spec.contains("\\")) {
                java.io.File clip=new java.io.File(host.getCacheDir(),spec);
                assertTrue("Missing test clip in cache",clip.isFile());
                uri=Uri.fromFile(clip);
            }
            assertTrue("Use a MediaStore URI or app cache filename",
                    "media".equals(uri.getAuthority()) && "content".equals(uri.getScheme())
                            || "file".equals(uri.getScheme()) && new java.io.File(uri.getPath()).getCanonicalFile()
                                    .getParentFile().equals(host.getCacheDir().getCanonicalFile()));
            try(android.os.ParcelFileDescriptor fd=host.getContentResolver().openFileDescriptor(uri,"r")) {
                assertNotNull("Test clip is not readable",fd);
            }
            String name=InstrumentationRegistry.getArguments().getString("nativeName","Night Drive.mp4");
            long id=Catalog.add(new JSONArray().put(LocalInterface.object("location",uri.toString(),"name",name))).getLong(0);
            Catalog.Library snapshot=Catalog.read();
            sample=snapshot.find(id);
            imported=true;
            harness.runOnMainSync(()->host.library=snapshot);
        }
        assertNotNull(sample);
        assertEquals("Use a disposable fixture with no existing bookmarks",0,Catalog.marks(sample.id,null,null).length());
        harness.runOnMainSync(()->host.play(sample));
        playing();
        await("visible controls",()->find(host.player,"Playback info")!=null && host.player.getWidth()>0);
    }

    @After public void finish() throws Exception {
        MainActivity.testNativeControls=false;
        if (preferences==null) return;
        try {
            if (host!=null) harness.runOnMainSync(()->{host.closePlayer();host.finish();});
            if (imported && sample!=null) Catalog.remove(sample);
        } finally {
            SharedPreferences.Editor restore=preferences.edit();
            for(String[] keys:new String[][]{flags,disabled,settings}) for(String key:keys) {
                Object value=before.get(key);
                if(value instanceof Boolean) restore.putBoolean(key,(Boolean)value);
                else if(value instanceof Integer) restore.putInt(key,(Integer)value);
                else restore.remove(key);
            }
            restore.apply();
        }
    }

    @Test public void backgroundAudioHonoursPauseAndRestoresVideo() {
        preferences.edit().putBoolean("backgroundAudio",true).apply();
        final int videoType=androidx.media3.common.C.TRACK_TYPE_VIDEO;
        Player original=main(this::decoder);
        await("visible video track",()->original.getCurrentTracks().isTypeSelected(videoType));
        harness.runOnMainSync(()->host.moveTaskToBack(true));
        await("background decoder",()->!host.onScreen() && PlaybackService.owns(host.player)
                && decoder()==original && !original.getCurrentTracks().isTypeSelected(videoType));
        long start=main(original::getCurrentPosition);
        await("audio advances",()->original.isPlaying() && original.getCurrentPosition()>=start+1000);
        harness.runOnMainSync(()->host.player.backgroundTransport(false));
        await("notification pauses",()->!original.isPlaying() && !original.getPlayWhenReady());
        long paused=main(original::getCurrentPosition);
        SystemClock.sleep(500);
        assertEquals(paused,(long)main(original::getCurrentPosition),50);
        harness.runOnMainSync(()->host.player.backgroundTransport(true));
        await("notification resumes",()->original.isPlaying() && original.getCurrentPosition()>=paused+600);
        harness.runOnMainSync(()->{
            host.player.backgroundTransport(false);
            host.startActivity(new Intent(host,MainActivity.class)
                    .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP|Intent.FLAG_ACTIVITY_REORDER_TO_FRONT));
        });
        await("paused video restored",()->host.onScreen() && decoder()==original && !PlaybackService.owns(host.player)
                && original.getCurrentTracks().isTypeSelected(videoType) && !original.getPlayWhenReady());
        preferences.edit().putBoolean("backgroundAudio",false).apply();
        harness.runOnMainSync(original::play);
        playing();
        harness.runOnMainSync(()->host.moveTaskToBack(true));
        await("disabled option releases background decoder",()->!host.onScreen() && decoder()==null);
        assertFalse(main(()->PlaybackService.owns(host.player)));
    }

    @Test public void pauseOwnershipAndBookmarks() throws Exception {
        // The controls shown by initial layout/decoder readiness never pause playback.
        playing();
        harness.runOnMainSync(()->host.player.performClick());
        await("controls hidden",()->find(host.player,"Playback info")==null);
        harness.runOnMainSync(()->host.player.performClick());
        await("user-revealed controls paused",()->!decoder().getPlayWhenReady());
        harness.runOnMainSync(()->host.player.performClick());
        playing();
        await("controls hidden again",()->find(host.player,"Playback info")==null);
        harness.runOnMainSync(()->decoder().pause());
        await("paused transport",()->find(host.player,"Audio")!=null);
        press("Audio");
        press("Close Audio");
        assertFalse("Manual pause was lost",main(()->decoder().getPlayWhenReady()));
        harness.runOnMainSync(()->decoder().play());
        playing();
        press("Subtitles");
        await("pauseTracks",()->!decoder().getPlayWhenReady());
        proof("tracks");
        press("Close Subtitles");
        playing();
        press("Playback speed");
        await("pauseSpeed",()->host.prompt!=null && !decoder().getPlayWhenReady());
        harness.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK);
        playing();
        press("Playback info");
        await("pauseInfo",()->!decoder().getPlayWhenReady());
        proof("info");
        press("Close Playback info");
        playing();
        if (main(()->find(host.player,"Moments")==null)) press("Playback info");
        press("Moments");
        await("pauseMoments and loaded bookmarks",()->!decoder().getPlayWhenReady() &&
                find(host.player,"Add bookmark")!=null);
        press("Add bookmark");
        await("bookmark stored",()->find(host.player,"Bookmarked")!=null);
        JSONArray saved=Catalog.marks(sample.id,null,null);
        assertEquals(1,saved.length());
        long at=saved.getLong(0);
        String time=Catalog.formatTime(at)+String.format(java.util.Locale.ROOT,".%03d",at%1000);
        proof("moments");
        press("Remove bookmark at "+time);
        await("bookmark removed",()->find(host.player,"No bookmarks yet")!=null);
        assertEquals(0,Catalog.marks(sample.id,null,null).length());
        press("Close Moments");
        playing();
        press("Playback info");
        harness.runOnMainSync(()->host.player.key(new KeyEvent(KeyEvent.ACTION_DOWN,KeyEvent.KEYCODE_MEDIA_PAUSE)));
        press("Close Playback info");
        assertFalse("Media pause supersedes overlay",main(()->decoder().getPlayWhenReady()));
        harness.runOnMainSync(()->decoder().play());
        playing();
        press("Playback info");
        harness.runOnMainSync(()->host.player.suspendPlayback());
        press("Close Playback info");
        assertFalse("Suspended playback cannot restart from a panel",main(()->decoder().getPlayWhenReady()));
    }

    private void swipe(float x,float y,float toX,float toY) {
        harness.runOnMainSync(()->{
            long down=SystemClock.uptimeMillis();
            for(int action:new int[]{MotionEvent.ACTION_DOWN,MotionEvent.ACTION_MOVE,MotionEvent.ACTION_UP}) {
                MotionEvent e=MotionEvent.obtain(down,down+action*2L,action,
                        host.player.getWidth()*(action==MotionEvent.ACTION_DOWN?x:toX),
                        host.player.getHeight()*(action==MotionEvent.ACTION_DOWN?y:toY),0);
                try { host.player.dispatchTouchEvent(e); } finally { e.recycle(); }
            }
        });
    }

    @Test public void phoneTapAndSwipesUseThePlayerWindow() {
        assumeTrue(!Options.television(host));
        harness.runOnMainSync(()->{decoder().pause();decoder().seekTo(1000);});
        await("paused at one second",()->decoder().getCurrentPosition()==1000);
        swipe(.92f,.45f,.92f,.45f);
        swipe(.92f,.45f,.92f,.45f);
        await("double-tap uses 10 s skip",()->decoder().getCurrentPosition()==11000);
        swipe(.09f,.46f,.30f,.46f);
        await("horizontal swipe seek",()->decoder().getCurrentPosition()>14000);
        float original=main(()->host.getWindow().getAttributes().screenBrightness);
        swipe(.09f,.46f,.09f,original>=.5f?.66f:.26f);
        float current=main(()->host.getWindow().getAttributes().screenBrightness);
        assertTrue(current>=.03f && current<=1 && current!=original);
        swipe(.92f,.45f,.92f,.67f);
        assertTrue(main(()->decoder().getVolume()<.9f && decoder().getVolume()>.5f));
        assertFalse("Swipes must preserve pause",main(()->decoder().getPlayWhenReady()));
        preferences.edit().putBoolean("gestures",false).apply();
        long same=main(()->decoder().getCurrentPosition());
        swipe(.09f,.46f,.30f,.46f);
        assertEquals(same,(long)main(()->decoder().getCurrentPosition()));
    }
}
