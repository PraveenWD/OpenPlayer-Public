package org.openplayer.app;

import android.app.ActivityManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Rect;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.LruCache;
import android.view.View;
import android.view.ViewTreeObserver;
import android.widget.ImageView;

import org.json.JSONArray;

import java.util.LinkedHashSet;
import java.util.concurrent.ExecutorService;

/** Visible cards in the native layout used when WebView is unavailable. */
final class NativePosters implements MovieFacts.Shelf {
    private final MainActivity host;
    private final MovieFacts facts;
    private final ExecutorService worker;
    private final boolean low;
    private final Handler ui=new Handler(Looper.getMainLooper());
    private final LruCache<String,Bitmap> bitmaps;
    private final LruCache<String,Long> misses=new LruCache<>(64);
    private final LinkedHashSet<Card> cards=new LinkedHashSet<>();
    private final Rect bounds=new Rect();
    private final ViewTreeObserver.OnScrollChangedListener scroll=this::refresh;
    private final Runnable scan=this::scanVisible;
    private boolean scheduled,loading;
    private volatile int generation;

    NativePosters(MainActivity host,MovieFacts facts,ExecutorService worker){
        this.host=host;
        this.facts=facts;
        this.worker=worker;
        ActivityManager manager=host.getSystemService(ActivityManager.class);
        low=manager.isLowRamDevice()||manager.getMemoryClass()<=128||Options.enabled(host,"low",false);
        bitmaps=new LruCache<String,Bitmap>((low?2:4)*1024*1024){
            @Override protected int sizeOf(String key,Bitmap image){return image.getAllocationByteCount();}
        };
    }

    private final class Card implements View.OnAttachStateChangeListener {
        final ImageView image;
        final Catalog.Video video;
        final boolean backdrop;
        volatile boolean wanted;
        long nextAttempt;
        String shown;

        Card(ImageView image,Catalog.Video video,boolean backdrop){
            this.image=image;
            this.video=video;
            this.backdrop=backdrop;
        }
        @Override public void onViewAttachedToWindow(View view){
            if(cards.isEmpty())view.getViewTreeObserver().addOnScrollChangedListener(scroll);
            cards.add(this);
            refresh();
        }
        @Override public void onViewDetachedFromWindow(View view){
            hide();
            cards.remove(this);
            if(cards.isEmpty()){
                ViewTreeObserver tree=view.getViewTreeObserver();
                if(tree.isAlive())tree.removeOnScrollChangedListener(scroll);
                unschedule();
            }
        }
        boolean visible(){
            return image.isShown()&&image.getWindowVisibility()==View.VISIBLE&&image.getGlobalVisibleRect(bounds);
        }
        void hide(){
            wanted=false;
            nextAttempt=0;
            if(shown!=null)image.setImageDrawable(null);
            shown=null;
        }
    }

    void watch(ImageView image,Catalog.Video video,boolean backdrop){
        Card card=new Card(image,video,backdrop);
        image.addOnAttachStateChangeListener(card);
        if(image.isAttachedToWindow())card.onViewAttachedToWindow(image);
    }

    @Override public boolean browsing(){return !cards.isEmpty()&&host.nativeBrowsing();}
    @Override public Catalog.Library catalog(){return host.library;}
    @Override public boolean visible(long id){
        for(Card card:cards)if(card.video.id==id&&card.visible())return true;
        return false;
    }
    @Override public void posterMatch(long id,String imdb){refresh();}

    void refresh(){
        if(scheduled||cards.isEmpty())return;
        scheduled=true;
        ui.postDelayed(scan,100);
    }

    private void unschedule(){
        ui.removeCallbacks(scan);
        scheduled=false;
    }

    private void scanVisible(){
        scheduled=false;
        if(!browsing())return;
        if(!facts.online()){clear();return;}
        long now=SystemClock.elapsedRealtime();
        boolean canRequest=facts.roomForNativeBatch();
        LinkedHashSet<Long> batch=new LinkedHashSet<>();
        for(Card card:cards){
            Catalog.Video video=card.video;
            if(!card.visible()||!MovieFacts.sameVideo(video,catalog().find(video.id))){
                card.hide();
                continue;
            }
            card.wanted=true;
            String imdb=facts.authorized(video);
            if(imdb==null){
                if(card.shown!=null)card.hide();
                if(canRequest&&now>=card.nextAttempt){
                    if(batch.size()==MovieFacts.MAX_BATCH){refresh();continue;}
                    batch.add(video.id);
                    card.nextAttempt=now+90_000;
                }
                continue;
            }
            String role=card.backdrop?"backdrop":"poster";
            if(card.backdrop&&missing(imdb+"/"+role,now))role="poster";
            String key=imdb+"/"+role;
            if(card.shown!=null&&!card.shown.startsWith(imdb+"/")){
                card.image.setImageDrawable(null);
                card.shown=null;
            }
            if(key.equals(card.shown)||missing(key,now))continue;
            Bitmap bitmap=bitmaps.get(key);
            if(bitmap!=null){
                card.image.setImageBitmap(bitmap);
                card.shown=key;
            }else if(!loading)load(card,imdb,role,key);
        }
        if(!batch.isEmpty())facts.posterBatch(new JSONArray(batch),this);
    }

    private boolean missing(String key,long now){
        Long until=misses.get(key);
        return until!=null&&now<until;
    }

    // Share the serial shelf worker and allow only one outstanding image.
    // A detached or recycled view must never receive a late result.
    private void load(Card card,String imdb,String role,String key){
        loading=true;
        int token=generation;
        worker.execute(()->{
            Bitmap image=null;
            if(token==generation&&card.wanted&&imdb.equals(facts.authorized(card.video))){
                byte[] bytes=facts.picture(card.video,role,()->token==generation&&card.wanted);
                if(bytes!=null&&token==generation&&card.wanted)
                    image=decode(bytes,role.equals("backdrop"),low);
            }
            Bitmap result=image;
            ui.post(()->{
                loading=false;
                if(token==generation&&card.wanted&&browsing()&&facts.online()
                        &&imdb.equals(facts.authorized(card.video))
                        &&MovieFacts.sameVideo(card.video,catalog().find(card.video.id))){
                    if(result==null)misses.put(key,SystemClock.elapsedRealtime()+30_000);
                    else bitmaps.put(key,result);
                }
                refresh();
            });
        });
    }

    static Bitmap decode(byte[] bytes,boolean backdrop,boolean low){
        BitmapFactory.Options opts=MovieFacts.bounds(bytes);
        if(opts==null)return null;
        opts.inJustDecodeBounds=false;
        opts.inPreferredConfig=Bitmap.Config.RGB_565;
        int width=backdrop?(low?896:1280):(low?320:480);
        int height=backdrop?width*9/16:width*3/2;
        opts.inSampleSize=1;
        while(opts.outWidth>width*opts.inSampleSize||opts.outHeight>height*opts.inSampleSize)
            opts.inSampleSize*=2;
        try{return BitmapFactory.decodeByteArray(bytes,0,bytes.length,opts);}
        catch(RuntimeException malformed){return null;}
    }

    void trimMemory(){
        if(browsing())bitmaps.evictAll();
        else clear();
    }
    void clear(){
        ++generation;
        unschedule();
        bitmaps.evictAll();
        misses.evictAll();
        for(Card card:cards)card.hide();
    }
}
