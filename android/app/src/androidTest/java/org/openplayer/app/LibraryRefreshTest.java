package org.openplayer.app;

import static org.junit.Assert.*;

import android.database.MatrixCursor;
import android.graphics.Bitmap;
import android.net.Uri;
import android.os.Bundle;
import android.provider.DocumentsContract;

import androidx.test.ext.junit.runners.AndroidJUnit4;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;

import java.io.ByteArrayOutputStream;
import java.util.Collections;
import java.util.HashMap;
import java.util.Map;
import java.util.Set;

@RunWith(AndroidJUnit4.class)
public final class LibraryRefreshTest {
    @Test public void infoSeparatesMeasuredRateFromSourceAndDiscardsStaleSamples(){
        PlayerScreen.RenderRate rate=new PlayerScreen.RenderRate();
        assertEquals("",rate.sample(200,90));
        assertEquals("",rate.sample(1250,216));
        assertEquals("120.00 fps",rate.sample(2200,330));
        assertEquals("",rate.sample(2350,4));
        assertEquals("24.00 fps",rate.sample(4350,52));
        rate.reset();
        assertEquals("",rate.sample(9000,52));
        assertEquals("",rate.sample(18500,900));
        assertEquals("60.00 fps",rate.sample(20500,1020));
    }

    @Test public void preserveOfflineVolumesAndIncompletePermissions() {
        Set<String> active=Collections.singleton("external_primary");
        assertTrue(LibraryRefresh.missingIndexed(true,"external_primary",active,false));
        assertFalse(LibraryRefresh.missingIndexed(true,"external_primary",active,true));
        assertFalse(LibraryRefresh.missingIndexed(false,"external_primary",active,false));
        assertFalse(LibraryRefresh.missingIndexed(true,"external_usb",active,false));
        assertFalse(LibraryRefresh.missingIndexed(true,null,active,false));
        try(MatrixCursor cursor=new MatrixCursor(new String[]{"name"})){
            assertTrue(LibraryRefresh.complete(cursor));
            Bundle state=new Bundle();
            state.putBoolean(DocumentsContract.EXTRA_LOADING,true);
            cursor.setExtras(state);
            assertFalse(LibraryRefresh.complete(cursor));
            state.clear();
            state.putString(DocumentsContract.EXTRA_ERROR,"unavailable");
            cursor.setExtras(state);
            assertFalse(LibraryRefresh.complete(cursor));
        }
    }

    @Test public void individualPicksOnlyUseExistingMatchingFolderGrants() {
        String provider = "com.android.externalstorage.documents";
        Uri grant = DocumentsContract.buildTreeDocumentUri(provider, "primary:Films");
        Set<Uri> folders = Collections.singleton(grant);
        Uri file = DocumentsContract.buildDocumentUri(provider, "primary:Films/Drama/One.mp4");
        assertEquals(grant, LibraryRefresh.grantedTree(file,folders));
        assertNull(LibraryRefresh.grantedTree(file,Collections.emptySet()));
        assertNull(LibraryRefresh.grantedTree(
                DocumentsContract.buildDocumentUri(provider, "primary:Films2/Other.mp4"),folders));
        assertNull(LibraryRefresh.grantedTree(
                DocumentsContract.buildDocumentUri("example.invalid", "primary:Films/One.mp4"),folders));
    }

    @Test public void inspectOnlyGrantedDirectory() {
        assertEquals("primary:Films",LibraryRefresh.parentId("primary:Films","primary:Films/One.mp4"));
        assertEquals("primary:Films/Season 1",LibraryRefresh.parentId("primary:Films","primary:Films/Season 1/Two.mkv"));
        assertEquals("primary:",LibraryRefresh.parentId("primary:","primary:One.mp4"));
        assertNull(LibraryRefresh.parentId("primary:Films","primary:Films2/One.mp4"));
        assertNull(LibraryRefresh.parentId("primary:Films","primary:Films/../Outside/One.mp4"));
        assertNull(LibraryRefresh.parentId("primary:Films","other:Films/One.mp4"));
    }

    @Test public void matchOnlySiblingCoverAndBoundTheDecode() {
        Map<String,Uri> images=new HashMap<>();
        Uri cover=Uri.parse("content://example/one");
        images.put("coast-poster.jpg",cover);
        images.put("coast.png",Uri.parse("content://example/two"));
        assertEquals(cover,LocalArtwork.match(images,"Coast.mkv"));
        assertNull(LocalArtwork.match(images,"Coast 2.mkv"));
        Bitmap fixture=Bitmap.createBitmap(480,720,Bitmap.Config.ARGB_8888);
        ByteArrayOutputStream bytes=new ByteArrayOutputStream();
        assertTrue(fixture.compress(Bitmap.CompressFormat.PNG,100,bytes));
        Bitmap result=LocalArtwork.embedded(bytes.toByteArray(),384);
        assertNotNull(result);
        assertEquals(240,result.getWidth());
        assertEquals(360,result.getHeight());
        fixture.recycle();
        result.recycle();
        assertNull(LocalArtwork.embedded(new byte[]{1,2,3},384));
    }

    @Test public void manualMatchCanFillCrewWithoutErasingExistingCastOrRating() throws Exception {
        JSONObject original=new JSONObject().put("cast","Original Actor").put("rating","8.5");
        JSONObject spare=new JSONObject().put("cast","Second Actor")
                .put("directors","Director A").put("writers","Writer B");
        JSONObject result=MovieFacts.withCredits(original,spare);
        assertEquals("Original Actor",result.getString("cast"));
        assertEquals("Director A",result.getString("directors"));
        assertEquals("Writer B",result.getString("writers"));
        assertEquals("8.5",result.getString("rating"));
        assertFalse(original.has("writers"));
    }
}
