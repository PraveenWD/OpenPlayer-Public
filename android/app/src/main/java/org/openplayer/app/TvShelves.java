package org.openplayer.app;

import android.graphics.Color;
import android.graphics.drawable.GradientDrawable;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.util.List;

/** A remote navigates a fixed focus rectangle. Only visible neighbours are mounted. */
final class TvShelves extends LibraryViews {
    private final HomeScreen parent;
    private final List<Catalog.Shelf> shelves;
    private final int[] columns;
    private final int edge, poster, gap, wide, cardHeight, top;
    private int row;
    private FrameLayout deck, page;

    TvShelves(MainActivity host, Covers covers, HomeScreen parent, int shelf, int position) {
        super(host,covers);
        this.parent = parent;
        List<Catalog.Shelf> grouped = genreShelves();
        shelves = new java.util.ArrayList<>(host.library.shelves);
        if (!grouped.isEmpty()) {
            int index=0;
            while (index<shelves.size() && ("Stream".equals(shelves.get(index).title)
                    || "Continue Watching".equals(shelves.get(index).title))) index++;
            shelves.addAll(index,grouped);
        }
        columns = new int[shelves.size()];
        row = Math.min(shelves.size()-1,Math.max(0,shelf));
        columns[row] = Math.min(position,shelves.get(row).rows.size()-1);
        edge = Math.round(width*.034f);
        poster = Math.round(width*.162f);
        gap = Math.max(7,width/112);
        wide = Math.round(width*.469f);
        cardHeight = Math.min(Math.round(wide*9/16f),Math.round(height*.47f));
        top = Math.round(height*.182f);
        setBackgroundColor(BLACK);
        setFocusable(true);
        setClickable(true);
        setOnClickListener(v -> open());
        setOnLongClickListener(v -> { host.preview(selected().current); return true; });
        if (android.os.Build.VERSION.SDK_INT >= 26) setDefaultFocusHighlightEnabled(false);
        showRow(0);
    }

    private Catalog.Row selected() {
        return shelves.get(row).rows.get(columns[row]);
    }

    private void open() { parent.open(selected()); }

    private void showRow(int direction) {
        FrameLayout old = page;
        page = new FrameLayout(host);
        page.setClipChildren(false);
        addView(page,new LayoutParams(FILL,FILL));
        TextView header = heading(shelves.get(row).title,Math.max(16,height/31));
        page.addView(header,place(FILL,height/14,left,edge,top-height/14,edge,0));
        deck = new FrameLayout(host);
        page.addView(deck,place(FILL,height*69/100,left,0,top,0,0));
        showTitle(0);
        if (row+1 < shelves.size()) {
            Catalog.Shelf below = shelves.get(row+1);
            page.addView(heading(below.title,Math.max(16,height/31)),
                    place(FILL,height/14,left,edge,height*86/100,edge,0));
            for (int i=0;i<Math.min(below.rows.size(),6);i++) {
                FrameLayout thumb = card(below.rows.get(i).current,false,"Continue Watching".equals(below.title));
                page.addView(thumb,place(poster,cardHeight,left,edge+i*(poster+gap),height*94/100,0,0));
            }
        }
        if (direction != 0) {
            if (!smoothMotion()) { removeView(old); return; }
            int distance = direction * dp(height*.71f);
            page.setTranslationY(distance);
            page.animate().translationY(0).setDuration(motionMs(630)).setInterpolator(EASE).start();
            old.animate().translationY(-distance).alpha(0).setDuration(motionMs(420)).setInterpolator(EASE)
                    .withEndAction(()->removeView(old)).start();
        }
    }

    private void showTitle(int direction) {
        boolean watching = "Continue Watching".equals(shelves.get(row).title);
        List<Catalog.Row> movies = shelves.get(row).rows;
        int index = columns[row];
        Catalog.Row chosen = selected();
        Catalog.Video video = chosen.current;
        parent.remember(row,index);
        setContentDescription(chosen.current.label()+", "+shelves.get(row).title);
        FrameLayout previous = deck.getChildCount()==0 ? null : (FrameLayout)deck.getChildAt(deck.getChildCount()-1);
        FrameLayout layer = new FrameLayout(host);
        deck.addView(layer,new LayoutParams(FILL,FILL));
        for (int n=-1;n<=3;n++) {
            int j=index+n;
            if (j < 0 || j>=movies.size() || n==0) continue;
            Catalog.Row other = movies.get(j);
            int x = n<0 ? edge-gap-poster : edge+wide+gap+(n-1)*(poster+gap);
            FrameLayout thumb = card(other.current,false,watching);
            thumb.setOnClickListener(v -> {
                columns[row]=j;
                showTitle(j>index ? 1 : -1);
            });
            thumb.setFocusable(false);
            layer.addView(thumb,place(poster,cardHeight,left,x,2,0,0));
            if (direction != 0 && smoothMotion()) {
                thumb.setTranslationX(direction*dp(poster+gap));
                thumb.animate().translationX(0).setDuration(motionMs(465)).setInterpolator(EASE).start();
            }
        }
        FrameLayout active = new FrameLayout(host);
        active.setBackground(rounded(CARD,corners(16),0,0));
        active.setClipToOutline(true);
        artwork(active,video,true);
        shade(active,GradientDrawable.Orientation.BOTTOM_TOP,0xe2000000,0x46000000,0,0);
        TextView title = title(video.title,Math.max(22,Math.min(cardHeight/6,wide*3/Math.max(1,video.title.length()))),false);
        active.addView(title,place(FILL,WRAP,base,20,0,16,cardHeight/10));
        if (watching) timeline(active,video,15,9);
        active.setForeground(rounded(Color.TRANSPARENT,corners(16),WHITE,2));
        layer.addView(active,place(wide,cardHeight,left,edge,2,0,0));
        LinearLayout details = stack(false);
        layer.addView(details,place(wide,WRAP,left,edge+6,cardHeight+9,0,0));
        String local = summary(chosen,video);
        TextView line = label(local,Math.max(13,height/44),WHITE,true);
        put(details,line,FILL,WRAP,0,0);
        TextView description = label("",Math.max(13,height/40),SECONDARY,false);
        description.setMaxLines(3);
        description.setLineSpacing(dp(1),1.04f);
        put(details,description,FILL,WRAP,5,0);
        host.facts.show(layer,video,data -> {
            String rating = data==null ? "" : data.optString("rating","");
            String plot = data==null ? "" : data.optString("description","");
            String cast = data==null ? "" : data.optString("cast","");
            line.setText(rating.isEmpty() ? local : local+"    •    IMDb "+rating);
            description.setText(plot.isEmpty() ? (cast.isEmpty() ? "" : "Starring  "+cast) : plot);
        });
        if (previous != null) {
            previous.animate().cancel();
            FrameLayout currentDeck = deck;
            if (!smoothMotion()) { currentDeck.removeView(previous); return; }
            previous.animate().alpha(0).setDuration(motionMs(235)).withEndAction(()->currentDeck.removeView(previous)).start();
            layer.setAlpha(.42f);
            layer.animate().alpha(1).setDuration(motionMs(365)).setInterpolator(EASE).start();
            details.setTranslationY(dp(14));
            details.setAlpha(.1f);
            details.animate().alpha(1).translationY(0).setDuration(motionMs(490)).setInterpolator(EASE).start();
        }
    }

    @Override public boolean onKeyDown(int code, KeyEvent event) {
        switch (code) {
            case KeyEvent.KEYCODE_DPAD_LEFT:
            case KeyEvent.KEYCODE_DPAD_RIGHT: {
                int delta = code==KeyEvent.KEYCODE_DPAD_LEFT ? -1 : 1;
                int next = columns[row]+delta;
                if (next>=0 && next<shelves.get(row).rows.size()) {
                    columns[row]=next;
                    showTitle(delta);
                }
                return true;
            }
            case KeyEvent.KEYCODE_DPAD_DOWN:
                if (row+1<shelves.size()) { row++; showRow(1); }
                return true;
            case KeyEvent.KEYCODE_DPAD_UP:
                if (row==0) parent.exitShelves();
                else { row--; showRow(-1); }
                return true;
            case KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE:
            case KeyEvent.KEYCODE_MEDIA_PLAY:
                host.play(selected().current);
                return true;
            default: return super.onKeyDown(code,event);
        }
    }
}
