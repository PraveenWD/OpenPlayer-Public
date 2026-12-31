package org.openplayer.app;

import android.graphics.Color;
import android.graphics.drawable.GradientDrawable;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.widget.FrameLayout;
import android.widget.HorizontalScrollView;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONObject;

import java.util.ArrayList;
import java.util.List;

/** A full sheet on a phone and a focusable backdrop with an episode rail on TV. */
final class Details extends LibraryViews {
    private final Catalog.Row row;
    private final Catalog.Video item;
    private final HomeScreen parent;
    private final List<Integer> seasons = new ArrayList<>();
    private final List<Catalog.Video> selection = new ArrayList<>();
    private int season, offset;
    private final int pageSize = 10;
    private TextView seasonMenu;
    private HorizontalScrollView seasonRail;
    private final List<TextView> tabs = new ArrayList<>();
    private final List<EpisodeLabel> labels = new ArrayList<>();
    private final java.util.Map<Long,JSONObject> episodeInfo = new java.util.HashMap<>();
    private LinearLayout episodes, facts, suggestions, lowerPanel;
    private TextView recommendationTitle, toggle;
    private final List<Catalog.Row> films = new ArrayList<>(), shows = new ArrayList<>();
    private boolean expanded;
    private int panelMode=-1;
    private FrameLayout heroArt;
    private ImageView placeholder;
    private HorizontalScrollView rail;
    private ScrollView scroll;
    private int margin;
    private boolean dismissing, dragging, canDrag;
    private float x,y;

    Details(MainActivity host, Covers covers, HomeScreen home, Catalog.Row show, Catalog.Video video, int activeSeason) {
        super(host,covers);
        row = show;
        item = video;
        parent = home;
        setBackgroundColor(NIGHT);
        setClickable(true);
        for (Catalog.Video episode : row.entries) {
            if (episode.episode >= 0 && !seasons.contains(episode.season)) seasons.add(episode.season);
        }
        season = seasons.contains(activeSeason) ? activeSeason : item.season;
        margin = tall ? 14 : Math.max(65,width/10);
        if (tall) portrait();
        else landscape();
        if (episodes != null) select(season,false);
        host.facts.showCredits(this,item,this::metadata);
    }

    void present() {
        if (!smoothMotion()) return;
        setAlpha(tall ? .83f : 0f);
        setTranslationY(tall ? dp(height*.56f) : dp(13));
        animate().alpha(1).translationY(0).setDuration(motionMs(tall ? 325 : 240))
                .setInterpolator(EASE).withEndAction(() -> {
                    // A quick Share tap can lay out the dialog in a separate
                    // window while this title is still sliding into place.
                    if (host.prompt != null && host.prompt.shareMenu) host.prompt.requestLayout();
                }).start();
    }

    void dismiss() {
        if (dismissing) return;
        if (expanded) { toggle.requestFocus(); toggleRecommendations(); return; }
        dismissing = true;
        animate().cancel();
        if (!smoothMotion()) {
            if (getParent()==parent) parent.returnToBrowse();
            return;
        }
        animate().alpha(tall ? .55f : 0).translationY(tall ? dp(height) : dp(14))
                .setInterpolator(EASE).setDuration(motionMs(tall ? 205 : 150)).withEndAction(() -> {
                    if (getParent() == parent) parent.returnToBrowse();
                }).start();
    }

    @Override public boolean dispatchTouchEvent(MotionEvent event) {
        if (!tall || dismissing) return !dismissing && super.dispatchTouchEvent(event);
        int mode = event.getActionMasked();
        if (mode == MotionEvent.ACTION_DOWN) {
            x = event.getRawX();
            y = event.getRawY();
            canDrag = scroll.getScrollY()==0 && y < dp(height*.64f);
        } else if (mode == MotionEvent.ACTION_MOVE && canDrag) {
            float dy = event.getRawY()-y, dx = Math.abs(event.getRawX()-x);
            if (!dragging && (dy < -dp(12) || dx > dp(25))) canDrag = false;
            if (!dragging && canDrag && dy > dp(14) && dy > dx) {
                dragging = true;
                MotionEvent cancel = MotionEvent.obtain(event);
                cancel.setAction(MotionEvent.ACTION_CANCEL);
                super.dispatchTouchEvent(cancel);
                cancel.recycle();
                animate().cancel();
            }
            if (dragging) {
                if (smoothMotion()) setTranslationY(Math.max(0,dy));
                return true;
            }
        } else if (mode == MotionEvent.ACTION_CANCEL || mode == MotionEvent.ACTION_UP) {
            canDrag = false;
            if (dragging) {
                dragging = false;
                if (mode == MotionEvent.ACTION_UP && event.getRawY()-y>dp(83)) dismiss();
                else if (smoothMotion()) animate().translationY(0).setDuration(motionMs(200)).setInterpolator(EASE).start();
                else setTranslationY(0);
                return true;
            }
        }
        return super.dispatchTouchEvent(event);
    }

    private LinearLayout buttons() {
        LinearLayout actions = stack(true);
        TextView play = action(item.action(),"▶︎",WHITE,NIGHT,26,() -> host.play(item));
        play.setMinWidth(dp(96));
        put(actions,play,WRAP,FILL,0,0);
        if (tall) {
            put(actions,new View(host),0,1,0,1);
            Glyph share=glyph("share","Share",parent::sharingMenu);
            share.setBackground(rounded(0xff212121,22,0,0));
            put(actions,share,44,44,10,0);
        }
        if (!isInTouchMode()) play.post(play::requestFocus);
        return actions;
    }

    private void more() {
        int count = row.entries.size();
        String[] options = new String[]{ "Play from beginning",
                count>1 ? "Remove episode from library" : "Remove from library" };
        AppPrompt.choose(host, item.label(), options, -1, at -> {
            if (at == 0) host.restart(item);
            if (at == 1) AppPrompt.confirm(host, "Remove from library?",
                    "The video file will stay on your device.", "Remove", "Cancel", true, () -> host.forget(item));
        }, null);
    }

    private LinearLayout section(String text) {
        LinearLayout line = stack(true);
        View accent = new View(host);
        accent.setBackgroundColor(RED);
        put(line,accent,2,20,0,0);
        put(line,heading(text,19),0,FILL,10,1);
        return line;
    }

    private void portrait() {
        scroll = new ScrollView(host);
        scroll.setVerticalScrollBarEnabled(false);
        scroll.setOverScrollMode(OVER_SCROLL_NEVER);
        scroll.setClipToPadding(false);
        addView(scroll);
        LinearLayout page = stack(false);
        scroll.addView(page);
        LinearLayout body = stack(false);
        put(page,body,FILL,WRAP,0,0);
        FrameLayout hero = new FrameLayout(host);
        heroArt = hero;
        int heroHeight = Math.min(690,Math.min(Math.max(300,height*54/100),width*115/100));
        put(body,hero,FILL,heroHeight,0,0);
        artwork(hero,item,true);
        shade(hero, GradientDrawable.Orientation.BOTTOM_TOP, NIGHT,0xc4101012,0x35000000,0x00000000,0x48000000);
        placeholder=new ImageView(host);
        placeholder.setImageResource(R.drawable.brand);
        placeholder.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        int side=Math.max(36,Math.min(106,Math.min(width/4,(heroHeight-185)/2)));
        LinearLayout text = stack(false);
        text.setGravity(Gravity.CENTER_HORIZONTAL);
        hero.addView(text,place(FILL,WRAP,base,margin,0,margin,16));
        put(text,placeholder,side,side,0,0);
        TextView title = title(item.title, item.title.length()>17 ? 34 : Math.min(53,width/8),true);
        title.setText(item.title);
        put(text,title,FILL,WRAP,0,0);
        TextView line = label(summary(row,item),13,SECONDARY,true);
        line.setGravity(Gravity.CENTER);
        put(text,line,FILL,24,10,0);
        LinearLayout below = stack(false);
        below.setPadding(dp(margin),0,dp(margin),dp(5));
        put(body,below,FILL,WRAP,5,0);
        put(below,buttons(),FILL,44,0,0);
        facts = stack(false);
        facts.setVisibility(GONE);
        if (!seasons.isEmpty()) {
            LinearLayout titleBar = section("Episodes");
            seasonMenu = button("",false,this::chooseSeason);
            put(titleBar,seasonMenu,WRAP,41,5,0);
            put(below,titleBar,FILL,49,12,0);
            addSeasons(below);
            episodes = stack(true);
            rail = horizontal(episodes);
            put(below,rail,FILL,WRAP,9,0);
        }
        addSuggestions(page,body,scroll);
        View pull = new View(host);
        pull.setBackground(rounded(0xb4ffffff,4,0,0));
        hero.addView(pull,place(52,5,Gravity.CENTER_HORIZONTAL|Gravity.TOP,0,11,0,0));
        Glyph close = glyph("close","Close details",this::dismiss);
        close.setBackground(rounded(0x8f080809,29,0,0));
        hero.addView(close,place(43,43,left,margin,28,0,0));
        Glyph more = glyph("more","More options",this::more);
        more.setBackground(rounded(0x8f080809,29,0,0));
        hero.addView(more,place(43,43,Gravity.END|Gravity.TOP,0,28,margin,0));
        Glyph cast=glyph("cast","Cast",()->host.server.castTitle(item));
        cast.setBackground(rounded(0x8f080809,29,0,0));
        hero.addView(cast,place(43,43,Gravity.END|Gravity.TOP,0,28,margin+51,0));
    }

    private void landscape() {
        heroArt = this;
        artwork(this,item,true);
        shade(this, GradientDrawable.Orientation.LEFT_RIGHT,NIGHT,0xdd100f18,0x58131319,0x16000000);
        shade(this, GradientDrawable.Orientation.BOTTOM_TOP,NIGHT,0x8007070a,0x00000000,0x13000000);
        placeholder=new ImageView(host);
        placeholder.setImageResource(R.drawable.brand);
        placeholder.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        int mark=Math.min(width/8,height/5);
        addView(placeholder,place(mark,mark,left,width*70/100-mark/2,height*47/100-mark/2,0,0));
        int icon = compact ? 39 : 51;
        int edge = Math.max(9,(margin-icon)/2);
        addView(glyph("back","Back",this::dismiss),place(icon,icon,left,edge,tv ? 22 : 10,0,0));
        LinearLayout icons = stack(false);
        put(icons,glyph("search","Search",() -> parent.change(HomeScreen.SEARCH)),icon,icon,0,0);
        put(icons,glyph("home","Home",() -> parent.change(HomeScreen.HOME)),icon,icon,compact ? 5 : 14,0);
        put(icons,glyph("share","Share",parent::sharingMenu),icon,icon,compact ? 5 : 14,0);
        addView(icons,place(WRAP,WRAP,left,edge,Math.round(height*.21f),0,0));

        int cardH = episodeWidth()*9/16;
        int bottom = tv ? 22 : 12;
        int shelfHeight = seasons.isEmpty() ? bottom : cardH+(height < 500 ? 80 : 156)+bottom;
        int top = tv ? 51 : compact ? 14 : 45;
        int copy = Math.min(width-margin-14,Math.max(350,Math.min(width*54/100,775)));
        scroll = new ScrollView(host);
        scroll.setVerticalScrollBarEnabled(false);
        scroll.setClipToPadding(false);
        scroll.setFillViewport(true);
        scroll.setFocusable(false);
        scroll.setPadding(dp(5),0,dp(5),0);
        LinearLayout page = stack(false);
        scroll.addView(page);
        LinearLayout text = stack(false);
        text.setGravity(Gravity.CENTER_VERTICAL);
        text.setPadding(0,dp(6),0,dp(6));
        put(page,text,FILL,WRAP,0,0);
        addView(scroll,place(copy,FILL,left,margin-5,top,0,shelfHeight));
        int space = height-top-shelfHeight;
        int sp = Math.max(28,Math.min(space/4,Math.min(94,width/13)));
        if (item.title.length()>14) sp = Math.max(26,sp*3/4);
        TextView title = title(item.title,sp,false);
        title.setText(item.title);
        if (space<200) title.setMaxLines(1);
        put(text,title,FILL,WRAP,0,0);
        TextView line = label(summary(row,item),compact ? 13 : 16,SECONDARY,true);
        put(text,line,FILL,compact ? 21 : 28,compact ? 4 : 12,0);
        facts = stack(false);
        facts.setVisibility(GONE);
        put(text,buttons(),FILL,compact ? 40 : 48,compact ? 9 : 16,0);
        addSuggestions(page,text,scroll);
        LinearLayout controls = stack(true);
        if (!seasons.isEmpty()) {
            seasonMenu = button("",false,this::chooseSeason);
            put(controls,seasonMenu,WRAP,compact ? 36 : 42,0,0);
            LinearLayout shelf = stack(false);
            shelf.setPadding(dp(margin),0,dp(5),0);
            addSeasons(shelf);
            episodes = stack(true);
            rail = horizontal(episodes);
            put(shelf,rail,FILL,WRAP,1,0);
            addView(shelf,place(FILL,shelfHeight-bottom,base,0,0,0,bottom));
        }
        put(controls,glyph("cast","Cast",()->host.server.castTitle(item)),icon,icon,5,0);
        put(controls,glyph("more","More options",this::more),icon,icon,10,0);
        put(controls,glyph("settings","Settings",host::settings),icon,icon,5,0);
        addView(controls,place(WRAP,icon,Gravity.END|Gravity.TOP,0,tv ? 18 : 8,gutter,0));
    }

    private void addSuggestions(LinearLayout target,LinearLayout first,ScrollView viewport) {
        // Keep the title and its controls together. Do not reserve a second
        // viewport of blank space when a film has no poster or credits.
        if (!item.audioOnly) {
            for (Catalog.Row other : host.library.rows) {
                Catalog.Video video = other.current;
                if (other == row || video.id == item.id || video.stream || video.audioOnly ||
                        (item.metadataId != null && !item.metadataId.isEmpty() && item.metadataId.equals(video.metadataId))) continue;
                List<Catalog.Row> group = video.episode < 0 ? films : shows;
                if (group.size() < 12) group.add(other);
                if (films.size() == 12 && shows.size() == 12) break;
            }
        }
        boolean available=!films.isEmpty()||!shows.isEmpty();
        if (!tall) {
            first.setGravity(Gravity.BOTTOM);
            viewport.addOnLayoutChangeListener((v,l,t,r,b,ol,ot,or,ob)->{
                int required=seasons.isEmpty() ? Math.round((b-t)*.69f) : b-t;
                if (first.getMinimumHeight()!=required) first.setMinimumHeight(required);
            });
        }
        LinearLayout footer=stack(false);
        int edge=tall?dp(margin):0;
        footer.setPadding(edge,0,edge,dp(tall?28:12));
        put(target,footer,FILL,WRAP,5,0);
        LinearLayout header=stack(true);
        header.setGravity(Gravity.CENTER_VERTICAL);
        recommendationTitle=heading("",compact?19:23);
        put(header,recommendationTitle,0,WRAP,0,1);
        toggle=label("More",14,SECONDARY,true);
        toggle.setGravity(Gravity.CENTER);
        interactive(toggle,this::toggleRecommendations,20,Color.TRANSPARENT,1.03f);
        toggle.setVisibility(GONE);
        put(header,toggle,75,44,0,0);
        put(footer,header,FILL,WRAP,0,0);
        lowerPanel=stack(false);
        put(footer,lowerPanel,FILL,WRAP,3,0);
        put(lowerPanel,facts,FILL,WRAP,0,0);
        if (available) {
            suggestions=stack(false);
            put(lowerPanel,suggestions,FILL,WRAP,0,0);
        }
        updatePanel();
    }

    private boolean hasArtwork() {
        for (int i=0;i<heroArt.getChildCount();i++) {
            View child=heroArt.getChildAt(i);
            if (child!=placeholder && child instanceof ImageView && ((ImageView)child).getDrawable()!=null) return true;
        }
        return false;
    }

    private void toggleRecommendations(){
        lowerPanel.animate().cancel();
        Runnable swap=()->{
            expanded=!expanded;
            updatePanel();
            if (!smoothMotion()) { lowerPanel.setAlpha(1); lowerPanel.setTranslationY(0); return; }
            lowerPanel.setTranslationY(dp(14));
            lowerPanel.animate().alpha(1).translationY(0).setInterpolator(EASE).setDuration(motionMs(260)).start();
        };
        if (!smoothMotion()||lowerPanel.getHeight()==0) swap.run();
        else lowerPanel.animate().alpha(0).translationY(-dp(8)).setDuration(motionMs(140))
                .setInterpolator(EASE).withEndAction(swap).start();
    }

    private void updatePanel(){
        boolean credits=facts.getChildCount()>0;
        boolean art=hasArtwork();
        boolean automatic=suggestions!=null&&!credits&&!art;
        if (placeholder!=null) placeholder.setVisibility(credits||art||!seasons.isEmpty()?GONE:VISIBLE);
        if (automatic) expanded=false;
        boolean picks=automatic||expanded;
        int mode=automatic?0:expanded?1:credits?2:3;
        facts.setVisibility(credits&&!picks?VISIBLE:GONE);
        if (panelMode==mode) return;
        panelMode=mode;
        recommendationTitle.setText(picks?"Recommend":credits?"More Details":"");
        recommendationTitle.setVisibility(picks||credits?VISIBLE:INVISIBLE);
        toggle.setText(expanded?"Details":"More");
        toggle.setVisibility(suggestions==null||automatic?GONE:VISIBLE);
        if (suggestions==null) return;
        suggestions.setVisibility(picks?VISIBLE:GONE);
        if (!picks) return;
        suggestions.removeAllViews();
        if (automatic) {
            addShelf("Movies",films);
            addShelf("Series",shows);
        } else {
            LinearLayout categories=stack(true);
            LinearLayout strip=stack(true);
            strip.setPadding(dp(3),dp(7),dp(3),dp(7));
            HorizontalScrollView rail=horizontal(strip);
            for (int i=0;i<2;i++) {
                List<Catalog.Row> group=i==0?films:shows;
                if (group.isEmpty()) continue;
                TextView tab=heading(i==0?"Movies":"Series",15);
                tab.setGravity(Gravity.CENTER);
                Runnable choose=()->{
                    for (int n=0;n<categories.getChildCount();n++) {
                        View option=categories.getChildAt(n);
                        option.setAlpha(option==tab?1:.62f);
                        option.setSelected(option==tab);
                    }
                    strip.removeAllViews();
                    int w=episodeWidth();
                    for (Catalog.Row choice:group) {
                        LinearLayout tile=stack(false);
                        FrameLayout frame=new FrameLayout(host);
                        frame.setBackground(rounded(BLACK,corners(10),0,0));
                        frame.setClipToOutline(true);
                        artwork(frame,choice.current,false);
                        put(tile,frame,w,w*9/16,0,0);
                        linkCard(frame,choice.current,()->parent.open(choice));
                        TextView name=heading(choice.current.title,compact?13:15);
                        name.setMaxLines(1);
                        put(tile,name,w,WRAP,5,0);
                        put(strip,tile,w,WRAP,strip.getChildCount()==0?0:12,0);
                    }
                    rail.scrollTo(0,0);
                };
                interactive(tab,choose,11,Color.TRANSPARENT,1.04f);
                tab.setAlpha(categories.getChildCount()==0?1:.62f);
                put(categories,tab,75,42,5,0);
                if (categories.getChildCount()==1) choose.run();
            }
            put(suggestions,categories,FILL,WRAP,0,0);
            put(suggestions,rail,FILL,WRAP,2,0);
        }
    }

    private void addShelf(String name,List<Catalog.Row> choices) {
        if (choices.isEmpty()) return;
        put(suggestions,heading(name,tall?18:compact?16:20),FILL,WRAP,
                suggestions.getChildCount()==0?6:14,0);
        LinearLayout strip=stack(true);
        strip.setPadding(dp(3),dp(6),dp(3),dp(6));
        int cardW=Math.max(176,Math.min(tall?260:310,tall?width*55/100:width/4));
        for (Catalog.Row choice:choices) {
            FrameLayout tile=recommendation(choice.current,()->parent.open(choice),()->host.play(choice.current));
            put(strip,tile,cardW,Math.round(cardW*.735f),strip.getChildCount()==0?0:10,0);
        }
        put(suggestions,horizontal(strip),FILL,WRAP,4,0);
    }

    @Override protected void onLayout(boolean changed,int l,int t,int r,int b) {
        super.onLayout(changed,l,t,r,b);
        if (lowerPanel!=null) updatePanel();
    }
    private void metadata(JSONObject data) {
        episodeInfo.clear();
        org.json.JSONArray dataRows = data == null ? null : data.optJSONArray("episodes");
        if (dataRows != null) {
            for (int i=0;i<dataRows.length();i++) {
                JSONObject e = dataRows.optJSONObject(i);
                if (e != null) episodeInfo.put(episodeKey(e.optInt("season",-1),e.optInt("number",-1)),e);
            }
        }
        for (EpisodeLabel label : labels) label.update();
        facts.removeAllViews();
        facts.setVisibility(GONE);
        if (data == null) return;
        String plot = data.optString("description","");
        String cast = data.optString("cast","");
        String rating = data.optString("rating","");
        String year = data.optString("year","");
        String genres = data.optString("genres","");
        String more = android.text.TextUtils.join("    •    ", nonempty(year,genres,rating.isEmpty() ? "" : "IMDb  "+rating));
        if (plot.isEmpty() && cast.isEmpty() && more.isEmpty()) return;
        int textSize = tall ? 14 : compact ? 13 : 16;
        if (!plot.isEmpty()) {
            TextView description = label(plot,textSize,WHITE,false);
            description.setMaxLines(tall ? 12 : compact ? 2 : 3);
            description.setLineSpacing(dp(2),1.12f);
            put(facts,description,FILL,WRAP,tall ? 11 : 3,0);
        }
        if (!cast.isEmpty()) {
            TextView starring = label("Starring   "+cast,textSize-1,SECONDARY,false);
            starring.setMaxLines(tall ? 3 : 2);
            put(facts,starring,FILL,WRAP,8,0);
        }
        if (!more.isEmpty()) {
            TextView meta = label(more,textSize-1,WHITE,true);
            meta.setMaxLines(2);
            put(facts,meta,FILL,WRAP,8,0);
        }
        updatePanel();
    }

    private List<String> nonempty(String... values) {
        List<String> result = new ArrayList<>();
        for (String value : values) if (!value.isEmpty()) result.add(value);
        return result;
    }

    private int episodeWidth() {
        return tall ? Math.max(164,Math.min(260,width*51/100)) :
                Math.max(128,Math.min(width/4,height*(height < 500 ? 37 : 41)/100));
    }

    private void addSeasons(LinearLayout parent) {
        LinearLayout line = stack(true);
        line.setPadding(dp(2),0,dp(12),0);
        for (int number : seasons) {
            TextView tab = heading("Season "+number,compact ? 15 : 18);
            tab.setTag(number);
            tab.setPadding(dp(5),0,dp(5),0);
            tab.setGravity(Gravity.CENTER);
            interactive(tab,()->select(number,false),11,Color.TRANSPARENT,1.05f);
            put(line,tab,WRAP,compact ? 36 : 42,tabs.isEmpty() ? 0 : 12,0);
            tabs.add(tab);
        }
        seasonRail = horizontal(line);
        put(parent,seasonRail,FILL,compact ? 39 : 46,0,0);
    }

    private static long episodeKey(int season, int episode) {
        return ((long)season<<32) | (episode & 0xffffffffL);
    }

    private final class EpisodeLabel {
        final Catalog.Video video;
        final TextView number, name, plot, stamp;
        EpisodeLabel(Catalog.Video v, LinearLayout column, int w) {
            video = v;
            number = label("EPISODE "+v.episode,compact ? 10 : 11,SECONDARY,true);
            number.setLetterSpacing(.075f);
            name = heading("",compact ? 14 : 16);
            plot = label("",compact ? 12 : 13,SECONDARY,false);
            plot.setMaxLines(2);
            stamp = label("",compact ? 11 : 12,SECONDARY,false);
            put(column,number,w,15,7,0);
            put(column,name,w,compact ? 19 : 21,0,0);
            put(column,plot,w,WRAP,3,0);
            put(column,stamp,w,17,3,0);
            update();
        }
        void update() {
            JSONObject entry = episodeInfo.get(episodeKey(video.season,video.episode));
            String title = entry == null ? "" : entry.optString("title","");
            String summary = entry == null ? "" : entry.optString("summary","");
            String date = entry == null ? "" : entry.optString("date","");
            boolean room = tall || height >= 500;
            number.setVisibility(!room || title.isEmpty() ? GONE : VISIBLE);
            name.setText(title.isEmpty() ? "Episode "+video.episode :
                    room ? title : video.episode+"  ·  "+title);
            plot.setText(summary);
            plot.setVisibility(room && !summary.isEmpty() ? VISIBLE : GONE);
            String time = video.duration > 0 ? length(video.duration) : "";
            stamp.setText(android.text.TextUtils.join("   ·   ", nonempty(time,date)));
            stamp.setVisibility(room && stamp.length()>0 ? VISIBLE : GONE);
        }
    }

    private void chooseSeason() {
        List<String> choices = new ArrayList<>();
        for (int number : seasons) choices.add("Season "+number);
        AppPrompt.choose(host, "Episodes", choices.toArray(new String[0]), seasons.indexOf(season),
                at -> select(seasons.get(at), true), null);
    }

    private void select(int number, boolean focus) {
        season = number;
        parent.season(season);
        seasonMenu.setText(host.getString(R.string.season,season,seasons.size()>1 ? "    ▾" : ""));
        seasonMenu.setContentDescription("Season "+season);
        for (TextView tab : tabs) {
            boolean on = ((Integer)tab.getTag()) == number;
            tab.setSelected(on);
            tab.setTextColor(on ? WHITE : MUTED);
            tab.setPaintFlags(on ? tab.getPaintFlags() | android.graphics.Paint.UNDERLINE_TEXT_FLAG :
                    tab.getPaintFlags() & ~android.graphics.Paint.UNDERLINE_TEXT_FLAG);
            if (on) seasonRail.post(()->seasonRail.smoothScrollTo(Math.max(0,tab.getLeft()-dp(15)),0));
        }
        selection.clear();
        offset = 0;
        for (Catalog.Video episode : row.entries) if (episode.season == number) {
            if (episode.id == item.id) offset = selection.size()/pageSize*pageSize;
            selection.add(episode);
        }
        showPage(focus);
    }

    private void showPage(boolean focus) {
        labels.clear();
        episodes.removeAllViews();
        episodes.setGravity(Gravity.TOP | Gravity.START);
        int cardW = episodeWidth();
        int cardH = cardW*9/16;
        episodes.setPadding(dp(3),dp(5),dp(16),dp(3));
        if (offset > 0) {
            TextView earlier = button("Previous",false,() -> { offset -= pageSize; showPage(true); });
            put(episodes,earlier,110,cardH,0,0);
        }
        FrameLayout target = null;
        int end = Math.min(selection.size(),offset+pageSize);
        for (int i=offset; i<end; i++) {
            Catalog.Video episode = selection.get(i);
            LinearLayout column = stack(false);
            FrameLayout thumb = card(episode,true,false);
            linkCard(thumb,episode,() -> host.play(episode));
            if (target == null || episode.id == item.id) target = thumb;
            put(column,thumb,cardW,cardH,0,0);
            labels.add(new EpisodeLabel(episode,column,cardW));
            put(episodes,column,cardW,WRAP,i==0 ? 0 : 13,0);
        }
        if (end < selection.size()) {
            TextView more = button("Next",false,() -> { offset += pageSize; showPage(true); });
            put(episodes,more,102,cardH,12,0);
        }
        final View active = target;
        if (active != null) rail.post(() -> {
            View group = (View)active.getParent();
            if (group == null) return;
            rail.scrollTo(Math.max(0,group.getLeft()-dp(5)),0);
            if (focus && !isInTouchMode()) active.requestFocus();
        });
    }
}
