package org.openplayer.app;

import android.content.Intent;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.CancellationSignal;
import android.os.OperationCanceledException;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.After;
import org.junit.Assume;
import org.junit.BeforeClass;
import org.junit.Test;
import org.junit.runner.RunWith;
import java.io.File;
import java.io.FileOutputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import static org.junit.Assert.*;

/** Simulated SAF rows and real private descriptors. No storage grants required. */
@RunWith(AndroidJUnit4.class)
public final class ServerFolderTest {
    private static final String ROOT="primary:Private parent/Screenings";
    private static final byte[] MOVIE={0,0,0,32,'f','t','y','p','i','s','o','m',0,0,0,1};
    private final List<File> temporary=new ArrayList<>();
    private final List<ParcelFileDescriptor> opened=new ArrayList<>();

    @BeforeClass public static void loadCore() throws Exception {
        Class.forName(Catalog.class.getName(),true,Catalog.class.getClassLoader());
    }
    @After public void cleanUp() throws Exception {
        for(ParcelFileDescriptor descriptor:opened)descriptor.close();
        for(File file:temporary)assertTrue(file.delete());
    }

    private File fixture(byte[] content) throws Exception {
        File dir=InstrumentationRegistry.getInstrumentation().getTargetContext().getCacheDir();
        File file=File.createTempFile("server-folder-",".fixture",dir);
        temporary.add(file);
        try(FileOutputStream out=new FileOutputStream(file)){out.write(content);}
        return file;
    }
    private ParcelFileDescriptor openFile(File file,int mode) throws Exception {
        ParcelFileDescriptor fd=ParcelFileDescriptor.open(file,mode);
        opened.add(fd);
        return fd;
    }
    private static MatrixCursor rows(){
        return new MatrixCursor(new String[]{Document.COLUMN_DOCUMENT_ID,Document.COLUMN_DISPLAY_NAME,
                Document.COLUMN_MIME_TYPE,Document.COLUMN_FLAGS});
    }
    private static Uri tree(String root){return DocumentsContract.buildTreeDocumentUri(ServerFolder.AUTHORITY,root);}

    @Test public void onlyTemporaryLocalReadAccessAndStrictTreeIds(){
        Intent picker=LocalServer.picker();
        assertEquals(Intent.ACTION_OPEN_DOCUMENT_TREE,picker.getAction());
        assertTrue(picker.getBooleanExtra(Intent.EXTRA_LOCAL_ONLY,false));
        assertEquals(Intent.FLAG_GRANT_READ_URI_PERMISSION,picker.getFlags());
        assertEquals(ROOT,ServerFolder.rootId(tree(ROOT)));
        assertEquals("1234-ABCD:Movies",ServerFolder.rootId(tree("1234-ABCD:Movies")));
        assertNull(ServerFolder.rootId(null));
        assertNull(ServerFolder.rootId(DocumentsContract.buildTreeDocumentUri("other.provider",ROOT)));
        assertNull(ServerFolder.rootId(DocumentsContract.buildDocumentUriUsingTree(tree(ROOT),ROOT)));
        assertNull(ServerFolder.rootId(tree(ROOT).buildUpon().appendQueryParameter("extra","1").build()));
        for(String id:new String[]{"primary:","primary:/Movies","primary:Movies/..","primary:../Other",
                "primary:Hidden/.skip","primary:Movies\\Other","primary:Movies//Other","cloud:Pictures",
                "primary:Movies/\u202eTitle","primary:Downloads:Other"}){
            assertNull(ServerFolder.rootId(tree(id)));
        }
        assertTrue(ServerFolder.child(ROOT,ROOT+"/Clip.mp4","Clip.mp4",0));
        assertFalse(ServerFolder.child(ROOT,ROOT+"/Clip.mp4","Clip.mp4",Document.FLAG_VIRTUAL_DOCUMENT));
        assertFalse(ServerFolder.child(ROOT,ROOT+"/Part/Clip.mp4","Clip.mp4",0));
        assertFalse(ServerFolder.child(ROOT,ROOT+"/../Clip.mp4","../Clip.mp4",0));
        assertFalse(ServerFolder.child(ROOT,ROOT+"/.secret.mp4",".secret.mp4",0));
        String mount="/storage/emulated/0";
        assertTrue(ServerFolder.matchesTarget(ROOT+"/Clip.mp4",mount+"/Private parent/Screenings/Clip.mp4",mount));
        assertFalse(ServerFolder.matchesTarget(ROOT+"/Clip.mp4",mount+"/Other/Clip.mp4",mount));
        assertFalse(ServerFolder.matchesTarget(ROOT+"/Clip.mp4",mount+"/Private parent/Screenings/Clip.mp4 (deleted)",mount));
        assertTrue(ServerFolder.matchesTarget("1234-ABCD:Movies/Clip.mp4","/storage/1234-ABCD/Movies/Clip.mp4",mount));
    }

    @Test public void descriptorAliasesStayWithinTheSameUserAndGrantedDirectory() throws Exception {
        String primary="/storage/emulated/10";
        String video="/data/media/10/Movies/Clip.mp4";
        assertEquals("primary:Movies/Clip.mp4",ServerFolder.localKey(video,primary));
        assertTrue(ServerFolder.matchesTarget("primary:Movies/Clip.mp4",video,primary));
        assertFalse(ServerFolder.matchesTarget("primary:Movies/Clip.mp4",video,"/storage/emulated/1"));
        assertFalse(ServerFolder.matchesTarget("primary:Other/Clip.mp4",video,primary));
        assertTrue(ServerFolder.matchesTarget("1234-ABCD:Movies/Clip.mp4","/mnt/media_rw/1234-ABCD/Movies/Clip.mp4",primary));
        for(String alias:new String[]{"user/10/emulated/10","user/10/primary","pass_through/10/emulated/10",
                "installer/10/emulated/10","runtime/read/emulated/10","runtime/write/emulated/10",
                "runtime/default/emulated/10","runtime/full/emulated/10"}){
            String target="/mnt/"+alias+"/Movies/Clip.mp4";
            assertEquals("primary:Movies/Clip.mp4",ServerFolder.localKey(target,primary));
            assertFalse(ServerFolder.matchesTarget("primary:Other/Clip.mp4",target,primary));
        }
        assertEquals("1234-ABCD:Movies/Clip.mp4",ServerFolder.localKey("/mnt/user/10/1234-ABCD/Movies/Clip.mp4",primary));
        for(String path:new String[]{"/data/media/1/Movies/Clip.mp4","/data/media/10/../1/Movies/Clip.mp4",
                "/mnt/user/1/emulated/10/Movies/Clip.mp4","/mnt/user/10/emulated/1/Movies/Clip.mp4",
                "/mnt/pass_through/10/emulated/100/Movies/Clip.mp4","/mnt/user/10/primary/../1/Clip.mp4",
                "/mnt/runtime/read/emulated/0/Movies/Clip.mp4","/mnt/user/10/wrong/Movies/Clip.mp4",
                "/data/user/10/Movies/Clip.mp4","/mnt/media_rw/emulated/10/Movies/Clip.mp4"}){
            try{ServerFolder.localKey(path,primary);fail("Invalid mount or path accepted");}
            catch(ServerFolder.SelectionError expected){ /* not a local media key */ }
        }
    }

    @Test public void pickerMediaGrantsMustIdentifyOneSystemAudioOrVideoItem(){
        String documents="com.android.providers.media.documents";
        assertTrue(ServerFolder.mediaDocument(DocumentsContract.buildDocumentUri(documents,"video:342")));
        assertTrue(ServerFolder.mediaDocument(DocumentsContract.buildDocumentUri(documents,"audio:8")));
        assertTrue(ServerFolder.mediaDocument(Uri.parse("content://media/external/video/media/42")));
        assertTrue(ServerFolder.mediaDocument(Uri.parse("content://media/external_primary/audio/media/9")));
        assertFalse(ServerFolder.mediaDocument(null));
        assertFalse(ServerFolder.mediaDocument(DocumentsContract.buildDocumentUri("other.provider","video:342")));
        assertFalse(ServerFolder.mediaDocument(DocumentsContract.buildTreeDocumentUri(documents,"video:342")));
        for(String id:new String[]{"image:1","video:-1","audio:0","video:1/../2","video:1#x"})
            assertFalse(ServerFolder.mediaDocument(DocumentsContract.buildDocumentUri(documents,id)));
        for(String path:new String[]{"internal/video/media/1","external/video/media","external/video/media/1?x=y",
                "external/video/media/1/2","external/file/3","external/audio/media/9#fragment"})
            assertFalse(ServerFolder.mediaDocument(Uri.parse("content://media/"+path)));
    }

    @Test public void reviewHidesPathsAndRejectsNonMediaAndWritableFiles() throws Exception {
        File movie=fixture(MOVIE);
        File audio=fixture("RIFF0000WAVEdata".getBytes("US-ASCII"));
        File text=fixture("export const privateText = true".getBytes("US-ASCII"));
        ServerFolder.Tree source=new ServerFolder.Tree(){
            @Override public Cursor children(String parent){
                MatrixCursor children=rows();
                if(parent.equals(ROOT)){
                    children.addRow(new Object[]{ROOT+"/Season", "Season",Document.MIME_TYPE_DIR,0});
                    children.addRow(new Object[]{"primary:Other/Private.mp4","Private.mp4","video/mp4",0});
                    children.addRow(new Object[]{ROOT+"/Virtual.mp4","Virtual.mp4","video/mp4",Document.FLAG_VIRTUAL_DOCUMENT});
                    for(String name:new String[]{"Morning_Walk.wav","Source.ts","Page.mp4","Writable.mp4","List.m3u",".hidden.mp4"})
                        children.addRow(new Object[]{ROOT+"/"+name,name,"application/octet-stream",0});
                }else{
                    assertEquals(ROOT+"/Season",parent);
                    children.addRow(new Object[]{parent+"/Coast.S01E01.mp4","Coast.S01E01.mp4","video/mp4",0});
                }
                return children;
            }
            @Override public ParcelFileDescriptor open(String key) throws Exception {
                if(key.endsWith("/Writable.mp4"))return openFile(movie,ParcelFileDescriptor.MODE_READ_WRITE);
                if(key.endsWith("/Morning_Walk.wav"))return openFile(audio,ParcelFileDescriptor.MODE_READ_ONLY);
                if(key.endsWith("/Coast.S01E01.mp4"))return openFile(movie,ParcelFileDescriptor.MODE_READ_ONLY);
                assertTrue("Unexpected file opened",key.endsWith("/Source.ts")||key.endsWith("/Page.mp4"));
                return openFile(text,ParcelFileDescriptor.MODE_READ_ONLY);
            }
        };
        try(ServerFolder selected=ServerFolder.scan(source,ROOT,7,Collections.emptyList(),new CancellationSignal())){
            List<ServerFolder> folders=Collections.singletonList(selected);
            JSONArray items=ServerFolder.items(folders);
            assertEquals(2,items.length());
            assertEquals("Coast · S01 E01",items.getJSONObject(0).getString("title"));
            assertFalse(items.getJSONObject(0).getBoolean("audioOnly"));
            assertEquals("Morning Walk",items.getJSONObject(1).getString("title"));
            assertTrue(items.getJSONObject(1).getBoolean("audioOnly"));
            assertEquals("Screenings",items.getJSONObject(1).getString("folder"));
            assertEquals(7,ServerFolder.descriptions(folders).getJSONObject(0).getInt("id"));
            assertEquals(2,ServerFolder.descriptors(folders).length);
            String exposed=items.toString()+ServerFolder.descriptions(folders);
            for(String privateValue:new String[]{"primary:", "Private parent", "Season", ".mp4", ".wav", "content:", "descriptor"})
                assertFalse(exposed.contains(privateValue));
            for(String duplicate:new String[]{ROOT,ROOT+"/Season","primary:Private parent"}){
                try{
                    ServerFolder.scan(source,duplicate,8,folders,new CancellationSignal()).close();
                    fail("Overlapping folder accepted");
                }catch(ServerFolder.SelectionError expected){assertTrue(expected.getMessage().contains("overlap"));}
            }
        }
        for(ParcelFileDescriptor fd:opened)assertFalse(fd.getFileDescriptor().valid());
    }

    @Test public void cancelledOrOversizedReviewClosesTheWholeBatch() throws Exception {
        File movie=fixture(MOVIE);
        for(boolean cancel:new boolean[]{true,false}){
            CancellationSignal request=new CancellationSignal();
            ServerFolder.Tree source=new ServerFolder.Tree(){
                @Override public Cursor children(String parent){
                    MatrixCursor children=rows();
                    for(int i=0;i<=ServerFolder.MAX_FILES;i++){
                        String name="Clip "+i+".mp4";
                        children.addRow(new Object[]{parent+"/"+name,name,"video/mp4",0});
                    }
                    return children;
                }
                @Override public ParcelFileDescriptor open(String key) throws Exception {
                    ParcelFileDescriptor fd=openFile(movie,ParcelFileDescriptor.MODE_READ_ONLY);
                    if(cancel)request.cancel();
                    return fd;
                }
            };
            try{
                ServerFolder.scan(source,ROOT,1,Collections.emptyList(),request).close();
                fail("Partial review accepted");
            }catch(OperationCanceledException expected){assertTrue(cancel);}
            catch(ServerFolder.SelectionError expected){
                assertFalse(cancel);
                assertEquals(ServerFolder.TOO_LARGE,expected.getMessage());
            }
            for(ParcelFileDescriptor fd:opened)assertFalse(fd.getFileDescriptor().valid());
        }
    }

    @Test public void existingHandleIsRecheckedBeforeSharing() throws Exception {
        File movie=fixture(MOVIE);
        try(ParcelFileDescriptor fd=openFile(movie,ParcelFileDescriptor.MODE_READ_ONLY)){
            assertEquals(MOVIE.length,LocalSession.serverFileSize(fd.getFd()));
            // The size and inode are identical. The contents no longer look like media.
            try(FileOutputStream output=new FileOutputStream(movie)){output.write(new byte[MOVIE.length]);}
            assertEquals(-1,LocalSession.serverFileSize(fd.getFd()));
        }
        ParcelFileDescriptor[] pipe=ParcelFileDescriptor.createPipe();
        try(ParcelFileDescriptor read=pipe[0];ParcelFileDescriptor write=pipe[1]){
            assertEquals(-1,LocalSession.serverFileSize(read.getFd()));
            assertEquals(-1,LocalSession.serverFileSize(write.getFd()));
        }
    }

    private ServerFolder selectMovie(String root,int number,List<ServerFolder> existing) throws Exception {
        File movie=fixture(MOVIE);
        ServerFolder.Tree source=new ServerFolder.Tree(){
            @Override public Cursor children(String parent){
                MatrixCursor children=rows();
                children.addRow(new Object[]{parent+"/Clip.mp4","Clip.mp4","video/mp4",0});
                return children;
            }
            @Override public ParcelFileDescriptor open(String key) throws Exception {
                return openFile(movie,ParcelFileDescriptor.MODE_READ_ONLY);
            }
        };
        return ServerFolder.scan(source,root,number,existing,new CancellationSignal());
    }

    @Test public void folderRevocationUsesStableIdsAndRetainsTheReviewedScope() throws Exception {
        ServerFolder first=selectMovie(ROOT,1,Collections.emptyList());
        first.close();
        List<ServerFolder> shared=Collections.singletonList(first);
        try {
            selectMovie(ROOT+"/Season",2,shared).close();
            fail("Overlap with an active share must not be allowed");
        } catch (ServerFolder.SelectionError expected) {
            assertTrue(expected.getMessage().contains("overlap"));
        }
        try(ServerFolder second=selectMovie("primary:Elsewhere/Screenings",3,shared)){
            assertEquals("Screenings (2)",second.name);
            List<ServerFolder> both=Arrays.asList(first,second);
            JSONArray items=ServerFolder.items(both);
            items.getJSONObject(0).put("id",4);
            items.getJSONObject(1).put("id",224);
            assertArrayEquals(new int[]{224},ServerFolder.mediaIds(both,items,1));
            assertArrayEquals(new int[]{4},ServerFolder.mediaIds(both,items,0));
            assertNull(ServerFolder.mediaIds(both,new JSONArray(),0));
            items.getJSONObject(0).put("id",224);
            assertNull(ServerFolder.mediaIds(both,items,1));
            items.getJSONObject(0).put("id",4).put("folder","Another folder");
            assertNull(ServerFolder.mediaIds(both,items,1));
        }
    }

    @Test public void reviewIdsNeverLeakAndSelectOnlyOneHandle() throws Exception {
        List<ServerFolder> picked=new java.util.ArrayList<>();
        try(ServerFolder first=selectMovie(ROOT,1,picked)){
            picked.add(first);
            try(ServerFolder second=selectMovie("primary:Other",2,picked)){
                picked.add(second);
                JSONArray local=ServerFolder.review(picked);
                int a=local.getJSONObject(0).getInt("reviewId");
                int b=local.getJSONObject(1).getInt("reviewId");
                assertFalse(ServerFolder.items(picked).getJSONObject(0).has("reviewId"));
                assertTrue(ServerFolder.edit(picked,b,true));
                assertEquals(1,ServerFolder.count(picked));
                assertEquals(1,ServerFolder.descriptors(picked).length);
                assertEquals(b,ServerFolder.review(picked).getJSONObject(0).getInt("reviewId"));
                assertFalse(ServerFolder.edit(picked,a,true));
                assertTrue(ServerFolder.edit(picked,b,false));
                assertTrue(picked.isEmpty());
            }
        }
    }
    @Test public void directFileChoiceChecksDocumentInsteadOfGrantingParent(){
        String name="primary:Movies/Title.mp4";
        assertEquals(name,ServerFolder.documentId(DocumentsContract.buildDocumentUri(ServerFolder.AUTHORITY,name)));
        assertNull(ServerFolder.documentId(DocumentsContract.buildTreeDocumentUri(ServerFolder.AUTHORITY,"primary:Movies")));
        assertNull(ServerFolder.documentId(DocumentsContract.buildDocumentUri(ServerFolder.AUTHORITY,"primary:Movies/../Title.mp4")));
        assertNull(ServerFolder.documentId(DocumentsContract.buildDocumentUri("other.provider",name)));
    }

    @Test public void switchAndRestartCommandsMustNameTheCurrentSelection() throws Exception {
        JSONObject command=LocalInterface.object("action","serverPlay","id",201);
        JSONObject target=LocalInterface.object("id",201);
        JSONArray items=new JSONArray().put(LocalInterface.object("id",8)).put(target);
        assertNull(LocalServer.entry(items,1));
        assertSame(target,LocalServer.entry(items,201));
        assertEquals(201,LocalServer.requestedMedia(command,0));
        assertEquals(0,LocalServer.requestedMedia(command,8));
        command.put("previous",8);
        assertEquals(201,LocalServer.requestedMedia(command,8));
        assertEquals(0,LocalServer.requestedMedia(command,0));
        assertEquals(0,LocalServer.requestedMedia(command,201));
        command.put("previous",201).put("restart",true);
        assertEquals(201,LocalServer.requestedMedia(command,201));
        command.put("restart","true");
        assertEquals(0,LocalServer.requestedMedia(command,201));
        command.put("restart",true).put("folder","Private");
        assertEquals(0,LocalServer.requestedMedia(command,201));
        command.remove("folder");
        for(Object invalid:new Object[]{"201",201.1,0,Long.MAX_VALUE,JSONObject.NULL}){
            command.put("id",invalid);
            assertEquals(0,LocalServer.requestedMedia(command,201));
            command.put("id",201).put("previous",invalid);
            assertEquals(0,LocalServer.requestedMedia(command,201));
            command.put("previous",201);
        }
    }

    @Test public void hostCanReviewAddAndRevokeWithoutReplacingTheRoom() throws Exception {
        Assume.assumeTrue("OPTests".equals(InstrumentationRegistry.getArguments().getString("fixture")));
        long ticket=LocalSession.reserve();
        assertTrue(ticket>0);
        try(ServerFolder first=selectMovie(ROOT,1,Collections.emptyList());
            ServerFolder next=selectMovie("primary:Concerts",2,Collections.singletonList(first))){
            List<ServerFolder> start=Collections.singletonList(first),add=Collections.singletonList(next);
            String initial=LocalSession.hostServer(ticket,ServerFolder.descriptors(start),
                    ServerFolder.items(start).toString());
            assertNotNull(initial);
            JSONObject status=new JSONObject(initial);
            String room=status.getString("room");
            assertEquals("host",status.getString("role"));
            assertEquals(0,status.getJSONArray("devices").length());
            assertTrue(status.getString("code").matches("[0-9]{8}"));
            assertTrue(LocalSession.cancelServerCode(ticket));
            assertTrue(new JSONObject(LocalSession.pollServer(ticket,-1)).isNull("code"));
            assertFalse(LocalSession.kickServerDevice(ticket,999));
            LocalSession.issue(ticket);
            assertTrue(new JSONObject(LocalSession.pollServer(ticket,-1)).getString("code").matches("[0-9]{8}"));
            int[] descriptors=ServerFolder.descriptors(add);
            JSONArray manifest=ServerFolder.items(add);
            manifest.getJSONObject(0).put("bytes",0);
            assertFalse(LocalSession.addServerMedia(ticket,descriptors,manifest.toString()));
            assertFalse(LocalSession.addServerMedia(ticket+1,descriptors,ServerFolder.items(add).toString()));
            assertTrue(LocalSession.addServerMedia(ticket,descriptors,ServerFolder.items(add).toString()));
            JSONObject both=new JSONObject(LocalSession.pollServer(ticket,status.getLong("changes")));
            assertEquals(room,both.getString("room"));
            assertEquals(2,both.getJSONArray("items").length());
            int[] revoke=ServerFolder.mediaIds(Arrays.asList(first,next),both.getJSONArray("items"),0);
            int keep=both.getJSONArray("items").getJSONObject(1).getInt("id");
            assertNotNull(revoke);
            assertFalse(LocalSession.removeServerMedia(ticket,new int[]{0}));
            assertFalse(LocalSession.removeServerMedia(ticket+1,revoke));
            assertTrue(LocalSession.removeServerMedia(ticket,revoke));
            JSONObject after=new JSONObject(LocalSession.pollServer(ticket,both.getLong("changes")));
            assertEquals(1,after.getJSONArray("items").length());
            assertEquals(keep,after.getJSONArray("items").getJSONObject(0).getInt("id"));
            assertEquals(room,after.getString("room"));
            assertFalse(LocalSession.removeServerMedia(ticket,revoke));
            assertEquals(0,LocalSession.selectMedia(ticket,keep,false));
        } finally {
            LocalSession.leave(ticket);
        }
        assertNull(LocalSession.pollServer(ticket,-1));
    }
}
