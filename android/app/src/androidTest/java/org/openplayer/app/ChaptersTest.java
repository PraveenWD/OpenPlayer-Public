package org.openplayer.app;

import static org.junit.Assert.*;
import android.content.Context;
import android.net.Uri;
import android.os.CancellationSignal;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONArray;
import org.junit.Test;
import org.junit.runner.RunWith;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

@RunWith(AndroidJUnit4.class)
public final class ChaptersTest {
    private static byte[] bytes(long value,int width){
        byte[] out=new byte[width];
        for(int i=width-1;i>=0;i--){out[i]=(byte)value;value>>>=8;}
        return out;
    }
    private static byte[] text(String value){return value.getBytes(StandardCharsets.UTF_8);}
    private static byte[] join(byte[]... chunks){
        ByteArrayOutputStream out=new ByteArrayOutputStream();
        for(byte[] part:chunks)out.write(part,0,part.length);
        return out.toByteArray();
    }
    private static byte[] ints(long... values){
        ByteArrayOutputStream out=new ByteArrayOutputStream();
        for(long value:values)out.write(bytes(value,4),0,4);
        return out.toByteArray();
    }
    private static byte[] box(String id,byte[]... parts){
        byte[] data=join(parts);
        return join(ints(data.length+8),text(id),data);
    }
    private static byte[] element(int id,byte[]... parts){
        byte[] data=join(parts);
        int width=(32-Integer.numberOfLeadingZeros(id)+7)/8;
        return join(bytes(id,width),bytes(0x4000|data.length,2),data);
    }
    private static JSONArray read(byte[] data) throws Exception {
        Context context=InstrumentationRegistry.getInstrumentation().getTargetContext();
        File file=File.createTempFile("chapters-",".bin",context.getCacheDir());
        try {
            try(FileOutputStream stream=new FileOutputStream(file)){stream.write(data);}
            return Chapters.read(context,Uri.fromFile(file),60_000,new CancellationSignal());
        } finally {
            assertTrue(file.delete());
        }
    }
    private static void marker(JSONArray entries,int index,long time,String name) throws Exception {
        JSONArray item=entries.getJSONArray(index);
        assertEquals(2,item.length());
        assertEquals(time,item.getLong(0));
        assertEquals(name,item.getString(1));
    }

    @Test public void onlyLocalFilesMediaAndDocumentsAreEligible(){
        for(String uri:new String[]{"file:///storage/movie.mkv","content://media/external/video/media/18",
                "content://media/external_primary/file/2","content://com.android.providers.media.documents/document/video%3A3",
                "content://com.android.externalstorage.documents/tree/primary%3AMovies/document/primary%3AMovies%2Fa.mp4"})
            assertTrue(uri,Chapters.local(Uri.parse(uri)));
        for(String uri:new String[]{"https://example.invalid/film.mkv","file://server/media/film.mkv",
                "content://example.invalid/document/movie","content://media/picker/0/document/1",
                "content://media/external/video/media/invalid","content://media/external/audio/media/2",
                "content://com.android.externalstorage.documents/tree/folder"})
            assertFalse(uri,Chapters.local(Uri.parse(uri)));
        CancellationSignal signal=new CancellationSignal();
        signal.cancel();
        assertEquals(0,Chapters.read(null,Uri.parse("content://media/external/video/media/18"),60000,signal).length());
    }

    private static byte[] entry(long ms,String name){
        byte[] title=text(name);
        return join(bytes(ms*10000,8),bytes(title.length,1),title);
    }
    private static byte[] chapterList(int version){
        return box("moov",box("udta",box("chpl",ints(version<<24),new byte[version*4],
                bytes(6,1),entry(52000,"Credits"),entry(0,"Intro"),entry(5000,""),
                entry(5000,"Duplicate"),entry(60000,"Past end"),entry(15001," காட்சி\n "))));
    }

    @Test public void mp4ChapterListsUseMillisecondsAndStableSortedNames() throws Exception {
        for(int version:new int[]{0,1}){
            byte[] free=join(ints(1),text("free"),bytes(65552,8),new byte[65536]);
            JSONArray entries=read(join(box("ftyp",text("isom")),free,chapterList(version)));
            assertEquals(4,entries.length());
            marker(entries,0,0,"Intro");
            marker(entries,1,5000,"Chapter 2");
            marker(entries,2,15001,"காட்சி");
            marker(entries,3,52000,"Credits");
        }
    }

    private static byte[] sample(String title){
        byte[] label=text(title);
        return join(bytes(label.length,2),label);
    }
    private static byte[] timedText(boolean referenced,boolean wide){
        byte[] a=sample("Recap"),b=sample("Story"),c=sample("End credits");
        byte[] data=box("mdat",a,b,c);
        byte[] chunks=wide?box("co64",ints(0,2),bytes(8,8),bytes(8+a.length,8))
                :box("stco",ints(0,2,8,8+a.length));
        byte[] table=box("stbl",box("stsd",ints(0,1),box("tx3g",new byte[8])),
                box("stts",ints(0,3,1,750,1,4550,1,700)),box("stsz",ints(0,0,3,a.length,b.length,c.length)),
                box("stsc",ints(0,2,1,1,1,2,2,1)),chunks);
        byte[] source=box("trak",box("tref",box("chap",ints(referenced?3:99))));
        byte[] track=box("trak",box("tkhd",ints(0,0,0,3)),box("mdia",box("mdhd",ints(0,0,0,100)),box("minf",table)));
        return join(data,box("moov",source,track));
    }

    @Test public void chapterTrackUsesTimeScaleAndRequiresExplicitReference() throws Exception {
        for(boolean wide:new boolean[]{false,true}){
            JSONArray entries=read(timedText(true,wide));
            assertEquals(3,entries.length());
            marker(entries,0,0,"Recap");
            marker(entries,1,7500,"Story");
            marker(entries,2,53000,"End credits");
            assertEquals(0,read(timedText(false,wide)).length());
        }
    }

    private static byte[] atom(long ms,String title,byte[]... flags){
        return element(0xb6,element(0x91,bytes(ms*1000000,8)),element(0x80,element(0x85,text(title))),join(flags));
    }
    private static byte[] index(int relative){
        return element(0x114d9b74,element(0x4dbb,element(0x53ab,ints(0x1043a770)),element(0x53ac,ints(relative))));
    }
    private static byte[] mkv(byte[]... contents){
        return join(element(0x1a45dfa3),ints(0x18538067),bytes(255,1),join(contents));
    }

    @Test public void matroskaUsesDefaultEditionAndSkipsHiddenDisabledAndLinkedChapters() throws Exception {
        byte[] alternate=element(0x45b9,atom(0,"Wrong edition"));
        byte[] selected=element(0x45b9,element(0x45db,bytes(1,1)),
                atom(0,"Opening theme"),atom(12345,"First scene",atom(15999,"Nested")),
                atom(17000,"Hidden",element(0x98,bytes(1,1))),
                atom(19000,"Disabled",element(0x4598,bytes(0,1))),
                atom(21000,"External",element(0x6e67,new byte[16])),
                atom(49000,"முடிவு"));
        byte[] chapters=element(0x1043a770,alternate,selected);
        byte[] cluster=element(0x1f43b675,new byte[9000]);
        byte[] seek=index(index(0).length+cluster.length);
        for(byte[] data:new byte[][]{mkv(chapters,cluster),mkv(seek,cluster,chapters)}){
            JSONArray entries=read(data);
            assertEquals(4,entries.length());
            marker(entries,0,0,"Opening theme");
            marker(entries,1,12345,"First scene");
            marker(entries,2,15999,"Nested");
            marker(entries,3,49000,"முடிவு");
        }
    }

    @Test public void malformedOrUnboundedTablesAreIgnored() throws Exception {
        byte[] truncated=chapterList(1);
        byte[] excess=new byte[8*4100];
        for(int i=0;i<excess.length;i+=8)System.arraycopy(box("free"),0,excess,i,8);
        for(byte[] bad:new byte[][]{
                new byte[0],ints(2,0),join(ints(1),text("moov"),bytes(Long.MAX_VALUE,8)),
                Arrays.copyOf(truncated,truncated.length-1),join(excess,chapterList(0)),
                mkv(index(Integer.MAX_VALUE)),mkv(ints(0x1043a770),bytes(255,1)),
                mkv(element(0x1043a770,element(0x45b9,element(0x45dd,bytes(1,1)),atom(0,"Ordered")))),
                mkv(element(0x1043a770,element(0x45b9,element(0xb6,element(0x91,new byte[9]))))),
                box("moov",box("udta",box("chpl",ints(0),bytes(2,1),entry(0,"Intro"),new byte[3])))
        })assertEquals(0,read(bad).length());
    }
}
