package org.openplayer.app;

import static org.junit.Assert.*;

import android.graphics.Bitmap;

import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;

import java.io.ByteArrayOutputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Map;

/** Synthetic catalog only. No network, persisted settings or device media. */
@RunWith(AndroidJUnit4.class)
public final class MovieFactsTest {
    private static Catalog.Video video(long id,String title,boolean audio,int episode)throws Exception{
        return video(id,title,audio,episode,null);
    }

    private static Catalog.Video video(long id,String title,boolean audio,int episode,Object metadataId)throws Exception{
        return new Catalog.Video(LocalInterface.object("id",id,"title",title,"episode",episode,
                "audioOnly",audio,"name","private-source.mkv","location","content://example.invalid/private",
                "position",0,"duration",0,"finished",false,"metadataId",metadataId));
    }

    @Test public void correctionAcceptsOnlyExactIdsAndAnExplicitReset()throws Exception{
        Catalog.Video film=video(1,"Film",false,-1);
        JSONObject message=LocalInterface.object("action","setMetadataId","id",1,"value","tt1234567");
        assertTrue(LocalInterface.metadataChangeAllowed(message,film,false,true));
        assertFalse(LocalInterface.metadataChangeAllowed(message,film,true,true));
        assertFalse(LocalInterface.metadataChangeAllowed(message,film,false,false));
        assertFalse(LocalInterface.metadataChangeAllowed(message,null,false,true));
        assertFalse(LocalInterface.metadataChangeAllowed(message,video(1,"Audio",true,-1),false,true));
        assertFalse(LocalInterface.metadataChangeAllowed(message,video(2,"Film",false,-1),false,true));
        message.put("id",LocalSession.GUEST);
        assertFalse(LocalInterface.metadataChangeAllowed(message,
                video(LocalSession.GUEST,"Guest",false,-1),false,true));
        for(Object bad:new Object[]{"1",1.0,1.5,-1,0,JSONObject.NULL}){
            message.put("id",bad);
            assertFalse(LocalInterface.metadataChangeAllowed(message,film,false,true));
        }
        message.put("id",1).put("value","tt123456789012");
        assertTrue(LocalInterface.metadataChangeAllowed(message,film,false,true));
        for(Object bad:new Object[]{"","TT1234567","tt123456","tt1234567890123","tt123456７",
                "tt1234567 ","tt1234567/credits",1234567,true,new JSONObject(),new JSONArray()}){
            message.put("value",bad);
            assertFalse(LocalInterface.metadataChangeAllowed(message,film,false,true));
            assertNull(video(1,"Film",false,-1,bad).metadataId);
        }
        message.remove("value");
        assertFalse(LocalInterface.metadataChangeAllowed(message,film,false,true));
        message.put("value",JSONObject.NULL);
        assertTrue(LocalInterface.metadataChangeAllowed(message,film,false,false));
        assertFalse(LocalInterface.metadataChangeAllowed(message,film,true,false));
        message.put("extra",true);
        assertFalse(LocalInterface.metadataChangeAllowed(message,film,false,true));
    }

    @Test public void correctedSeriesSendsOnlyTheIdAndKeepsVerifiedEpisodes()throws Exception{
        String id="tt1234567";
        Catalog.Video episode=video(1,"Private title 2021",false,2,id);
        JSONObject query=MovieFacts.query(episode);
        assertEquals(2,query.length());
        assertTrue(query.getBoolean("series"));
        assertEquals(id,query.getString("title"));
        String url=Catalog.lookup(query,null,null).getString("url");
        assertEquals("https://v3-cinemeta.strem.io/meta/series/"+id+".json",url);
        JSONObject guide=LocalInterface.object("season",1,"episode",2,"name","Crossing");
        JSONObject data=LocalInterface.object("type","series","id",id,"name","Wave","year",2025,
                "description","A quiet journey","cast",new JSONArray().put("Actor A"),
                "videos",new JSONArray().put(guide));
        JSONObject response=LocalInterface.object("meta",data);
        JSONObject selected=Catalog.lookup(query,response.toString(),null);
        MovieFacts.Match match=MovieFacts.Match.selected(selected,true,id);
        assertTrue(match.direct);
        assertEquals(id,match.imdb);
        assertEquals("A quiet journey",match.summary.getString("description"));
        assertEquals("Actor A",match.summary.getString("cast"));
        assertEquals("Crossing",match.summary.getJSONArray("episodes").getJSONObject(0).getString("title"));
        assertTrue(MovieFacts.Match.selected(selected,false,id).imdb.isEmpty());
        assertTrue(MovieFacts.Match.selected(selected,true,"tt7654321").imdb.isEmpty());
        selected.remove("facts");
        assertTrue(MovieFacts.Match.selected(selected,true,id).imdb.isEmpty());
        data.put("type","movie");
        assertTrue(Catalog.lookup(query,response.toString(),null).isNull("id"));
        data.put("type","series").put("id","tt7654321");
        assertTrue(Catalog.lookup(query,response.toString(),null).isNull("id"));
    }

    @Test public void publicLibrarySharesOnlyAValidCorrectionAlongsideTheExistingPublicFields()throws Exception{
        JSONArray items=new JSONArray();
        for(int i=1;i<=4;i++){
            items.put(LocalInterface.object("id",i,"title","Wave","audioOnly",i==3,
                    "name","private-source.mkv","location","content://example.invalid/private",
                    "position",0,"duration",0,"finished",false,
                    "metadataId",i==1||i==3?"tt1234567":i==2?"tt1234567/credits":JSONObject.NULL));
        }
        Catalog.Library snapshot=Catalog.readSnapshot(LocalInterface.object("items",items,
                "rows",new JSONArray(),"shelves",new JSONArray(),"playlists",new JSONArray(),
                "scenes",new JSONObject()));
        assertEquals("tt1234567",snapshot.find(1).metadataId);
        assertFalse(snapshot.publicJson.contains("private-source"));
        assertFalse(snapshot.publicJson.contains("example.invalid"));
        JSONArray visible=new JSONObject(snapshot.publicJson).getJSONArray("items");
        for(int i=0;i<visible.length();i++){
            assertFalse(visible.getJSONObject(i).has("name"));
            assertFalse(visible.getJSONObject(i).has("location"));
        }
        assertEquals("tt1234567",visible.getJSONObject(0).getString("metadataId"));
        for(int i=1;i<4;i++){
            assertNull(snapshot.find(i+1).metadataId);
            assertFalse(visible.getJSONObject(i).has("metadataId"));
        }
    }

    @Test public void correctionsRetireEveryChangedEpisodeButKeepOtherGrants()throws Exception{
        MovieFacts.Grants grants=new MovieFacts.Grants();
        Catalog.Video first=video(1,"Show",false,1),second=video(2,"Show",false,2);
        Catalog.Video film=video(3,"Show",false,-1);
        for(Catalog.Video item:new Catalog.Video[]{first,second,film})grants.authorize(item,"tt7654321");
        MovieFacts.Artwork unaffected=grants.get(film.id);
        Catalog.Library updated=new Catalog.Library();
        Catalog.Video corrected=video(1,"Show",false,1,"tt1234567");
        updated.videos.add(corrected);
        updated.videos.add(video(2,"Show",false,2,"tt1234567"));
        updated.videos.add(film);
        assertFalse(MovieFacts.sameVideo(first,corrected));
        assertFalse(grants.get(1).accepts(corrected));
        grants.retain(updated);
        assertNull(grants.get(1));
        assertNull(grants.get(2));
        assertSame(unaffected,grants.get(3));
        grants.authorize(corrected,"tt7654321");
        assertNull(grants.get(1));
        grants.authorize(corrected,"tt1234567");
        assertNotNull(grants.get(1));
        updated.videos.set(0,first);
        grants.retain(updated);
        assertNull(grants.get(1));
        assertSame(unaffected,grants.get(3));
        assertEquals("Show",MovieFacts.query(first).getString("title"));
    }

    @Test public void batchAcceptsOnlyExistingVideosInFirstSeenOrder()throws Exception{
        Catalog.Library library=new Catalog.Library();
        Catalog.Video first=video(1,"Film",false,-1),second=video(2,"Show",false,2);
        library.videos.add(first);
        library.videos.add(second);
        library.videos.add(video(3,"Audio",true,-1));
        library.videos.add(video(LocalSession.GUEST,"Guest",false,-1));
        Map<Long,Catalog.Video> batch=MovieFacts.candidates(
                new JSONArray("[2,3,2,42,1,2147483647,1]"),library);
        assertEquals(Arrays.asList(2L,1L),new ArrayList<>(batch.keySet()));
        assertSame(first,batch.get(1L));
        assertSame(second,batch.get(2L));
        assertTrue(MovieFacts.candidates(null,library).isEmpty());
        JSONArray ids=new JSONArray();
        for(int i=0;i<16;i++)ids.put(1);
        assertEquals(1,MovieFacts.candidates(ids,library).size());
        ids.put(2);
        assertTrue(MovieFacts.candidates(ids,library).isEmpty());
        for(Object bad:new Object[]{0,-1,1.5,1.0,9_007_199_254_740_992L,"1",true,JSONObject.NULL,
                new JSONObject(),new JSONArray(),"file:///private-source.mkv"}){
            assertTrue(MovieFacts.candidates(new JSONArray().put(1).put(bad),library).isEmpty());
        }
    }

    @Test public void artworkIsBoundToTheCatalogIdentityAndMediaKind()throws Exception{
        Catalog.Video film=video(1,"Film",false,-1);
        MovieFacts.Artwork grant=new MovieFacts.Artwork(film,"tt1234567",null);
        assertTrue(grant.accepts(video(1,"Film",false,-1)));
        assertNull(grant.faces);
        for(Catalog.Video stale:new Catalog.Video[]{null,video(1,"Renamed",false,-1),
                video(1,"Film",true,-1),video(1,"Film",false,1),video(2,"Film",false,-1),
                video(LocalSession.GUEST,"Film",false,-1)}){
            assertFalse(grant.accepts(stale));
            assertFalse(MovieFacts.sameVideo(film,stale));
        }
    }

    @Test public void interruptedFocusDoesNotCancelTheSameTitleOnAShelf(){
        MovieFacts.Demand demand=new MovieFacts.Demand();
        java.util.concurrent.atomic.AtomicBoolean visible=new java.util.concurrent.atomic.AtomicBoolean(true);
        java.util.function.BooleanSupplier focus=visible::get,card=()->true;
        demand.add(focus);
        demand.add(card);
        visible.set(false);
        assertTrue(demand.getAsBoolean());
        demand.remove(focus);
        assertTrue(demand.getAsBoolean());
        demand.remove(card);
        assertFalse(demand.getAsBoolean());
    }

    @Test public void grantsFollowPublishedOrderAndRevokeOnClear()throws Exception{
        MovieFacts.Grants grants=new MovieFacts.Grants();
        Catalog.Video first=video(1,"Film",false,-1);
        grants.authorize(first,"tt1234567");
        MovieFacts.Artwork initial=grants.get(1);
        grants.authorize(first,"tt1234567");
        assertSame(initial,grants.get(1));
        grants.authorize(first,"tt7654321");
        assertNotSame(initial,grants.get(1));
        for(int i=2;i<=96;i++)grants.authorize(video(i,"Film "+i,false,-1),"tt1234567");
        assertNotNull(grants.get(1));
        grants.authorize(video(97,"Film 97",false,-1),"tt1234567");
        assertNull(grants.get(1));
        assertNotNull(grants.get(2));
        grants.clear();
        assertNull(grants.get(97));
    }

    @Test public void posterQueueCoalescesSnapshotsPreservesOrderAndStaysBounded()throws Exception{
        MovieFacts.PosterQueue queue=new MovieFacts.PosterQueue();
        queue.add(video(1,"One",false,-1));
        queue.add(video(2,"Two",false,-1));
        Catalog.Video replacement=video(1,"Updated",false,-1);
        queue.add(replacement);
        assertSame(replacement,queue.take());
        assertEquals(2L,queue.take().id);
        assertTrue(queue.isEmpty());
        for(int i=1;i<=40;i++)queue.add(video(i,"Title "+i,false,-1));
        assertFalse(queue.fitsBatch());
        assertEquals(9L,queue.take().id);
        for(int i=10;i<=24;i++)assertEquals((long)i,queue.take().id);
        assertTrue(queue.fitsBatch());
        queue.clear();
        assertTrue(queue.isEmpty());
    }

    @Test public void onlyShortTransientResponsesCanBeRetried(){
        for(int status:new int[]{408,502,503,504}){
            assertTrue(MovieFacts.temporaryStatus(status,null));
            assertFalse(MovieFacts.temporaryStatus(status,"60"));
        }
        for(int status:new int[]{200,301,401,403,404,410,429})
            assertFalse(MovieFacts.temporaryStatus(status,null));
    }

    @Test public void nativeAndEmbeddedLayoutsCheckImagesBeforeDisplayingThem(){
        assertNull(MovieFacts.bounds(null));
        assertNull(MovieFacts.bounds(new byte[1_572_865]));
        assertNull(NativePosters.decode("<html>missing</html>".getBytes(),false,false));
        Bitmap source=Bitmap.createBitmap(900,1300,Bitmap.Config.RGB_565);
        ByteArrayOutputStream encoded=new ByteArrayOutputStream();
        assertTrue(source.compress(Bitmap.CompressFormat.PNG,100,encoded));
        source.recycle();
        byte[] bytes=encoded.toByteArray();
        assertEquals("image/png",MovieFacts.bounds(bytes).outMimeType);
        Bitmap card=NativePosters.decode(bytes,false,false);
        assertNotNull(card);
        assertTrue(card.getWidth()<=480&&card.getHeight()<=720);
        Bitmap small=NativePosters.decode(bytes,false,true);
        assertNotNull(small);
        assertTrue(small.getWidth()<=320&&small.getHeight()<=480);
        assertTrue(small.getAllocationByteCount()<card.getAllocationByteCount());
        card.recycle();
        small.recycle();
        Bitmap tooWide=Bitmap.createBitmap(4097,2,Bitmap.Config.RGB_565);
        encoded.reset();
        assertTrue(tooWide.compress(Bitmap.CompressFormat.PNG,100,encoded));
        tooWide.recycle();
        assertNull(MovieFacts.bounds(encoded.toByteArray()));
        assertNull(NativePosters.decode(encoded.toByteArray(),true,false));
    }

    @Test public void searchDetailsAndPosterSurviveUnavailableMetadata()throws Exception{
        String id="tt1234567";
        JSONObject query=LocalInterface.object("title","Wave 2025","series",false);
        JSONObject record=LocalInterface.object("name","Wave","type","movie","id",id,"year",2025,
                "description","A quiet crossing","cast",new JSONArray().put("Actor A"));
        String results=LocalInterface.object("metas",new JSONArray().put(record)).toString();
        JSONObject selected=Catalog.lookup(query,results,null);
        MovieFacts.Match match=MovieFacts.Match.selected(selected,false);
        assertEquals(id,match.imdb);
        assertNull(match.details(query,null));
        assertNull(match.details(query,"{}"));
        assertEquals("A quiet crossing",match.summary.getString("description"));
        assertEquals("Actor A",match.summary.getString("cast"));
        JSONObject primary=LocalInterface.object("meta",LocalInterface.object("id",id,"type","movie",
                "description","Longer story","year",2025));
        JSONObject full=match.details(query,primary.toString());
        assertEquals("Longer story",full.getString("description"));
        assertEquals("Actor A",full.getString("cast"));
        assertTrue(MovieFacts.Match.selected(selected,true).imdb.isEmpty());
        selected.put("url","https://example.invalid/meta/movie/"+id+".json");
        assertTrue(MovieFacts.Match.selected(selected,false).imdb.isEmpty());
    }

    @Test public void aliasLookupUsesOnlyYearMatchedIdsAndNeverRepeats()throws Exception{
        JSONObject query=LocalInterface.object("title","அலை 2025","series",false);
        String results=LocalInterface.object("metas",new JSONArray().put(LocalInterface.object(
                "id","tt1234567","type","movie","name","Wave","releaseInfo","2025"))).toString();
        JSONObject step=Catalog.lookup(query,results,null);
        String url=step.getString("aliasUrl");
        assertTrue(url.startsWith("https://query.wikidata.org/sparql?"));
        assertTrue(url.contains("tt1234567"));
        assertFalse(android.net.Uri.decode(url).contains("அலை"));
        String aliases=LocalInterface.object("results",LocalInterface.object("bindings",new JSONArray().put(
                LocalInterface.object("id",LocalInterface.object("value","tt1234567"),
                        "alias",LocalInterface.object("value","அலை"))))).toString();
        JSONObject answer=Catalog.aliasLookup(query,results,aliases);
        assertEquals("tt1234567",answer.getString("id"));
        assertEquals("https://v3-cinemeta.strem.io/meta/movie/tt1234567.json",answer.getString("url"));
        assertFalse(answer.has("aliasUrl"));
        assertFalse(Catalog.aliasLookup(query,results,"{}").has("aliasUrl"));
        query.put("title","அலை 2024");
        assertFalse(Catalog.lookup(query,results,null).has("aliasUrl"));
        assertTrue(Catalog.aliasLookup(query,results,aliases).isNull("id"));
    }

    @Test public void missingCastUsesOnlyTheMatchedTitleAndDoesNotRequirePhotos()throws Exception{
        String id="tt1234567";
        JSONObject credit=LocalInterface.object("id",LocalInterface.object("value",id),
                "person",LocalInterface.object("value","http://www.wikidata.org/entity/Q123"),
                "name",LocalInterface.object("value","Name One"));
        JSONObject data=LocalInterface.object("results",LocalInterface.object("bindings",new JSONArray().put(credit)));
        JSONObject text=Catalog.portraits(id,"",data.toString(),null);
        assertEquals("Name One",text.getString("cast"));
        assertFalse(text.has("url"));
        assertFalse(Catalog.portraits("tt7654321","",data.toString(),null).has("cast"));
        assertFalse(Catalog.portraits(id,"Original Name",data.toString(),null).has("cast"));
        credit.put("image",LocalInterface.object("value","http://commons.wikimedia.org/wiki/Special:FilePath/Name_One.jpg"));
        JSONObject step=Catalog.portraits(id,"",data.toString(),null);
        assertEquals("Name One",step.getString("cast"));
        assertTrue(step.getString("url").startsWith("https://commons.wikimedia.org/w/api.php?"));
    }

    @Test public void hiddenAndClosedViewsNeverStartShelfLookups()throws Exception{
        MovieFacts facts=new MovieFacts(InstrumentationRegistry.getInstrumentation().getTargetContext());
        class HiddenShelf implements MovieFacts.Shelf {
            boolean visible;
            @Override public boolean browsing(){return visible;}
            @Override public Catalog.Library catalog(){throw new AssertionError("Unexpected catalog access");}
            @Override public void posterMatch(long id,String imdb){fail("Unexpected match");}
        }
        HiddenShelf shelf=new HiddenShelf();
        facts.posterBatch(new JSONArray().put(1),shelf);
        assertNull(facts.picture(video(1,"Film",false,-1),"poster",()->false));
        facts.close();
        shelf.visible=true;
        facts.posterBatch(new JSONArray().put(1),shelf);
        assertNull(facts.picture(video(1,"Film",false,-1),"poster"));
        assertFalse(facts.pending());
    }
}
