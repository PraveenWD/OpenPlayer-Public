package org.openplayer.app;

import android.app.ActivityManager;
import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.media.MediaMetadataRetriever;
import android.os.Build;
import android.os.CancellationSignal;
import android.os.Handler;
import android.os.Looper;
import android.util.LruCache;
import android.util.Size;
import android.widget.ImageView;
import androidx.media3.common.MediaItem;
import androidx.media3.effect.Presentation;
import androidx.media3.exoplayer.SeekParameters;
import androidx.media3.inspector.frame.FrameExtractor;
import java.util.Collections;
import java.util.Locale;
import java.util.concurrent.TimeUnit;

import java.io.InputStream;
import java.lang.ref.WeakReference;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** At most one request in progress. Never decode a full-size frame on older TVs. */
@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
final class Covers {
    private final Context context;
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private final Handler ui = new Handler(Looper.getMainLooper());
    private final LruCache<Long, Bitmap> cache;
    private final boolean small;
    final boolean compactMotion;
    private final PosterStore posters;
    private final LocalArtwork local=new LocalArtwork();
    private volatile boolean playing;
    void inPlayback(boolean active) {playing=active;}
    private volatile CancellationSignal session = new CancellationSignal();

    Covers(Context host) {
        context = host.getApplicationContext();
        ActivityManager activity = context.getSystemService(ActivityManager.class);
        compactMotion = activity.isLowRamDevice() || activity.getMemoryClass() <= 128;
        small = compactMotion
                || Options.television(context);
        posters=new PosterStore(context,small);
        cache = new LruCache<Long, Bitmap>((small ? 5 : 12) * 1024 * 1024) {
            @Override protected int sizeOf(Long key, Bitmap value) { return value.getAllocationByteCount(); }
        };
    }

    private Bitmap read(Catalog.Video item, CancellationSignal token, boolean backdrop,
                        boolean portrait, boolean low) {
        if (item == null) return null;
        if (token.isCanceled() || playing) return null;
        int w = backdrop ? (low ? 896 : 1280) : (low ? 352 : 480);
        if(item.stream)return LocalArtwork.embedded(TorrentStream.loadCover(item.id),w);
        int h = w * 9 / 16;
        long length = item.duration;
        Bitmap fallback = null;
        MediaMetadataRetriever decoder = new MediaMetadataRetriever();
        try {
            boolean opened=false;
            if (!backdrop || portrait) {
                int max=portrait?w:low?512:768;
                Bitmap localPoster=local.poster(context,item,token,max);
                if(localPoster!=null)return localPoster;
                if(token.isCanceled()||playing)return null;
                // Read a cover embedded in a local video before an opening
                // slate returned by the system thumbnail provider.
                String source=item.uri.getAuthority();
                if("media".equals(source)||"com.android.externalstorage.documents".equals(source)
                        ||"com.android.providers.media.documents".equals(source)){
                    try {
                        decoder.setDataSource(context,item.uri);
                        opened=true;
                        Bitmap embedded=LocalArtwork.embedded(decoder.getEmbeddedPicture(),max);
                        if(embedded!=null)return embedded;
                    }catch(RuntimeException unavailable){ /* Continue with a scaled frame. */ }
                }
            }
            // A system thumbnail is often already cached. Avoid constructing a
            // second media pipeline if the card is clear enough to use as is.
            if (!backdrop && Build.VERSION.SDK_INT >= 29 && "media".equals(item.uri.getAuthority())) {
                try {
                    Bitmap frame = context.getContentResolver().loadThumbnail(item.uri, new Size(w, h), token);
                    if (item.audioOnly) return frame;
                    int score = frameScore(frame);
                    if (score >= GOOD) return frame;
                    if (score > 0) fallback = frame;
                } catch (Exception ignored) { }
            }
            if (token.isCanceled() || playing) return null;
            // A document provider may treat videos as photos. Keep the playback
            // parser for documents. MediaStore can return a scaled frame directly.
            if ((useInspector(item) && !"media".equals(item.uri.getAuthority()))
                    || (Build.VERSION.SDK_INT < 27 && low)) {
                Bitmap result = inspect(item, h, length, low, portrait, token);
                if (result == null && backdrop && !portrait && !token.isCanceled())
                    result = cache.get(item.id);
                return result;
            }
            if(!opened)decoder.setDataSource(context, item.uri);
            if (length <= 0) length = millis(decoder, MediaMetadataRetriever.METADATA_KEY_DURATION);
            if (token.isCanceled() || playing) return null;
            if (Build.VERSION.SDK_INT >= 27) {
                int[] decoded = {0};
                Bitmap frame = bestFrame(length, low, portrait, (at, timeout) -> {
                    if (token.isCanceled() || playing) return null;
                    Bitmap image = decoder.getScaledFrameAtTime(at * 1000L,
                            MediaMetadataRetriever.OPTION_CLOSEST_SYNC, w, h);
                    if (image != null) decoded[0]++;
                    return image;
                });
                // Reopening another decoder for the same blank scenes would
                // tie up the single artwork worker without improving the card.
                if (frame == null && decoded[0] > 1) return fallback;
                if (frame != null) {
                    if (!backdrop) return frame;
                    long sourceWidth = millis(decoder, MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH);
                    if (sourceWidth < 720 || frame.getWidth() >= Math.min(w, sourceWidth) * .65)
                        return frame;
                    fallback = frame;
                }
            } else if (smallSource(decoder)) {
                // Earlier versions cannot request a scaled bitmap. Never
                // retain multiple full-resolution candidates on these devices.
                long at = length > 0 ? length / 100 * (portrait ? 36 : 20) : 0;
                Bitmap frame = decoder.getFrameAtTime(at * 1000L, MediaMetadataRetriever.OPTION_CLOSEST_SYNC);
                if (frameScore(frame) > 0) return frame;
            }
        } catch (RuntimeException ignored) {
        } finally {
            try { decoder.release(); } catch (Exception ignored) { }
        }
        if (token.isCanceled() || playing) return null;
        // The provider can cap its thumbnail at 360 pixels. Keep a usable
        // small image if the playback parser cannot return a larger one.
        Bitmap result = inspect(item, h, length, low, portrait, token);
        return result != null ? result : fallback;
    }

    private static boolean useInspector(Catalog.Video item) {
        String name=item.name.toLowerCase(Locale.ROOT);
        return name.endsWith(".mp4")||name.endsWith(".m4v")||name.endsWith(".mov")||name.endsWith(".3gp");
    }

    private FrameExtractor open(Catalog.Video item, int height, boolean exact) {
        return new FrameExtractor.Builder(context, MediaItem.fromUri(item.uri))
                .setSeekParameters(exact ? SeekParameters.EXACT : SeekParameters.CLOSEST_SYNC)
                .setEffects(Collections.singletonList(Presentation.createForHeight(height))).build();
    }

    private static Bitmap request(FrameExtractor reader, long at, CancellationSignal token,
                                  long timeoutMs) throws Exception {
        if (token.isCanceled()) return null;
        java.util.concurrent.Future<FrameExtractor.Frame> task = at < 0
                ? reader.getThumbnail() : reader.getFrame(at);
        token.setOnCancelListener(() -> task.cancel(false));
        try {
            return task.get(timeoutMs, TimeUnit.MILLISECONDS).bitmap;
        } finally {
            token.setOnCancelListener(null);
            if (!task.isDone()) task.cancel(false);
        }
    }

    // Pinned scenes and timeline requests must show the requested time,
    // including a deliberately selected black or white frame.
    private Bitmap extract(Catalog.Video item, int height, long at, CancellationSignal token, boolean exact) {
        if (token.isCanceled()) return null;
        try (FrameExtractor reader = open(item, height, exact)) {
            return request(reader, at, token, 6000);
        } catch (InterruptedException ex) {
            Thread.currentThread().interrupt();
        } catch (Exception ignored) { }
        return null;
    }

    private Bitmap inspect(Catalog.Video item, int height, long length,
                           boolean low, boolean portrait, CancellationSignal token) {
        if (token.isCanceled() || playing) return null;
        try (FrameExtractor reader = open(item, height, false)) {
            return bestFrame(length, low, portrait, (at, timeout) ->
                    playing ? null : request(reader, at, token, timeout));
        } catch (Exception ignored) { return null; }
    }

    interface FrameSource {
        Bitmap get(long at, long timeoutMs) throws Exception;
    }

    // One reader per request. Extra seeks share a short time budget after
    // opening the decoder, and a clear first frame needs no second seek.
    static Bitmap bestFrame(long length, boolean low, boolean portrait, FrameSource source) {
        long started = android.os.SystemClock.elapsedRealtime();
        int[] positions = portrait ? new int[]{36, 54, 68} : new int[]{20, 43, 64};
        long[] unknown = portrait ? new long[]{40000, 90000, 15000} : new long[]{-1, 15000, 65000};
        Bitmap best = null;
        int score = 0;
        for (int index = 0; index < (low ? 2 : 3); index++) {
            long remaining = 500 - (android.os.SystemClock.elapsedRealtime() - started);
            if (index > 0 && remaining <= 0) break;
            long at = length > 0 ? length / 100 * positions[index] : unknown[index];
            try {
                Bitmap candidate = source.get(at, index == 0 ? 4000 : remaining);
                if (candidate == null) break;
                int quality = frameScore(candidate);
                if (quality > score) {
                    best = candidate;
                    score = quality;
                }
                if (score >= GOOD) break;
            } catch (InterruptedException ex) {
                Thread.currentThread().interrupt();
                break;
            } catch (Exception failed) {
                break;
            }
        }
        return best;
    }

    // Crop only symmetric near-black bars baked into the *poster*. Playback
    // and timeline frames retain the full image. Ignore dark, ambiguous scenes.
    static Bitmap trimBars(Bitmap source) {
        if(source==null || source.getHeight()<80 ||
                (Build.VERSION.SDK_INT>=26 && source.getConfig()==Bitmap.Config.HARDWARE))return source;
        int h=source.getHeight(), cap=h/4;
        int top=0,bottom=0;
        while(top<cap && darkLine(source,top))top++;
        while(bottom<cap && darkLine(source,h-1-bottom))bottom++;
        if(top>=cap||bottom>=cap||top<h/40||bottom<h/40||Math.abs(top-bottom)>h/36)return source;
        if(darkLine(source,h/3)&&darkLine(source,h/2)&&darkLine(source,h*2/3))return source;
        return Bitmap.createBitmap(source,0,top,source.getWidth(),h-top-bottom);
    }

    private static boolean darkLine(Bitmap bitmap,int y) {
        for(int x=1;x<=16;x++){
            int color=bitmap.getPixel(x*bitmap.getWidth()/17,y);
            if((color & 0x00e0e0e0)!=0)return false;
        }
        return true;
    }

    static final int GOOD = 88;

    // Same inner grid and cutoffs as the Windows thumbnail worker. Cropping
    // alone cannot catch a bright warning card or black-and-white credits.
    static int frameScore(Bitmap b) {
        if (b == null || b.getWidth() < 20 || b.getHeight() < 16) return 0;
        if (Build.VERSION.SDK_INT >= 26 && b.getConfig() == Bitmap.Config.HARDWARE) {
            // Hardware bitmaps prohibit getPixel. Bound the software copy to
            // the requested size of a provider card or scaled scene.
            if ((long)b.getWidth() * b.getHeight() > 1280L * 720) return 0;
            Bitmap sample = b.copy(Bitmap.Config.ARGB_8888, false);
            if (sample == null) return 0;
            try { return frameScore(sample); }
            finally { sample.recycle(); }
        }
        int[] light = new int[160];
        int[] bins = new int[16];
        int lit = 0, across = 0, down = 0;
        for (int i = 0; i < light.length; i++) {
            int pixel = b.getPixel(b.getWidth() * (i % 16 + 2) / 19, b.getHeight() * (i / 16 + 3) / 15);
            int v = ((pixel & 255) + 2 * ((pixel >>> 8) & 255) + ((pixel >>> 16) & 255)) / 4;
            light[i] = v;
            bins[v / 16]++;
            if (v >= 28 && v <= 228) lit++;
            if (i % 16 != 0 && Math.abs(v - light[i - 1]) >= 14) across++;
            if (i >= 16 && Math.abs(v - light[i - 16]) >= 14) down++;
        }
        int tones = 0;
        for (int count : bins) {
            if (count >= 120) return 0;
            if (count >= 3) tones++;
        }
        java.util.Arrays.sort(light);
        int span = light[143] - light[16];
        if (span < 24 || lit < 40 || tones < 3) return 0;
        int score = Math.min(100, span) / 2 + Math.min(10, tones) * 3
                + Math.min(Math.min(across, down), 64);
        // Dense dark text on pale certificates can have plenty of edges.
        if (light[80] < 42 || light[80] > 170) score /= 2;
        return score * Math.min(lit, 80) / 80;
    }

    private static long millis(MediaMetadataRetriever r,int key) {
        try { return Long.parseLong(r.extractMetadata(key)); }
        catch (NumberFormatException ignored) { return 0; }
    }

    private static boolean smallSource(MediaMetadataRetriever r) {
        long w=millis(r,MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH);
        long h=millis(r,MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT);
        return w>0 && w<=1920 && h>0 && h<=1080;
    }

    // WebView resource requests run on background workers. Bound decoding to
    // one frame at a time and never forward URIs to the application UI.
    synchronized byte[] picture(Catalog.Video item, boolean hero, long at) {
        return picture(item,hero,at,false);
    }

    byte[] picture(Catalog.Video item, boolean hero, long at, boolean portrait) {
        CancellationSignal request=session;
        boolean low=small||Options.enabled(context,"low",false);
        java.io.File poster=at<0?posters.resolve(item,hero,low,portrait):null;
        // Reusing a card must not queue behind a slow codec or document provider.
        byte[] cached=posters.get(poster);
        if(cached!=null)return cached;
        if(request.isCanceled() || playing&&(at<0||hero))return null;
        return decodePicture(item,hero,at,portrait,request,low,poster);
    }

    private synchronized byte[] decodePicture(Catalog.Video item, boolean hero, long at,
            boolean portrait, CancellationSignal request, boolean low, java.io.File poster) {
        if(request.isCanceled() || playing&&(at<0||hero))return null;
        Bitmap image;
        if (at>=0 && hero) {
            // A pinned scene is resolved only when opening this show's details.
            // Its image is never stored in the poster cache or exported.
            int h=small||Options.enabled(context,"low",false)?504:720;
            image=trimBars(extract(item,h,at,request,true));
            if(playing)return null;
        } else if (at>=0) {
            if (Build.VERSION.SDK_INT<27 || Options.enabled(context,"low",false)) return null;
            if(useInspector(item)) image=extract(item,162,at,request,false);
            else {
            MediaMetadataRetriever r=new MediaMetadataRetriever();
            try {
                r.setDataSource(context,item.uri);
                if(!smallSource(r)) return null;
                image=r.getScaledFrameAtTime(at*1000L,MediaMetadataRetriever.OPTION_CLOSEST_SYNC,288,162);
            } catch (RuntimeException ignored) {return null;}
            finally {try {r.release();} catch (Exception ignored) { }}
            }
        } else {
            // A duplicate request may have finished while this miss waited.
            byte[] hit=posters.get(poster);
            if(hit!=null)return hit;
            if(request.isCanceled()||playing)return null;
            // The embedded view caches decoded pixels itself. Keep only the
            // compressed disk entry, not a second full bitmap per visible tile.
            image=trimBars(read(item, request, hero, portrait, low));
        }
        if(image==null||request.isCanceled())return null;
        java.io.ByteArrayOutputStream bytes=new java.io.ByteArrayOutputStream();
        if (!image.compress(Bitmap.CompressFormat.JPEG,hero?90:82,bytes)) return null;
        byte[] encoded=bytes.toByteArray();
        if(request.isCanceled())return null;
        if(poster!=null){
            posters.put(poster,encoded);
            // A landscape hero may be a decoded frame. Never cache it
            // under the portrait key and overwrite real embedded art.
        }
        return encoded;
    }

    synchronized void forget(long id) {
        if(id==0) { cache.evictAll();local.clear(); }
        else { cache.remove(id);cache.remove(-id); }
        posters.remove(id);
    }

    void show(ImageView target, Catalog.Video item, boolean backdrop) {
        if (item == null) {
            target.setTag(null);
            target.setImageDrawable(null);
            target.setBackgroundColor(android.graphics.Color.BLACK);
            return;
        }
        long key = backdrop ? -item.id : item.id;
        target.setTag(key);
        Bitmap cached = cache.get(key);
        if (cached != null) { apply(target, cached); return; }
        if (!backdrop) target.setImageDrawable(null);
        CancellationSignal token = session;
        WeakReference<ImageView> view = new WeakReference<>(target);
        worker.execute(() -> {
            if (token.isCanceled() || view.get() == null) return;
            Bitmap bitmap = cache.get(key);
            if (bitmap == null) {
                bitmap = read(item, token, backdrop, false, small || Options.enabled(context,"low",false));
                bitmap=trimBars(bitmap);
            }
            if (token.isCanceled()) return;
            if (bitmap != null) cache.put(key, bitmap);
            final Bitmap result = bitmap;
            ui.post(() -> {
                ImageView image = view.get();
                if (token.isCanceled() || image == null || !Long.valueOf(key).equals(image.getTag())) return;
                if (result != null) apply(image, result);
                else if (backdrop) show(image, null, true);
            });
        });
    }

    private void apply(ImageView image, Bitmap bitmap) {
        image.animate().cancel();
        image.setScaleType(ImageView.ScaleType.CENTER_CROP);
        image.setImageBitmap(bitmap);
        image.setAlpha(0.65f);
        image.animate().alpha(1f).setDuration(240).start();
    }

    void cancel() {
        session.cancel();
        session = new CancellationSignal();
    }

    void trimMemory() {
        // Drop decoded thumbnails only. Visible views retain their own
        // references and the on-disk artwork cache stays available.
        cache.evictAll();
    }

    void suspend() {
        cancel();
        trimMemory();
    }

    void close() {
        suspend();
        worker.shutdownNow();
        ui.removeCallbacksAndMessages(null);
    }
}
