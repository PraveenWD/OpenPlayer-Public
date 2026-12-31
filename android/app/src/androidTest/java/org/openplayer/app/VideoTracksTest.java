package org.openplayer.app;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

import android.app.Instrumentation;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.SystemClock;

import androidx.media3.common.C;
import androidx.media3.common.Format;
import androidx.media3.common.MimeTypes;
import androidx.media3.common.Player;
import androidx.media3.common.TrackGroup;
import androidx.media3.common.TrackSelectionParameters;
import androidx.media3.common.Tracks;
import androidx.media3.common.text.Cue;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.ui.PlayerView;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Map;
import java.util.concurrent.Callable;
import java.util.concurrent.FutureTask;

@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
@RunWith(AndroidJUnit4.class)
public final class VideoTracksTest {
    private static final long ITEM=9_007_199_254_740_000L;
    private static final int VIDEO=C.TRACK_TYPE_VIDEO;

    private static Tracks.Group group(String id,Format format,int support,boolean selected){
        return new Tracks.Group(new TrackGroup(id,format),false,new int[]{support},new boolean[]{selected});
    }

    @Test public void rowsExcludeArtworkAndKeepLiveGroupIds()throws Exception{
        Format unknown=new Format.Builder().setSampleMimeType(MimeTypes.VIDEO_H264).build();
        Format main=unknown.buildUpon().setWidth(1920).setHeight(1080).setFrameRate(24).build();
        Format angle=unknown.buildUpon().setRoleFlags(C.ROLE_FLAG_ALTERNATE).setFrameRate(23.976f).build();
        Format image=new Format.Builder().setSampleMimeType(MimeTypes.IMAGE_JPEG).build();
        Format sound=new Format.Builder().setSampleMimeType(MimeTypes.AUDIO_AAC).build();
        Tracks tracks=new Tracks(Arrays.asList(
                group("audio",sound,C.FORMAT_HANDLED,true),
                group("main",main,C.FORMAT_HANDLED,true),
                group("image",image,C.FORMAT_HANDLED,false),
                group("cover",main.buildUpon().setLabel("Album Art").build(),C.FORMAT_HANDLED,false),
                group("seek",main.buildUpon().setRoleFlags(C.ROLE_FLAG_TRICK_PLAY).build(),C.FORMAT_HANDLED,false),
                group("angle",angle,C.FORMAT_HANDLED,false),
                group("legacy",unknown,C.FORMAT_UNSUPPORTED_SUBTYPE,false),
                group("grid",main.buildUpon().setTileCountHorizontal(5).setTileCountVertical(5).build(),C.FORMAT_HANDLED,false),
                group("thumbnail",main.buildUpon().setLabel("Thumbnail").build(),C.FORMAT_HANDLED,false)));
        VideoTracks videos=new VideoTracks();
        JSONArray rows=videos.rows(tracks);
        assertEquals(3,rows.length());
        assertEquals("Video 1 · 1920 × 1080 · 24 fps",rows.getJSONObject(0).getString("name"));
        assertTrue(rows.getJSONObject(0).getBoolean("selected"));
        assertEquals("Video 2 · 23.976 fps",rows.getJSONObject(1).getString("name"));
        assertFalse(rows.getJSONObject(1).getBoolean("selected"));
        assertEquals(5*65536,rows.getJSONObject(1).getInt("id"));
        assertEquals("Video 3",rows.getJSONObject(2).getString("name"));
        assertTrue(rows.getJSONObject(2).getBoolean("unsupported"));
        assertNotNull(VideoTracks.selection(tracks,5*65536));
        for(long invalid:new long[]{-1,0,65537,2*65536,3*65536,4*65536,6*65536,
                7*65536,8*65536,9*65536,Integer.MAX_VALUE,0x100010000L})
            assertNull(VideoTracks.selection(tracks,invalid));
        assertEquals(0,videos.rows(Tracks.EMPTY).length());
    }

    @Test public void alternateFormatsInOneGroupUseTheirOwnIndex()throws Exception{
        Format first=new Format.Builder().setSampleMimeType(MimeTypes.VIDEO_H264).setWidth(640).setHeight(360).build();
        Format second=first.buildUpon().setWidth(320).setHeight(180).build();
        Tracks.Group group=new Tracks.Group(new TrackGroup("camera",first,second),false,
                new int[]{C.FORMAT_HANDLED,C.FORMAT_HANDLED},new boolean[]{false,true});
        Tracks tracks=new Tracks(java.util.Collections.singletonList(group));
        JSONArray rows=new VideoTracks().rows(tracks);
        assertEquals("Video 2 · 320 × 180",rows.getJSONObject(1).getString("name"));
        assertEquals(1,rows.getJSONObject(1).getInt("id"));
        assertTrue(rows.getJSONObject(1).getBoolean("selected"));
        assertEquals(java.util.Collections.singletonList(1),VideoTracks.selection(tracks,1).trackIndices);
    }

    private final Instrumentation device=InstrumentationRegistry.getInstrumentation();
    private MainActivity activity;

    private <T> T main(Callable<T> action)throws Exception{
        FutureTask<T> result=new FutureTask<>(action);
        device.runOnMainSync(result);
        return result.get();
    }

    private ExoPlayer player(){
        PlayerScreen screen=activity.player;
        if(screen!=null)for(int i=0;i<screen.getChildCount();i++){
            if(screen.getChildAt(i) instanceof PlayerView)
                return (ExoPlayer)((PlayerView)screen.getChildAt(i)).getPlayer();
        }
        return null;
    }

    private void await(String label,Callable<Boolean> ready)throws Exception{
        long deadline=SystemClock.elapsedRealtime()+20_000;
        while(SystemClock.elapsedRealtime()<deadline){
            if(main(()->{
                ExoPlayer exo=player();
                if(exo==null)return false;
                assertNull("Decoder error",exo.getPlayerError());
                return exo.getPlaybackState()==Player.STATE_READY&&ready.call();
            }))return;
            SystemClock.sleep(80);
        }
        fail("Timed out waiting for "+label);
    }

    private void command(String action,Object... fields)throws Exception{
        JSONObject command=LocalInterface.object(fields).put("action",action);
        main(()->{activity.player.command(action,command);return null;});
    }

    private boolean caption(){
        for(Cue cue:activity.player.activeCues())
            if(cue.text!=null&&cue.text.toString().contains("Angle sync"))return true;
        return false;
    }

    @SuppressWarnings("deprecation")
    private static File createCaption(Context context)throws Exception{
        for(File root:context.getExternalMediaDirs()){
            if(root==null)continue;
            File folder=new File(root,"Subtitles");
            if(!folder.isDirectory()&&!folder.mkdirs())continue;
            File file=File.createTempFile("op-angle-", ".srt",folder);
            try(FileOutputStream out=new FileOutputStream(file)){
                // At 5 s this cue is visible only with both nonzero offsets.
                out.write("1\n00:00:04,200 --> 00:00:04,600\nAngle sync\n\n".getBytes(StandardCharsets.UTF_8));
            }
            return file;
        }
        throw new AssertionError("Missing app subtitle transfer directory");
    }

    private void awaitVideo(int row,int width,int height)throws Exception{
        await("paused "+width+" × "+height,()->{
            ExoPlayer exo=player();
            Format decoded=exo.getVideoFormat();
            JSONArray live=activity.player.tracks(VIDEO);
            return !exo.getPlayWhenReady()&&decoded!=null&&decoded.width==width&&decoded.height==height
                    &&exo.getVideoSize().width==width&&exo.getVideoSize().height==height
                    &&live.getJSONObject(row).getBoolean("selected")
                    &&!live.getJSONObject(1-row).getBoolean("selected");
        });
    }

    private TrackSelectionParameters nonVideoChoices()throws Exception{
        return main(()->player().getTrackSelectionParameters().buildUpon().clearOverridesOfType(VIDEO).build());
    }

    /** Optional fixture. Open the test file directly without importing it into the library. */
    @Test public void switchAndRestoreWhilePaused()throws Exception{
        assumeTrue("Pass -e frames OPFrames with angles.mp4",
                "OPFrames".equals(InstrumentationRegistry.getArguments().getString("frames")));
        Context context=device.getTargetContext();
        File file=new File(context.getFilesDir(),"OPFrames/angles.mp4");
        assertTrue("Missing OPFrames/angles.mp4",file.isFile());
        Catalog.Video fixture=new Catalog.Video(LocalInterface.object("id",ITEM,"name","angles.mp4",
                "location",Uri.fromFile(file).toString(),"title","Angle fixture","position",0,
                "duration",20_000,"finished",false));
        File sidecar=createCaption(context);
        SharedPreferences prefs=Options.store(context);
        Map<String,?> saved=prefs.getAll();
        boolean previousNative=MainActivity.testNativeControls;
        try{
            MainActivity.testNativeControls=true;
            prefs.edit().putBoolean("asked",true).putBoolean("online",false)
                    .putBoolean("autoscan",false).putBoolean("resume",false).apply();
            activity=(MainActivity)device.startActivitySync(new Intent(context,MainActivity.class)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK|Intent.FLAG_ACTIVITY_CLEAR_TASK));
            device.runOnMainSync(()->activity.restart(fixture));
            await("two video streams and AAC",()->activity.player.tracks(VIDEO).length()==2
                    &&player().getAudioFormat()!=null&&player().getVideoSize().width>0);
            ExoPlayer original=main(this::player);
            device.runOnMainSync(()->{original.pause();original.setVolume(0);original.seekTo(5_000);});
            await("paused at 5 seconds",()->!original.getPlayWhenReady()
                    &&Math.abs(original.getCurrentPosition()-5_000)<=50);
            JSONArray live=main(()->activity.player.tracks(VIDEO));
            assertEquals("Video 1 · 640 × 360 · 24 fps",live.getJSONObject(0).getString("name"));
            assertEquals("Video 2 · 320 × 180 · 24 fps",live.getJSONObject(1).getString("name"));
            int first=live.getJSONObject(0).getInt("id"),second=live.getJSONObject(1).getInt("id");
            if(!live.getJSONObject(0).getBoolean("selected"))command("videoTrack","item",ITEM,"id",first);
            awaitVideo(0,640,360);
            int audio=main(()->activity.player.tracks(C.TRACK_TYPE_AUDIO).getJSONObject(0).getInt("id"));
            command("track","kind","audio","id",audio);
            JSONArray captions=new JSONArray().put(LocalTracks.track(sidecar));
            device.runOnMainSync(()->activity.player.replaceTracks(captions));
            command("track","kind","subtitles","id",-2);
            command("audioDelay","value",400);
            command("delay","value",1_000);
            await("external caption with both offsets",this::caption);
            long paused=main(original::getCurrentPosition);
            TrackSelectionParameters before=main(original::getTrackSelectionParameters);
            TrackSelectionParameters other=nonVideoChoices();
            command("track","kind","video","id",-1);
            command("track","kind","unknown","id",-1);
            command("videoTrack","item",ITEM+1,"id",second);
            command("videoTrack","item",Long.toString(ITEM),"id",second);
            command("videoTrack","id",second);
            for(Object bad:new Object[]{audio,-1,Integer.MAX_VALUE,second+0.25,second+0x100000000L,
                    Integer.toString(second),true,JSONObject.NULL})command("videoTrack","item",ITEM,"id",bad);
            assertEquals(before,main(original::getTrackSelectionParameters));
            assertTrue(main(this::caption));
            for(int row:new int[]{1,0}){
                command("videoTrack","item",ITEM,"id",row==1?second:first);
                awaitVideo(row,row==1?320:640,row==1?180:360);
                assertSame(original,main(this::player));
                assertFalse(main(original::getPlayWhenReady));
                assertTrue(Math.abs(main(original::getCurrentPosition)-paused)<=50);
                assertEquals(other,nonVideoChoices());
                assertTrue(main(()->activity.player.tracks(C.TRACK_TYPE_AUDIO).getJSONObject(0).getBoolean("selected")));
                assertTrue(main(()->activity.player.tracks(C.TRACK_TYPE_TEXT).getJSONObject(1).getBoolean("selected")));
                assertTrue(main(this::caption));
            }
        }finally{
            if(activity!=null){
                device.runOnMainSync(activity::finish);
                device.waitForIdleSync();
            }
            MainActivity.testNativeControls=previousNative;
            SharedPreferences.Editor restore=prefs.edit();
            for(String key:new String[]{"asked","online","autoscan","resume"}){
                if(saved.containsKey(key))restore.putBoolean(key,(Boolean)saved.get(key));
                else restore.remove(key);
            }
            restore.apply();
            assertTrue("Remove generated subtitle",sidecar.delete());
        }
    }
}
