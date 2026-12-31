package org.openplayer.app;

import android.content.Context;
import android.graphics.BitmapFactory;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.LruCache;
import android.view.View;
import android.widget.ImageView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import java.net.SocketException;
import java.net.SocketTimeoutException;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.FutureTask;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import java.util.function.BooleanSupplier;

import javax.net.ssl.HttpsURLConnection;

/** Opted-in metadata for the current title and visible cards. Memory only. */
final class MovieFacts {
    interface Display { void set(JSONObject data); }
    interface Shelf {
        Catalog.Library catalog();
        boolean browsing();
        default boolean visible(long id){return true;}
        void posterMatch(long id,String imdb);
        default void posterMatch(long id,String imdb,JSONObject summary){posterMatch(id,imdb);}
    }
    private static final int MAX=1_572_864;
    static final int MAX_BATCH=16;
    private static final String TITLES="https://v3-cinemeta.strem.io/";
    private static final java.util.regex.Pattern IMDB=java.util.regex.Pattern.compile("tt[0-9]{7,12}");
    private static final String WIKIDATA="https://query.wikidata.org/sparql?";
    private static final long TTL=600_000, PARTIAL_TTL=20_000;
    private final Context context;
    private final ConnectivityManager manager;
    private final Handler ui=new Handler(Looper.getMainLooper());
    // A slow shelf lookup must never queue the focused title behind a rail.
    // Keep only the latest waiting focus when the user scrolls quickly.
    private final ExecutorService queue=new ThreadPoolExecutor(2,2,0,TimeUnit.MILLISECONDS,
            new ArrayBlockingQueue<>(1),new ThreadPoolExecutor.DiscardOldestPolicy());
    private final ExecutorService posters=Executors.newSingleThreadExecutor();
    private volatile int version, generation;
    private volatile boolean closed;
    private enum Credits { NONE, NAMES, PHOTOS }
    private Credits credits=Credits.NONE;
    private boolean listening,connected,pending;
    private Catalog.Video item;
    private JSONObject shown;
    private Display render;
    private View target;

    private static final class Recent {
        final JSONObject data;
        final long expires;
        Recent(JSONObject data,long expires){this.data=data;this.expires=expires;}
    }
    static final class Match {
        final String imdb,metadata;
        final JSONObject summary;
        final boolean direct;
        final long time=SystemClock.elapsedRealtime();
        private Match(String imdb,String metadata,JSONObject summary,boolean direct){
            this.imdb=imdb;
            this.metadata=metadata;
            this.summary=summary;
            this.direct=direct;
        }

        static Match selected(JSONObject selected,boolean series){
            return selected(selected,series,null);
        }

        static Match selected(JSONObject selected,boolean series,String directId){
            String id=selected.optString("id","");
            String url=selected.optString("url","");
            if(!validId(id)||!url.equals(metadataUrl(id,series))||directId!=null&&!id.equals(directId))
                return new Match("","",null,false);
            JSONObject summary=selected.optJSONObject("facts");
            if(summary==null||!id.equals(summary.optString("id",""))){
                if(directId!=null)return new Match("","",null,false);
                summary=LocalInterface.object("id",id,"description","","cast","","rating","",
                        "year","","genres","","episodes",new JSONArray());
            }
            return new Match(id,url,summary,directId!=null);
        }

        JSONObject details(JSONObject query,String body)throws Exception{
            if(body==null||imdb.isEmpty())return null;
            JSONObject full=Catalog.details(query,body,imdb,summary);
            return full!=null&&imdb.equals(full.optString("id",""))?full:null;
        }
    }
    // The catalog ID alone is insufficient if a library refresh replaced a title.
    static final class Artwork {
        final long id;
        final String key,imdb;
        final JSONArray faces;
        Artwork(Catalog.Video video,String imdb,JSONArray faces){
            id=video.id;key=key(video);this.imdb=imdb;this.faces=faces;
        }
        boolean accepts(Catalog.Video video){return eligible(video)&&video.id==id&&key.equals(key(video));}
    }
    private final LruCache<String,Recent> recent=new LruCache<>(12);
    // A direct series request already contains the episode guide. Bound
    // retained full responses as tightly as the focused-details cache.
    private final LruCache<String,Match> matches=new LruCache<String,Match>(96){
        @Override protected int sizeOf(String key,Match match){return match.direct?8:1;}
    };
    // A focus and a card can share a lookup. Losing one of them must not
    // cancel the response while the other still wants this exact title.
    static final class Demand implements BooleanSupplier {
        private final CopyOnWriteArrayList<BooleanSupplier> readers=new CopyOnWriteArrayList<>();
        void add(BooleanSupplier current){readers.add(current);}
        void remove(BooleanSupplier current){readers.remove(current);}
        @Override public boolean getAsBoolean(){
            for(BooleanSupplier reader:readers)if(reader.getAsBoolean())return true;
            return false;
        }
    }
    private final class Search {
        final Demand demand=new Demand();
        final FutureTask<Match> task;
        Search(Catalog.Video video,int token){
            task=new FutureTask<>(()->resolve(video,()->token==generation&&demand.getAsBoolean()));
        }
    }
    private final Map<String,Search> searching=new HashMap<>();
    // Mirror the order of matches published to the interface. Reading a
    // backdrop repeatedly should never evict a more recently approved poster.
    static final class Grants {
        private final LinkedHashMap<Long,Artwork> entries=new LinkedHashMap<>();
        synchronized void authorize(Catalog.Video video,String imdb){
            if(!eligible(video)||!validId(imdb)||video.metadataId!=null&&!video.metadataId.equals(imdb))return;
            Artwork grant=entries.remove(video.id);
            if(grant==null||!grant.accepts(video)||!grant.imdb.equals(imdb))
                grant=new Artwork(video,imdb,null);
            entries.put(video.id,grant);
            if(entries.size()>96)entries.remove(entries.keySet().iterator().next());
        }
        synchronized Artwork get(long id){return entries.get(id);}
        synchronized void retain(Catalog.Library library){
            if(entries.isEmpty())return;
            HashSet<Long> current=new HashSet<>();
            for(Catalog.Video video:library.videos){
                Artwork grant=entries.get(video.id);
                if(grant!=null&&grant.accepts(video))current.add(video.id);
                if(current.size()==entries.size())return;
            }
            entries.keySet().retainAll(current);
        }
        synchronized void clear(){entries.clear();}
    }
    private final Grants artwork=new Grants();
    private volatile Artwork focused;
    static final class PosterQueue {
        private final LinkedHashMap<Long,Catalog.Video> entries=new LinkedHashMap<>();
        void add(Catalog.Video video){
            // Repeated visibility events must not push the oldest visible
            // card to the end indefinitely. A new snapshot can replace it.
            entries.put(video.id,video);
            if(entries.size()>2*MAX_BATCH)entries.remove(entries.keySet().iterator().next());
        }
        Catalog.Video take(){return entries.remove(entries.keySet().iterator().next());}
        boolean isEmpty(){return entries.isEmpty();}
        boolean fitsBatch(){return entries.size()<=MAX_BATCH;}
        void clear(){entries.clear();}
    }
    private final PosterQueue waiting=new PosterQueue();
    private Catalog.Video running;
    private int runningGeneration;
    private long nextStart;
    private Shelf shelf;
    private NativePosters nativePosters;
    private boolean scheduled;
    private final Runnable next=this::nextPoster;

    private final Runnable reload=()->{
        boolean available=online();
        if(item==null){
            if(!available)revoke();
        }else if(available!=connected)refresh();
        if(available&&nativePosters!=null)nativePosters.refresh();
    };
    private final ConnectivityManager.NetworkCallback monitor=new ConnectivityManager.NetworkCallback(){
        @Override public void onLost(Network network){ui.post(reload);}
        @Override public void onAvailable(Network network){ui.post(reload);}
        @Override public void onCapabilitiesChanged(Network network,NetworkCapabilities caps){ui.post(reload);}
    };

    MovieFacts(Context host){
        context=host.getApplicationContext();
        manager=context.getSystemService(ConnectivityManager.class);
    }

    boolean connected(){return connected;}
    boolean pending(){return pending;}
    boolean online(){
        if(closed||!Options.enabled(context,"online",false)||manager==null)return false;
        try{
            Network net=manager.getActiveNetwork();
            NetworkCapabilities caps=net==null?null:manager.getNetworkCapabilities(net);
            return caps!=null&&caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
                    &&caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET);
        }catch(SecurityException unavailable){return false;}
    }
    private void listen(){
        if(listening||manager==null)return;
        try{
            manager.registerDefaultNetworkCallback(monitor);
            listening=true;
        }catch(RuntimeException unavailable){
            // Each request also checks the active network if callbacks are unavailable.
        }
    }
    private void stopListening(){
        if(listening){
            try{manager.unregisterNetworkCallback(monitor);}catch(RuntimeException ignored){}
            listening=false;
        }
        ui.removeCallbacks(reload);
    }

    static boolean eligible(Catalog.Video video){
        return video!=null&&video.id>0&&video.id!=LocalSession.GUEST&&!video.audioOnly;
    }
    static boolean validId(String id){return id!=null&&IMDB.matcher(id).matches();}
    private static String metadataUrl(String id,boolean series){
        return TITLES+"meta/"+(series?"series/":"movie/")+id+".json";
    }
    private static String key(Catalog.Video video){
        return (video.stream?"stream:":"local:")+(video.episode>=0?"series:":"movie:")+(video.metadataId==null?"":video.metadataId)+":"+video.title;
    }
    static boolean sameVideo(Catalog.Video a,Catalog.Video b){
        return eligible(a)&&eligible(b)&&a.id==b.id&&key(a).equals(key(b));
    }

    // Reject malformed messages before enqueuing anything. A forgotten ID is
    // harmless: library updates can race an already visible card.
    static Map<Long,Catalog.Video> candidates(JSONArray ids,Catalog.Library library){
        LinkedHashMap<Long,Catalog.Video> videos=new LinkedHashMap<>();
        if(ids==null||ids.length()>MAX_BATCH)return videos;
        for(int i=0;i<ids.length();i++){
            Object value=ids.opt(i);
            if(!(value instanceof Integer||value instanceof Long))return java.util.Collections.emptyMap();
            long id=((Number)value).longValue();
            if(id<=0||id>9_007_199_254_740_991L)return java.util.Collections.emptyMap();
            Catalog.Video video=library.find(id);
            if(eligible(video))videos.put(id,video);
        }
        return videos;
    }

    void posterBatch(JSONArray ids,Shelf source){
        if(closed||!source.browsing()||!online())return;
        for(Catalog.Video video:candidates(ids,source.catalog()).values()){
            // A manual ID already identifies an image. Do not make the shelf
            // wait for a catalogue lookup (or submit a filename as a fallback).
            if (authorizeManual(video)) {
                source.posterMatch(video.id,video.metadataId);
                // Keep going by public ID so manual matches also acquire genres.
            }
            if(generation==runningGeneration&&sameVideo(running,video))continue;
            waiting.add(video);
        }
        if(waiting.isEmpty())return;
        shelf=source;
        listen();
        resumePosters();
    }

    void watch(MainActivity host,ImageView image,Catalog.Video video,boolean backdrop){
        if(closed||!Options.enabled(context,"online",false))return;
        listen();
        if(nativePosters==null)nativePosters=new NativePosters(host,this,posters);
        nativePosters.watch(image,video,backdrop);
    }

    void resumed(){
        if(nativePosters!=null&&!closed&&Options.enabled(context,"online",false)){
            listen();
            nativePosters.refresh();
        }
        resumePosters();
    }

    void trimMemory(){
        if(nativePosters!=null)nativePosters.trimMemory();
    }

    String authorized(Catalog.Video video){
        Artwork grant=artwork.get(video.id);
        return grant!=null&&grant.accepts(video)?grant.imdb:null;
    }

    void resumePosters(){
        if(closed||scheduled||running!=null||waiting.isEmpty())return;
        scheduled=true;
        ui.postAtTime(next,Math.max(nextStart,SystemClock.uptimeMillis()));
    }

    boolean roomForNativeBatch(){return waiting.fitsBatch();}

    private void nextPoster(){
        scheduled=false;
        if(running!=null||waiting.isEmpty()||shelf==null)return;
        // While details are open, leave the network free for credits and faces.
        // The next focus change resumes pending work on the main thread.
        if(item!=null&&credits!=Credits.NONE)return;
        final Shelf source=shelf;
        // Full-screen playback and backgrounding temporarily hide the WebView.
        // Resume on its return. Revoking consent still drops all queued work.
        if(!source.browsing())return;
        if(!online()){revoke();return;}
        boolean wasFull=!waiting.fitsBatch();
        Catalog.Video video=waiting.take();
        if(wasFull&&waiting.fitsBatch()&&source==nativePosters)nativePosters.refresh();
        if(!source.visible(video.id)||!sameVideo(video,source.catalog().find(video.id))){
            resumePosters();
            return;
        }
        running=video;
        final Catalog.Library snapshot=source.catalog();
        final int token=generation;
        runningGeneration=token;
        nextStart=SystemClock.uptimeMillis()+250;
        posters.execute(()->{
            Match result=null;
            try{
                BooleanSupplier current=()->token==generation&&(source.catalog()==snapshot
                        ||sameVideo(video,source.catalog().find(video.id)));
                result=match(video,current);
                if(result!=null&&!result.direct&&!result.imdb.isEmpty()&&result.summary!=null
                        &&result.summary.optString("genres","").isEmpty()&&current.getAsBoolean()){
                    String data=text(video,result.metadata,TITLES+"meta/",current);
                    JSONObject full=result.details(query(video),data);
                    if(full!=null)result=new Match(result.imdb,result.metadata,full,false);
                }
            }catch(Exception unavailable){/* The local cover stays visible. */}
            final Match found=result;
            ui.post(()->{
                running=null;
                if(token==generation&&source==shelf&&found!=null&&!found.imdb.isEmpty()
                        &&sameVideo(video,source.catalog().find(video.id))&&online()){
                    if(!source.browsing())waiting.add(video);
                    else if(source.visible(video.id)){
                        remember(video,found.imdb,found.summary,false);
                        artwork.authorize(video,found.imdb);
                        source.posterMatch(video.id,found.imdb,found.summary);
                    }
                }
                resumePosters();
            });
        });
    }

    static JSONObject query(Catalog.Video video)throws org.json.JSONException{
        return new JSONObject().put("title",video.lookupTitle()).put("series",video.episode>=0);
    }

    private static boolean cacheable(JSONObject details){
        JSONArray episodes=details==null?null:details.optJSONArray("episodes");
        return episodes==null||episodes.length()<=160;
    }

    // Only Rust constructs the cleaned search and selects an unambiguous ID.
    // Coalesce a simultaneous focus and card lookup for the same movie/series.
    // No caller waits on the UI thread or holds the cache lock during I/O.
    private Match match(Catalog.Video video,BooleanSupplier current)throws Exception{
        final int token=generation;
        if(!current.getAsBoolean()||!online())return null;
        final String key=key(video);
        Search search;
        synchronized(searching){
            if(token!=generation)return null;
            Match old=matches.get(key);
            if(old!=null&&SystemClock.elapsedRealtime()-old.time<(old.imdb.isEmpty()?90_000:TTL))return old;
            search=searching.get(key);
            // A previous focus may have already canceled its transfer. Never
            // join that abandoned job while its worker is removing it.
            if(search==null||!search.demand.getAsBoolean()){
                search=new Search(video,token);
                searching.put(key,search);
            }
            search.demand.add(current);
        }
        try{
            search.task.run();
            Match answer=search.task.get();
            if(answer!=null&&current.getAsBoolean()&&cacheable(answer.summary)&&online()){
                synchronized(searching){
                    if(token==generation)matches.put(key,answer);
                }
            }
            return token==generation&&current.getAsBoolean()?answer:null;
        }finally{
            search.demand.remove(current);
            if(search.task.isDone())synchronized(searching){searching.remove(key,search);}
        }
    }

    private Match resolve(Catalog.Video video,BooleanSupplier active)throws Exception{
        if(!active.getAsBoolean()||!online())return null;
        JSONObject query=query(video);
        String url=Catalog.lookup(query,null,null).optString("url","");
        String title=video.lookupTitle();
        String directId=validId(title)?title:null;
        if(directId!=null&&!url.equals(metadataUrl(directId,video.episode>=0)))return null;
        String results=text(video,url,directId==null?TITLES+"catalog/":TITLES+"meta/",active);
        if(results==null||!active.getAsBoolean()||!online())return null;
        JSONObject selected=Catalog.lookup(query,results,null);
        // Only Rust can request this single extra step. The URL contains
        // same-year candidate IDs, never the local title.
        if(directId==null&&selected.isNull("id")&&selected.has("aliasUrl")){
            String aliases=text(video,selected.optString("aliasUrl",""),WIKIDATA,active);
            if(aliases==null||!active.getAsBoolean()||!online())return null;
            selected=Catalog.aliasLookup(query,results,aliases);
        }
        return Match.selected(selected,video.episode>=0,directId);
    }

    void show(View parent,Catalog.Video video,Display display){
        show(parent,video,Credits.NONE,display);
    }
    void showCredits(View parent,Catalog.Video video,Display display){
        show(parent,video,Credits.NAMES,display);
    }
    void show(View parent,Catalog.Video video,boolean cast,Display display){
        show(parent,video,cast?Credits.PHOTOS:Credits.NONE,display);
    }
    private void show(View parent,Catalog.Video video,Credits requested,Display display){
        cancel();
        if(closed||!eligible(video)||!Options.enabled(context,"online",false))return;
        item=video;
        render=display;
        target=parent;
        credits=requested;
        listen();
        refresh();
    }

    private void refresh(){
        if(closed||item==null||render==null)return;
        final int token=++version;
        focused=null;
        shown=null;
        connected=online();
        if(!connected){revoke();pending=false;render.set(null);return;}
        final Catalog.Video current=item;
        final Credits requested=credits;
        final String key=key(current);
        Recent known=recent.get(key);
        final Recent cached=known!=null&&SystemClock.elapsedRealtime()<known.expires?known:null;
        pending=cached==null;
        if(cached!=null){
            // Native detail views can request facts in their constructor.
            if(target.isAttachedToWindow())deliver(token,current,key,cached.data,cached.expires);
            else target.post(()->deliver(token,current,key,cached.data,cached.expires));
            if(requested==Credits.NONE||cached.data.has("portraits")
                    ||requested==Credits.NAMES&&!cached.data.optString("cast","").isEmpty())return;
        }else render.set(null);
        ui.postDelayed(()->{
            if(token!=version||closed||target==null||!target.isAttachedToWindow())return;
            if(!online()){refresh();return;}
            queue.execute(()->{
                BooleanSupplier active=()->token==version&&!closed;
                try{
                    final JSONObject facts;
                    final long expires;
                    if(cached!=null){
                        facts=cached.data;
                        expires=cached.expires;
                    }
                    else{
                        Match resolved=null;
                        try { resolved=match(current,active); }
                        catch (Exception unavailable) { if (!validId(current.metadataId)) return; }
                        if(!active.getAsBoolean()||!online())return;
                        final Match selected=resolved;
                        if(selected==null||selected.imdb.isEmpty()){
                            // A manual ID is enough to check free credits without
                            // sending a filename if the catalogue is unavailable.
                            if(!validId(current.metadataId)||requested==Credits.NONE)return;
                            facts=new JSONObject().put("id",current.metadataId).put("episodes",new JSONArray());
                            expires=SystemClock.elapsedRealtime()+PARTIAL_TTL;
                        }else{
                            // A direct IMDb correction has already fetched and
                            // verified the full metadata, including episodes.
                            JSONObject full=selected.direct?selected.summary:null;
                            if(!selected.direct){
                                ui.post(()->deliver(token,current,key,selected.summary,0));
                                try{
                                    String metadata=text(current,selected.metadata,TITLES+"meta/",active);
                                    if(!active.getAsBoolean()||!online())return;
                                    full=selected.details(query(current),metadata);
                                }catch(IOException|org.json.JSONException unavailable){
                                    // Credits for a confirmed ID can still be resolved.
                                }
                            }
                            if(!active.getAsBoolean()||!online())return;
                            facts=full==null?selected.summary:full;
                            expires=SystemClock.elapsedRealtime()+(full==null?PARTIAL_TTL:TTL);
                            ui.post(()->deliver(token,current,key,facts,expires));
                        }
                    }
                    if(requested==Credits.NONE||!active.getAsBoolean()||!online())return;
                    String id=facts.optString("id","");
                    String actors=facts.optString("cast","");
                    boolean missing=actors.isEmpty();
                    if(!missing&&requested==Credits.NAMES)return;
                    String names=text(current,Catalog.portraits(id,actors,null,null).optString("url",""),WIKIDATA,active);
                    if(names==null||!active.getAsBoolean()||!online())return;
                    JSONObject step=Catalog.portraits(id,actors,names,null);
                    JSONObject enriched=withCredits(facts,step);
                    actors=enriched.optString("cast","");
                    boolean photos=requested==Credits.PHOTOS&&!actors.isEmpty()&&!step.isNull("url");
                    if(requested==Credits.PHOTOS&&!photos)enriched.put("portraits",new JSONArray());
                    if(!actors.isEmpty()||!enriched.optString("directors").isEmpty()
                            ||!enriched.optString("writers").isEmpty()){
                        ui.post(()->deliver(token,current,key,enriched,expires));
                    }
                    if(!photos)return;
                    String images=text(current,step.optString("url",""),"https://commons.wikimedia.org/w/api.php?",active);
                    if(images==null||!active.getAsBoolean()||!online())return;
                    JSONArray list=Catalog.portraits(id,actors,names,images).optJSONArray("portraits");
                    if(list==null)return;
                    JSONObject complete=new JSONObject(enriched.toString()).put("portraits",list);
                    ui.post(()->deliver(token,current,key,complete,expires));
                }catch(Exception unavailable){
                    // Missing credits must not invalidate artwork or block playback.
                }finally{
                    ui.post(()->{
                        if(token!=version||!pending||render==null)return;
                        pending=false;
                        connected=online();
                        if(!connected)revoke();
                        render.set(null);
                    });
                }
            });
        },cached==null?130:0);
    }

    static JSONObject withCredits(JSONObject facts,JSONObject step) throws org.json.JSONException {
        JSONObject result=new JSONObject(facts.toString());
        for(String key:new String[]{"cast","directors","writers"}){
            if(result.optString(key,"").isEmpty()&&!step.optString(key,"").isEmpty())
                result.put(key,step.getString(key));
        }
        return result;
    }

    private void remember(Catalog.Video video,String imdb,JSONObject facts,boolean full){
        if(closed||!eligible(video)||!validId(imdb))return;
        final int token=generation;
        final String genres=facts==null?"":facts.optString("genres","");
        final String year=facts==null?"":facts.optString("year","");
        final String released=facts==null?"":facts.optString("releaseDate","");
        // Serialise short catalogue writes with cancellation and keep them
        // off both the playback thread and the Android main thread.
        posters.execute(()->{
            if(!closed&&token==generation&&Options.enabled(context,"online",false))
                Catalog.saveShelf(video.id,imdb,genres,year,released,full);
        });
    }
    private void deliver(int token,Catalog.Video current,String key,JSONObject facts,long expires){
        if(token!=version||target==null||!target.isAttachedToWindow()||!online()||render==null)return;
        String id=facts.optString("id","");
        if(!validId(id)||current.metadataId!=null&&!current.metadataId.equals(id))return;
        pending=false;
        if(expires!=0&&cacheable(facts))recent.put(key,new Recent(facts,expires));
        if(shown==facts)return;
        shown=facts;
        remember(current,id,facts,expires!=0);
        artwork.authorize(current,id);
        focused=new Artwork(current,id,facts.optJSONArray("portraits"));
        if(nativePosters!=null)nativePosters.refresh();
        render.set(facts);
    }

    static BitmapFactory.Options bounds(byte[] bytes){
        if(bytes==null||bytes.length==0||bytes.length>MAX)return null;
        BitmapFactory.Options image=new BitmapFactory.Options();
        image.inJustDecodeBounds=true;
        try{BitmapFactory.decodeByteArray(bytes,0,bytes.length,image);}
        catch(RuntimeException malformed){return null;}
        if(image.outWidth<=0||image.outHeight<=0||image.outWidth>4096||image.outHeight>4096
                ||image.outWidth*image.outHeight>8388608
                ||!("image/jpeg".equals(image.outMimeType)||"image/webp".equals(image.outMimeType)
                ||"image/png".equals(image.outMimeType)))return null;
        return image;
    }

    private String text(Catalog.Video video,String url,String prefix,BooleanSupplier active)throws Exception{
        if(!url.startsWith(prefix))return null;
        String accept=url.startsWith(WIKIDATA)?
                "application/sparql-results+json, application/json":"application/json";
        byte[] data=download(video,url,active,accept,MAX);
        return data==null?null:new String(data,StandardCharsets.UTF_8);
    }

    // A card retains its match while focus moves. Cast images additionally
    // require the focused title and its validated, attributed Commons entry.
    byte[] picture(Catalog.Video video,String role){
        return picture(video,role,()->true);
    }

    byte[] picture(Catalog.Video video,String role,BooleanSupplier wanted){
        if(closed||!eligible(video)||!wanted.getAsBoolean()||!Options.enabled(context,"online",false))return null;
        final int token=generation;
        if("poster".equals(role)||"backdrop".equals(role)||"logo".equals(role)){
            byte[] saved=Catalog.shelfImage(video.id,role);
            if(saved!=null&&token==generation&&wanted.getAsBoolean()&&bounds(saved)!=null)return saved;
        }
        if(!online())return null;
        final Artwork grant=artwork.get(video.id);
        if(grant==null||!grant.accepts(video))return null;
        final BooleanSupplier active=()->token==generation&&wanted.getAsBoolean()&&artwork.get(video.id)==grant;
        try{
            if(role.matches("face-[0-5]")){
                final Artwork cast=focused;
                if(cast==null||!cast.accepts(video)||!cast.imdb.equals(grant.imdb)||cast.faces==null)return null;
                for(int i=0;i<cast.faces.length();i++){
                    JSONObject entry=cast.faces.optJSONObject(i);
                    if(entry==null||!role.equals("face-"+entry.optInt("index",-1)))continue;
                    String url=entry.optString("thumbnail","");
                    if(!url.startsWith("https://thumb.wikimedia.org/wikipedia/commons/thumb/")||
                            url.contains("..")||url.contains("?")||url.contains("#")||url.contains("\\"))return null;
                    return download(video,url,()->cast==focused&&active.getAsBoolean(),
                            "image/jpeg,image/png,image/webp",192*1024);
                }
                return null;
            }
            String segment;
            switch(role){
                case "backdrop":segment="background/medium";break;
                case "poster":segment="poster/small";break;
                case "logo":segment="logo/medium";break;
                default:return null;
            }
            byte[] data=download(video,"https://images.metahub.space/"+segment+"/"+grant.imdb+"/img",
                    active,"image/webp,image/png,image/jpeg",MAX);
            // The protected stream client handles both poster sizes itself.
            // Only local requests with a missing or malformed thumbnail can
            // try a second size. No change of host, ID or permission.
            if(!video.stream&&"poster".equals(role)&&data!=null&&bounds(data)==null
                    &&active.getAsBoolean()&&online()){
                data=transfer("https://images.metahub.space/poster/medium/"+grant.imdb+"/img",
                        active,"image/webp,image/png,image/jpeg",MAX);
            }
            if(bounds(data)==null||!active.getAsBoolean()||!Options.enabled(context,"online",false))return null;
            Catalog.saveShelf(video.id,grant.imdb,"","","",false);
            Catalog.saveShelfImage(video.id,grant.imdb,role,data);
            return data;
        }catch(Exception unavailable){return null;}
    }

    static boolean temporaryStatus(int status,String retryAfter){
        return retryAfter==null&&(status==408||status==502||status==503||status==504);
    }

    // One bounded retry for a transient failure. No retries after opt-out,
    // cancellation, throttling, TLS validation failures or a permanent miss.
    private byte[] download(Catalog.Video video,String url,BooleanSupplier active,String accept,int limit)throws Exception{
        if(video.stream){
            // Stream metadata never uses the direct title connection, even
            // after the user permits a torrent session without a proxy.
            if(!active.getAsBoolean()||!online())return null;
            byte[] bytes=Catalog.streamArtwork(url);
            return bytes!=null&&bytes.length<=limit&&active.getAsBoolean()&&online()?bytes:null;
        }
        long started=SystemClock.elapsedRealtime();
        try{
            return transfer(url,active,accept,limit);
        }catch(SocketTimeoutException|SocketException|EOFException interrupted){
            if(!active.getAsBoolean()||!online()||SystemClock.elapsedRealtime()-started>=5_000)return null;
            Thread.sleep(250);
            return transfer(url,active,accept,limit);
        }
    }

    private byte[] transfer(String url,BooleanSupplier active,String accept,int limit)throws IOException{
        if(!active.getAsBoolean()||!online())return null;
        HttpsURLConnection connection=(HttpsURLConnection)new URL(url).openConnection();
        connection.setUseCaches(false);
        connection.setInstanceFollowRedirects(false);
        connection.setConnectTimeout(3500);
        connection.setReadTimeout(4500);
        connection.setRequestProperty("User-Agent","OpenPlayer/" + BuildConfig.VERSION_NAME + " (Android " + BuildConfig.APPLICATION_ID + ")");
        connection.setRequestProperty("Accept",accept);
        try{
            if(!active.getAsBoolean()||!online())return null;
            int status=connection.getResponseCode();
            // Empty bytes identify a confirmed thumbnail miss. Null means a
            // cancellation or unavailable service and must never retry here.
            if((status==404||status==410)&&url.startsWith("https://images.metahub.space/poster/small/"))
                return new byte[0];
            if(temporaryStatus(status,connection.getHeaderField("Retry-After")))
                throw new SocketException("Temporary metadata service failure");
            long length=connection.getContentLengthLong();
            if(status!=200||length>limit)return null;
            try(InputStream in=connection.getInputStream();ByteArrayOutputStream out=new ByteArrayOutputStream()){
                byte[] buffer=new byte[8192];
                int n;
                while((n=in.read(buffer))!=-1){
                    if(out.size()+n>limit||!active.getAsBoolean()||closed)return null;
                    out.write(buffer,0,n);
                }
                if(length>=0&&out.size()<length)throw new EOFException();
                return active.getAsBoolean()&&online()?out.toByteArray():null;
            }
        }finally{connection.disconnect();}
    }

    void cancel(){
        ++version;
        focused=null;
        shown=null;
        item=null;
        target=null;
        render=null;
        connected=false;
        pending=false;
        if(shelf==null&&(nativePosters==null||!nativePosters.browsing()))stopListening();
        else resumePosters();
    }

    boolean authorizeManual(Catalog.Video video){
        if(!eligible(video)||!validId(video.metadataId)||!online())return false;
        remember(video,video.metadataId,null,false);
        artwork.authorize(video,video.metadataId);
        return true;
    }

    void retry(Catalog.Video video){
        if(!eligible(video))return;
        String key=key(video);
        recent.remove(key);
        synchronized(searching){matches.remove(key);}
        if(sameVideo(item,video))cancel();
    }

    void libraryChanged(Catalog.Library library){
        // A correction can cover several seasons. Drop grants for every
        // modified episode and leave unrelated visible cards untouched.
        artwork.retain(library);
        if(item!=null&&!sameVideo(item,library.find(item.id)))cancel();
    }

    private void revoke(){
        synchronized(searching){
            ++generation;
            searching.clear();
            matches.evictAll();
        }
        focused=null;
        shown=null;
        recent.evictAll();
        artwork.clear();
        if(nativePosters!=null)nativePosters.clear();
        waiting.clear();
        shelf=null;
        ui.removeCallbacks(next);
        scheduled=false;
        if(item==null&&(closed||nativePosters==null||!nativePosters.browsing()
                ||!Options.enabled(context,"online",false)))stopListening();
    }

    void clear(){cancel();revoke();}
    void close(){closed=true;clear();queue.shutdownNow();posters.shutdownNow();}
}
