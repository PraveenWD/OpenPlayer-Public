package org.openplayer.app;

import static org.junit.Assert.*;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;

@RunWith(AndroidJUnit4.class)
public final class TorrentStreamTest {
    @Test public void savedStreamRestoresPositionLabelsAndKeepsPrivateDataNative()throws Exception{
        android.content.Context context=androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().getTargetContext();
        Catalog.open(context);
        String tracker="https://example.invalid/fixture-history";
        String name="Remote.S03E02.mkv";
        String metainfo="d8:announce"+tracker.length()+":"+tracker
                +"4:infod6:lengthi1000e4:name"+name.length()+":"+name+"12:piece lengthi16384e6:pieces20:01234567890123456789ee";
        long pending=new JSONObject(TorrentStream.inspect(metainfo.getBytes(StandardCharsets.UTF_8))).getLong("token");
        long id=0;
        try{
            id=TorrentStream.remember(pending,1);
            assertTrue(id>0);
            assertEquals(id,TorrentStream.remember(pending,1));
            android.graphics.Bitmap image=android.graphics.Bitmap.createBitmap(64,32,android.graphics.Bitmap.Config.ARGB_8888);
            image.eraseColor(android.graphics.Color.BLUE);
            java.io.ByteArrayOutputStream bytes=new java.io.ByteArrayOutputStream();
            assertTrue(image.compress(android.graphics.Bitmap.CompressFormat.JPEG,82,bytes));
            image.recycle();
            assertNull(TorrentStream.loadCover(id));
            TorrentStream.saveCover(id,bytes.toByteArray());
            assertArrayEquals(bytes.toByteArray(),TorrentStream.loadCover(id));
            Catalog.clearShelves(false);
            assertNull(TorrentStream.loadCover(id));
            TorrentStream.saveCover(id,bytes.toByteArray());
            Catalog.progress(id,13500,84000,false);
            Catalog.streamTracks(id,new JSONObject("{\"audio\":[{\"id\":1,\"name\":\"Tamil 5.1\"}]}"));
            Catalog.Library snapshot=Catalog.read();
            Catalog.Video video=snapshot.find(id);
            assertTrue(video.stream);
            assertEquals(3,video.season);
            assertEquals(2,video.episode);
            assertEquals(13500,video.position);
            assertFalse(snapshot.publicJson.contains(android.util.Base64.encodeToString(bytes.toByteArray(),android.util.Base64.NO_WRAP)));
            assertArrayEquals(bytes.toByteArray(),TorrentStream.loadCover(id));
            assertTrue(snapshot.publicJson.contains("\"stream\":true"));
            assertFalse(snapshot.publicJson.contains("opstream:"));
            assertFalse(snapshot.publicJson.contains("fixture-history"));
            StreamInfo tracks=new StreamInfo(context,video);
            assertEquals("Tamil 5.1",tracks.visible().getJSONArray("audio").getJSONObject(0).getString("name"));
            byte[] secret="sample".getBytes(StandardCharsets.UTF_8);
            byte[] encrypted=TorrentStream.protect(secret.clone(),true);
            assertNotNull(encrypted);
            assertArrayEquals(secret,TorrentStream.protect(encrypted,false));
            encrypted[encrypted.length-1]^=1;
            assertNull(TorrentStream.protect(encrypted,false));
        }finally{
            TorrentStream.release(pending);
            if(id>0)Catalog.remove(Catalog.read().find(id));
        }
        assertNull(TorrentStream.loadCover(id));
        assertEquals(0,TorrentStream.reopen(id,true,false,null));
    }

    @Test public void proxyIsDeviceProtectedAndOneTimeConsentDoesNotSurviveReopening()throws Exception{
        org.junit.Assume.assumeTrue("OPTests".equals(
                androidx.test.platform.app.InstrumentationRegistry.getArguments().getString("fixture")));
        Catalog.open(androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().getTargetContext());
        // Match both Stream entry points. Direct consent is blocked until the
        // local privacy preference has been read, even on a clean install.
        JSONObject initial=new JSONObject(TorrentStream.proxy(null,null,null));
        assertFalse(initial.getBoolean("only"));
        String provider="https://proxy.example:8443";
        String tracker="udp://tracker.example:4444";
        String meta="d8:announce"+tracker.length()+":"+tracker
                +"4:infod6:lengthi1000e4:name8:Tide.mp412:piece lengthi16384e6:pieces20:01234567890123456789ee";
        long pending=0,id=0;
        try{
            assertFalse(new JSONObject(TorrentStream.proxy("","","")).getBoolean("ready"));
            assertFalse(new JSONObject(TorrentStream.proxy("http://proxy.example","","")).getBoolean("ready"));
            String response=TorrentStream.proxy(provider,"test-user","test-value");
            assertTrue(new JSONObject(response).getBoolean("ready"));
            assertFalse(response.contains("example")||response.contains("test-"));
            assertFalse(Catalog.read().publicJson.contains("proxy.example"));
            JSONObject view=new JSONObject(TorrentStream.inspect(meta.getBytes(StandardCharsets.UTF_8)));
            assertTrue(view.getBoolean("peerOption"));
            assertFalse(view.getBoolean("proxyCompatible"));
            pending=view.getLong("token");
            assertFalse(TorrentStream.route(pending,1,false));
            assertFalse(TorrentStream.route(pending+2,1,true));
            assertFalse(TorrentStream.route(pending,8,true));
            assertTrue(TorrentStream.route(pending,1,true));
            assertFalse(TorrentStream.route(pending,1,true));
            id=TorrentStream.remember(pending,1);
            assertTrue(id>0);
            TorrentStream.release(pending);
            view=new JSONObject(TorrentStream.review(id));
            assertFalse(view.getBoolean("once"));
            pending=view.getLong("token");
            assertFalse(TorrentStream.route(pending,1,false));
            assertEquals(0,TorrentStream.reopen(id,true,false,null));
        }finally{
            if(pending>0)TorrentStream.release(pending);
            if(id>0)Catalog.remove(Catalog.read().find(id));
            assertFalse(new JSONObject(TorrentStream.proxy("","","")).getBoolean("ready"));
        }
    }

    @Test public void badLinksDoNotOpenFilesOrReturnThePastedAddress()throws Exception{
        long request=TorrentStream.reserveLookup();
        try{
            String raw=TorrentStream.resolve(request,"file:///movie.mp4");
            assertTrue(new JSONObject(raw).has("error"));
            assertFalse(raw.contains("movie.mp4"));
            assertFalse(raw.contains("file:///"));
            assertTrue(new JSONObject(TorrentStream.resolve(request,"magnet:?xt=urn:btih:invalid")).has("error"));
        }finally{TorrentStream.cancelLookup(request);}
        String stopped=TorrentStream.resolve(request,"https://example.invalid/video.mp4");
        assertTrue(new JSONObject(stopped).has("error"));
    }
    @Test public void boundedFilePickerAndNativeSelectionDoNotExposeTracker()throws Exception{
        String tracker="https://tracker.example/announce";
        String metainfo="d8:announce"+tracker.length()+":"+tracker
                +"4:infod6:lengthi1000e4:name8:Tide.mp412:piece lengthi16384e6:pieces20:01234567890123456789ee";
        byte[] raw=metainfo.getBytes(StandardCharsets.UTF_8);
        byte[] read=TorrentStream.read(new ByteArrayInputStream(raw));
        assertArrayEquals(raw,read);
        String safe=TorrentStream.inspect(read);
        JSONObject view=new JSONObject(safe);
        try{
            assertEquals("Tide",view.getJSONArray("files").getJSONObject(0).getString("title"));
            assertFalse(safe.contains("tracker.example"));
            assertNull(TorrentStream.begin(view.getLong("token")+1,1,true,false,null));
            assertNull(TorrentStream.begin(view.getLong("token"),650,true,false,null));
        }finally{TorrentStream.release(view.optLong("token"));}
        assertNull(TorrentStream.begin(view.getLong("token"),1,true,false,null));
        assertTrue(new JSONObject(TorrentStream.inspect(new byte[]{1,2,3})).has("error"));
        try{
            TorrentStream.read(new ByteArrayInputStream(new byte[4*1024*1024+1]));
            fail("Oversized metainfo must not reach JNI");
        }catch(IOException expected){assertNotNull(expected);}
    }
}
