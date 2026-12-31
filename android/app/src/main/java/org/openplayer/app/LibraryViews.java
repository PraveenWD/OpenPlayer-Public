package org.openplayer.app;

import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.view.Gravity;
import android.view.View;
import android.widget.FrameLayout;
import android.widget.HorizontalScrollView;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.TreeMap;

/** Shared title, thumbnail and progress treatments for touch and D-pad browsing. */
abstract class LibraryViews extends Design {
    final Covers covers;
    final int left = Gravity.START | Gravity.TOP;
    final int base = Gravity.START | Gravity.BOTTOM;

    LibraryViews(MainActivity host, Covers covers) {
        super(host);
        this.covers = covers;
    }

    static boolean inProgress(Catalog.Video item) {
        return !item.finished && item.duration > 0 && item.position > 0;
    }

    /** The first matched episode fixes a show's genre even when playback moves on.
     * Only read the local snapshot. Never request metadata to build these rows. */
    final List<Catalog.Shelf> genreShelves() {
        Catalog.Library library = host.library;
        if (library.matches==null || library.matches.length()==0
                || !Options.enabled(host,"online",false) || !Options.enabled(host,"genreRows",true))
            return Collections.emptyList();
        Map<Long,String> matches = new HashMap<>();
        Map<String,String> labels = new HashMap<>();
        for (int i=0;i<library.matches.length();i++) {
            org.json.JSONObject record = library.matches.optJSONObject(i);
            if (record==null) continue;
            String imdb = record.optString("imdb","");
            if (!MovieFacts.validId(imdb)) continue;
            matches.put(record.optLong("id"),imdb);
            String names = record.optString("genres","");
            if (!names.isEmpty()) {
                String genre = names.split("[,|;/]",2)[0].trim();
                if (!genre.isEmpty() && genre.length()<=40 && !"Local".equalsIgnoreCase(genre))
                    labels.putIfAbsent(imdb,genre);
            }
        }
        if (labels.isEmpty()) return Collections.emptyList();
        Map<String,List<Catalog.Row>> genres = new TreeMap<>(String.CASE_INSENSITIVE_ORDER);
        List<Catalog.Row> local = new ArrayList<>();
        for (Catalog.Row row:library.rows) {
            String genre = null;
            if (!row.current.audioOnly) for (Catalog.Video video:row.entries) {
                String id = video.metadataId!=null ? video.metadataId : matches.get(video.id);
                genre = labels.get(id);
                if (genre!=null) break;
            }
            if (genre!=null) genres.computeIfAbsent(genre,k->new ArrayList<>()).add(row);
            else if (!row.current.stream) local.add(row);
        }
        if (genres.isEmpty()) return Collections.emptyList();
        List<Catalog.Shelf> result = new ArrayList<>();
        for (Map.Entry<String,List<Catalog.Row>> group:genres.entrySet())
            result.add(new Catalog.Shelf(group.getKey(),group.getValue()));
        if (!local.isEmpty()) result.add(new Catalog.Shelf("Local",local));
        return result;
    }

    static String length(long millis) {
        long minutes = Math.max(1, (millis+59_999)/60_000);
        if (minutes < 60) return minutes + " min";
        return minutes/60 + "h" + (minutes%60 == 0 ? "" : " " + minutes%60 + "m");
    }

    static String summary(Catalog.Row row, Catalog.Video video) {
        if (video.episode < 0) return video.duration > 0 ? "Movie    •    " + length(video.duration) : video.meta();
        int n = row.entries.size();
        return "S" + video.season + "  E" + video.episode + "    •    " + n + (n == 1 ? " episode" : " episodes")
                + (video.duration > 0 ? "    •    " + length(video.duration) : "");
    }

    final HorizontalScrollView horizontal(LinearLayout list) {
        HorizontalScrollView scroll = new HorizontalScrollView(host);
        scroll.setHorizontalScrollBarEnabled(false);
        scroll.setClipToPadding(false);
        scroll.setClipChildren(false);
        scroll.setOverScrollMode(OVER_SCROLL_NEVER);
        scroll.setFocusable(false);
        scroll.addView(list);
        return scroll;
    }

    final TextView heading(String value, int sp) {
        TextView name = label(value, sp, PAPER, true);
        name.setTypeface(Typeface.create("sans-serif", Typeface.BOLD));
        name.setLetterSpacing(-.025f);
        return name;
    }

    final TextView title(String value, int sp, boolean center) {
        TextView name = heading(value.toUpperCase(Locale.ROOT),sp);
        name.setGravity((center ? Gravity.CENTER_HORIZONTAL : Gravity.START) | Gravity.CENTER_VERTICAL);
        name.setTypeface(Typeface.create("sans-serif-black", Typeface.NORMAL));
        name.setMaxLines(2);
        name.setShadowLayer(dp(8), 0, dp(1), 0x96000000);
        name.setLineSpacing(0,.94f);
        return name;
    }

    final TextView action(String text, String icon, int bg, int color, int radius, Runnable click) {
        TextView result = heading((icon.isEmpty() ? "" : icon+"  ") + text, compact ? 15 : 17);
        result.setGravity(Gravity.CENTER);
        result.setPadding(dp(compact ? 9 : 16), 0, dp(compact ? 9 : 16), 0);
        result.setTextColor(color);
        result.setContentDescription(text);
        interactive(result, click, corners(radius), bg, 1.04f);
        return result;
    }

    final ImageView artwork(FrameLayout frame, Catalog.Video video, boolean large) {
        return artwork(frame,video,large,false);
    }

    private static final class PosterFrame extends FrameLayout {
        ImageView missing;
        TextView title,badge;
        boolean decoded,wide;
        PosterFrame(MainActivity host){super(host);}
        ImageView layer(){
            return new ImageView(getContext()){
                @Override public void setImageDrawable(android.graphics.drawable.Drawable drawable){
                    super.setImageDrawable(drawable);
                    if(drawable==null)return;
                    decoded=true;
                    if(missing!=null)missing.setVisibility(GONE);
                    if(title!=null)title.setAllCaps(false);
                    if(badge!=null)badge.setBackgroundColor(0xc0090909);
                }
            };
        }
    }

    private void missingPoster(PosterFrame frame){
        if(frame.decoded)return;
        frame.missing = new ImageView(host){
            @Override protected void onSizeChanged(int w, int h, int oldW, int oldH){
                super.onSizeChanged(w,h,oldW,oldH);
                // The glyph occupies 55% of the square launcher mask.
                int side=Math.min(Math.round(w*.745f),Math.round(h*.53f));
                int left=(w-side)/2, top=Math.round(h*(frame.wide?.31f:.465f))-side/2;
                setPadding(left,top,w-side-left,h-side-top);
            }
        };
        frame.missing.setImageResource(R.drawable.brand_mono);
        frame.missing.setColorFilter(Color.BLACK);
        frame.missing.setBackgroundColor(0xffff7900);
        frame.missing.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        frame.addView(frame.missing,new FrameLayout.LayoutParams(FILL,FILL));
    }

    private ImageView artwork(FrameLayout frame,Catalog.Video video,boolean large,boolean episode){
        ImageView image = frame instanceof PosterFrame ? ((PosterFrame)frame).layer() : new ImageView(host);
        image.setScaleType(ImageView.ScaleType.CENTER_CROP);
        image.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        if (video != null && !large && !(frame instanceof PosterFrame)) {
            // The real artwork sits above this layer and replaces it on decode.
            ImageView fallback = new ImageView(host) {
                @Override protected void onSizeChanged(int w, int h, int oldW, int oldH) {
                    super.onSizeChanged(w,h,oldW,oldH);
                    int side = Math.round(Math.min(w,h)*.35f);
                    int left = (w-side)/2;
                    int top = Math.max(0,(h-side)/2-h/10);
                    setPadding(left,top,w-side-left,h-side-top);
                }
            };
            fallback.setImageResource(R.drawable.brand);
            fallback.setScaleType(ImageView.ScaleType.FIT_CENTER);
            fallback.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
            frame.addView(fallback,new FrameLayout.LayoutParams(FILL,FILL));
        }
        frame.addView(image, new FrameLayout.LayoutParams(FILL, FILL));
        if (video == null) image.setBackgroundColor(BLACK);
        else covers.show(image, video, large);
        // The compatibility layout keeps the local frame underneath. Episode
        // thumbnails always use the scene from that episode.
        if(!episode&&host.frontend==null&&MovieFacts.eligible(video)&&Options.enabled(host,"online",false)){
            ImageView matched=frame instanceof PosterFrame ? ((PosterFrame)frame).layer() : new ImageView(host);
            matched.setScaleType(ImageView.ScaleType.CENTER_CROP);
            matched.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
            frame.addView(matched,new FrameLayout.LayoutParams(FILL,FILL));
            host.facts.watch(host,matched,video,large&&!tall);
        }
        return image;
    }

    final void timeline(FrameLayout frame, Catalog.Video item, int margin, int bottom) {
        if (!inProgress(item)) return;
        LinearLayout line = stack(true);
        float watched = Math.max(.01f, Math.min(.99f, (float)item.position / item.duration));
        View filled = new View(host);
        filled.setBackgroundColor(Color.WHITE);
        line.setBackgroundColor(TRACK);
        put(line, filled, 0,FILL,0,watched);
        line.setWeightSum(1);
        frame.addView(line,place(FILL,3,base,margin,0,margin,bottom));
    }

    final FrameLayout recommendation(Catalog.Video item,Runnable info,Runnable watch) {
        PosterFrame frame = new PosterFrame(host);
        frame.wide = true;
        frame.setClipToOutline(true);
        frame.setBackground(rounded(BLACK,corners(14),0,0));
        artwork(frame,item,false);
        missingPoster(frame);
        shade(frame,GradientDrawable.Orientation.BOTTOM_TOP,0xff000000,0xbf000000,0x09000000,0);
        frame.title = heading(item.title,compact ? 13 : 15);
        frame.title.setGravity(Gravity.CENTER);
        frame.title.setMaxLines(1);
        frame.addView(frame.title,place(FILL,23,base,5,0,5,62));
        frame.setOnClickListener(v->info.run());
        frame.setFocusable(false);
        LinearLayout actions=stack(true);
        for(int i=0;i<2;i++){
            String label=i==0?"Info":"Watch";
            LinearLayout target=stack(false);
            target.setGravity(Gravity.CENTER);
            target.setContentDescription(label+" · "+item.title);
            interactive(target,i==0?info:watch,12,Color.TRANSPARENT,1.04f);
            Glyph icon=new Glyph(host,i==0?"info":"play");
            icon.setBackground(rounded(0x49ffffff,18,0,0));
            put(target,icon,34,34,0,0);
            TextView caption=label(label,11,WHITE,true);
            caption.setGravity(Gravity.CENTER);
            put(target,caption,FILL,17,2,0);
            put(actions,target,58,57,i*8,0);
        }
        frame.addView(actions,place(WRAP,WRAP,Gravity.CENTER_HORIZONTAL|Gravity.BOTTOM,0,0,0,4));
        return frame;
    }

    final FrameLayout card(Catalog.Video item, boolean episode, boolean watching) {
        PosterFrame poster = episode ? null : new PosterFrame(host);
        FrameLayout frame = episode ? new FrameLayout(host) : poster;
        frame.setBackground(rounded(BLACK, corners(episode ? 8 : tall ? 15 : 18), 0, 0));
        frame.setClipToOutline(true);
        artwork(frame,item,false,episode);
        shade(frame, GradientDrawable.Orientation.BOTTOM_TOP, 0xee06060a,0x32000000,0x00000000);
        boolean recent = watching && inProgress(item);
        if (episode) {
            Glyph play = new Glyph(host, "play");
            play.setBackground(rounded(0x7f000000,24,0xccffffff,1));
            frame.addView(play,place(26,26,base,8,0,0,9));
            String t = item.duration > 0 ? Catalog.formatTime(item.duration) : "";
            if (!t.isEmpty()) frame.addView(label(t,12,WHITE,true),
                    place(WRAP,22,Gravity.END|Gravity.BOTTOM,0,0,9,8));
        } else {
            missingPoster(poster);
            poster.title=heading(item.title,compact ? 14 : 16);
            poster.title.setGravity(Gravity.CENTER);
            poster.title.setMaxLines(2);
            poster.title.setAllCaps(!poster.decoded);
            frame.addView(poster.title,place(FILL,WRAP,base,7,0,7,recent ? 30 : 19));
            if (recent) {
                String stamp = (item.episode < 0 ? "" : "S"+item.season+" E"+item.episode+"   ·   ")
                        + Catalog.formatTime(item.position)+" / "+Catalog.formatTime(item.duration);
                TextView time=label(stamp,11,WHITE,false);
                time.setGravity(Gravity.CENTER);
                frame.addView(time,place(FILL,18,base,6,0,6,10));
            }
        }
        if (item.stream && !episode) {
            TextView badge = label("Stream", 11, WHITE, true);
            poster.badge=badge;
            badge.setBackground(rounded(poster.decoded ? 0xdd090909 : Color.TRANSPARENT,5,WHITE,.9f));
            badge.setPadding(dp(6), 0, dp(6), 0);
            frame.addView(badge, place(WRAP, 22, left, 7, 7, 0, 0));
        }
        if (recent) timeline(frame, item, 12, 8);
        frame.setContentDescription(item.label()+(recent ? ", "+Catalog.formatTime(item.position)
                +" of "+Catalog.formatTime(item.duration) : ""));
        return frame;
    }

    final void linkCard(FrameLayout frame, Catalog.Video item, Runnable click) {
        frame.setFocusable(true);
        if (android.os.Build.VERSION.SDK_INT >= 26) frame.setDefaultFocusHighlightEnabled(false);
        frame.setOnClickListener(v -> { pressFeedback(v); click.run(); });
        frame.setOnLongClickListener(v -> { host.preview(item); return true; });
        frame.setOnFocusChangeListener((v, focus) -> {
            int radius = corners(frame instanceof PosterFrame ? (tall ? 15 : 18) : 8);
            frame.setForeground(focus ? rounded(Color.TRANSPARENT,radius,WHITE,2.5f) : null);
            focusFeedback(v,focus,1.04f);
            v.setTranslationZ(focus ? dp(4) : 0);
        });
    }
}
