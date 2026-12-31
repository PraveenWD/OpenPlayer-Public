package org.openplayer.app;

import android.graphics.Color;
import android.graphics.Rect;
import android.graphics.drawable.GradientDrawable;
import android.text.Editable;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.InputMethodManager;
import android.widget.AbsListView;
import android.widget.BaseAdapter;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.GridView;
import android.widget.HorizontalScrollView;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;

final class HomeScreen extends LibraryViews {
    static final int HOME = 0, SHOWS = 1, MOVIES = 2, RECOMMENDED = 3, SEARCH = 4, RECENT = 5, WATCHING = 6, STREAM = 7;
    private static final String[] TABS = {"Home","Shows","Movies","Local","Search","Recently Added","Continue Watching","Stream"};
    private long selected, detailId;
    private int tab, navBottom, navHeight, feedY, activeSeason = -1;
    private String query = "";
    private String genre;
    private Catalog.Row current;
    private FrameLayout banner;
    private ScrollView feed;
    private Details details;
    private TvShelves shelves;
    private int shelfIndex = -1, column;
    private float touchX, touchY;
    private boolean swipeCandidate;

    HomeScreen(MainActivity host, Covers covers) {
        super(host,covers);
        setBackgroundColor(NIGHT);
    }

    private Catalog.Row group(long id) {
        if (id != 0) {
            for (Catalog.Row row : host.library.rows) {
                for (Catalog.Video video : row.entries) if (video.id == id) return row;
            }
        }
        return null;
    }

    // First launch needs neither a cover decode nor controls behind the prompt.
    void welcomeBackdrop() {
        removeAllViews();
        setBackgroundColor(BLACK);
    }

    void bind(boolean keep) {
        dimensions();
        host.facts.cancel();
        covers.cancel();
        // A cleared library returns to the empty Home state even from details,
        // search or a category. Keep later search/navigation on empty devices usable.
        if (current != null && host.library.rows.isEmpty()) {
            tab = HOME;
            query = "";
            genre = null;
            keep = false;
        }
        if (feed != null && keep) feedY = feed.getScrollY();
        if (!keep) {
            detailId = selected = 0;
            shelfIndex = -1;
            column = 0;
            feedY = 0;
            activeSeason = -1;
        }
        removeAllViews();
        feed = null;
        details = null;
        shelves = null;
        banner = null;
        current = group(selected);
        if (current == null && !host.library.rows.isEmpty()) current = host.library.rows.get(0);
        Catalog.Row row = group(detailId);
        if (row != null) {
            details = new Details(host,covers,this,row,host.library.find(detailId),activeSeason);
            addView(details);
            return;
        }
        detailId = 0;
        navBottom = tall ? 65 : 0;
        navHeight = tall ? 119 : Math.max(56,Math.min(96,height*14/100));
        setBackgroundColor(BLACK);
        if (tab == HOME && current == null) { emptyHome(); return; }
        if (tab == HOME && tall) { mobile(); return; }
        if (tab == HOME && tv && shelfIndex>=0 && !host.library.shelves.isEmpty()) {
            navHeight = height * 11 / 100;
            shelves = new TvShelves(host,covers,this,shelfIndex,column);
            addView(shelves);
            navigation();
            shelves.requestFocus();
            return;
        }
        if (tab == HOME) home();
        else library();
        navigation();
    }

    void change(int target) {
        if (tab == SEARCH) {
            host.getSystemService(InputMethodManager.class).hideSoftInputFromWindow(getWindowToken(), 0);
            query = "";
        }
        tab = target;
        if (tab!=RECOMMENDED) genre = null;
        bind(false);
    }

    boolean back() {
        if (details != null) { details.dismiss(); return true; }
        if (shelves != null) { exitShelves(); return true; }
        if (tab != HOME) { change(HOME); return true; }
        if (feed != null && feed.getScrollY() != 0) {
            if (smoothMotion()) feed.smoothScrollTo(0,0); else feed.scrollTo(0,0);
            return true;
        }
        return false;
    }

    void returnToBrowse() {
        detailId = 0;
        activeSeason = -1;
        bind(true);
    }

    void season(int season) { activeSeason = season; }

    void remember(int row, int index) { shelfIndex=row; column=index; }

    void exitShelves() {
        remember(-1,0);
        feedY=0;
        bind(true);
    }

    @Override public boolean dispatchKeyEvent(android.view.KeyEvent e) {
        if (tv && current != null && banner!=null && banner.hasFocus() && !host.library.shelves.isEmpty()
                && e.getAction()==android.view.KeyEvent.ACTION_DOWN && e.getKeyCode()==android.view.KeyEvent.KEYCODE_DPAD_DOWN) {
            remember(0,0);
            bind(true);
            if (shelves!=null && smoothMotion()) {
                shelves.setAlpha(.7f);
                shelves.setTranslationY(dp(height*.46f));
                shelves.animate().translationY(0).alpha(1).setDuration(motionMs(520)).setInterpolator(EASE).start();
            }
            return true;
        }
        return super.dispatchKeyEvent(e);
    }

    void open(Catalog.Row row) {
        if (row == null) { showSources(); return; }
        host.getSystemService(InputMethodManager.class).hideSoftInputFromWindow(getWindowToken(), 0);
        selected = detailId = row.current.id;
        activeSeason = -1;
        bind(true);
        if (details != null) details.present();
    }

    void suspendArtwork() {
        if (feed != null) feedY = feed.getScrollY();
        setVisibility(GONE);
        removeAllViews();
        details = null;
        shelves = null;
        feed = null;
        banner = null;
    }

    private void showSources() {
        List<AppPrompt.Action> choices = new ArrayList<>();
        if (host.canPick(MainActivity.PICK_VIDEO)) {
            choices.add(new AppPrompt.Action("Open video or audio",()->host.pick(MainActivity.PICK_VIDEO)));
        }
        if (host.canPick(MainActivity.PICK_FOLDER)) {
            choices.add(new AppPrompt.Action("Add folder",()->host.pick(MainActivity.PICK_FOLDER)));
        }
        choices.add(new AppPrompt.Action("Find movies & series",()->host.pick(MainActivity.INDEX)));
        choices.add(new AppPrompt.Action("Refresh library",host::refreshLibrary));
        AppPrompt.menu(host,"Add to library",null,null,choices.toArray(new AppPrompt.Action[0]));
    }

    void sharingMenu() {
        Catalog.Video item = details == null ? null : host.library.find(detailId);
        boolean sharing = host.server.engaged(), party = host.session.busy();
        Runnable group = item!=null && item.stream && !party
                ? ()->AppPrompt.menu(host,"Watch Party",item.label(),null,
                    new AppPrompt.Action("play","Play for Watch Party","Start this stream before hosting.",
                        ()->host.torrent.openNative(item.id,host.session::partyScreen)),
                    new AppPrompt.Action("network","Join a group","Find a room on this Wi-Fi.",host.session::partyScreen))
                : host.session::partyScreen;
        AppPrompt.Action local=new AppPrompt.Action("folder","Local Share",party ? "End Watch Party first"
                : sharing ? "Manage this connection" : "Watch independently",party ? null : ()->host.server.shareScreen(item==null));
        AppPrompt.Action watch=new AppPrompt.Action("network","Watch Party",sharing ? "Disconnect sharing first"
                : party ? "Return to your group" : "Watch together in sync",sharing ? null : group);
        if (item==null) {
            AppPrompt.share(host,null,local,watch);
            return;
        }
        FrameLayout cover=new FrameLayout(host);
        cover.setBackground(rounded(BLACK,corners(7),0,0));
        cover.setClipToOutline(true);
        artwork(cover,item,false);
        String action=sharing?"Manage sharing":party?"End Watch Party first":
                "Share this "+(item.stream?"stream":item.audioOnly?"audio":item.episode>=0?"episode":"movie");
        AppPrompt.share(host,cover,new AppPrompt.Action("share",action,item.label(),
                party ? null : sharing ? ()->host.server.shareScreen(false) :
                item.stream ? ()->host.torrent.openNative(item.id,host.server::castScreen) :
                ()->host.server.shareTitle(item)),watch);
    }

    private void browseMenu() {
        String[] entries = {"Add video or folder", "Shows", "Movies", "Recently Added", "Cast", "Stream", "Settings"};
        AppPrompt.choose(host, "Browse", entries, -1, index -> {
            if (index == 0) showSources();
            else if (index == entries.length-1) host.settings();
            else if (index == entries.length-2) host.torrent.openNative(0);
            else if (index == entries.length-3) host.server.castScreen();
            else change(new int[]{HOME, SHOWS, MOVIES, RECENT}[index]);
        }, null);
    }

    private void bottomBar() {
        LinearLayout bar = stack(true);
        bar.setBackgroundColor(BLACK);
        bar.setPadding(dp(16),0,dp(16),dp(6));
        int[] destinations = {SEARCH,HOME,-1};
        String[] icons = {"search","home","settings"};
        for (int i=0;i<destinations.length;i++) {
            int destination=destinations[i];
            Glyph button = glyph(icons[i],destination == -1 ? "Settings" : TABS[destination],
                    () -> { if (destination == -1) host.settings(); else change(destination); });
            button.tint(destination == tab ? RED : SECONDARY);
            put(bar,button,0,51,0,1);
        }
        addView(bar,place(FILL,navBottom,base,0,0,0,0));
    }

    private List<Catalog.Row> streamed() {
        for (Catalog.Shelf shelf : host.library.shelves) {
            if ("Stream".equals(shelf.title)) return shelf.rows;
        }
        return java.util.Collections.emptyList();
    }

    private View emptyAction(String symbol,String text,boolean primary,Runnable run) {
        LinearLayout row = stack(true);
        row.setGravity(Gravity.CENTER);
        row.setPadding(dp(9),0,dp(17),0);
        int color = primary ? NIGHT : WHITE;
        Glyph icon = new Glyph(host,symbol);
        icon.tint(color);
        icon.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        put(row,icon,38,38,0,0);
        TextView title = heading(text,compact ? 15 : 17);
        title.setTextColor(color);
        put(row,title,WRAP,WRAP,0,0);
        row.setContentDescription(text);
        interactive(row,run,corners(28),primary ? PAPER : 0xff4b4b4d,1.04f);
        return row;
    }

    private void emptyHome() {
        boolean vertical = width < 620;
        int inset = tall ? 76 : navHeight;
        feed = new ScrollView(host);
        feed.setFillViewport(true);
        feed.setFocusable(false);
        feed.setOverScrollMode(OVER_SCROLL_NEVER);
        LinearLayout content = stack(false);
        content.setGravity(Gravity.CENTER);
        content.setPadding(dp(12),dp(12),dp(12),dp(12));
        if(height>390) {
            ImageView frames = new ImageView(host);
            frames.setImageResource(R.drawable.empty_frames);
            frames.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
            int size = vertical ? Math.min(184,width*43/100) : Math.max(158,Math.min(310,width*16/100));
            put(content,frames,size,size/2,0,0);
        }
        TextView title = heading("No video",vertical ? 28 : 36);
        put(content,title,WRAP,WRAP,0,0);
        LinearLayout actions = stack(!vertical);
        actions.setGravity(Gravity.CENTER);
        put(content,actions,vertical ? Math.min(290,width-40) : WRAP,WRAP,20,0);
        int buttonWidth = vertical ? FILL : WRAP;
        View scan = emptyAction("find","Find videos",true,() -> host.pick(MainActivity.INDEX));
        put(actions,scan,buttonWidth,50,0,0);
        int picker = host.canPick(MainActivity.PICK_VIDEO) ? MainActivity.PICK_VIDEO : MainActivity.PICK_FOLDER;
        put(actions,emptyAction("search","Search videos",false,() -> {
            if (host.canPick(picker)) host.pick(picker); else change(SEARCH);
        }),buttonWidth,50,12,0);
        put(actions,emptyAction("stream","Stream",false,() -> host.torrent.openNative(0)),buttonWidth,50,12,0);
        feed.addView(content);
        addView(feed,place(FILL,FILL,left,0,inset,0,inset));
        if (tall) mobileNavigation();
        else navigation();
        if (!isInTouchMode()) scan.requestFocus();
    }

    private void mobile() {
        setBackgroundColor(NIGHT);
        boolean fullBleed = Options.index(host,"home",0,2)==1;
        int edge = Math.max(16,width/20);
        int heroH = fullBleed ? Math.max(366,Math.min(height*70/100,width*150/100))
                : Math.max(354,Math.min(height*60/100,width*132/100));
        feed = new ScrollView(host);
        feed.setVerticalScrollBarEnabled(false);
        feed.setOverScrollMode(OVER_SCROLL_NEVER);
        feed.setFocusable(false);
        LinearLayout body = stack(false);
        body.setPadding(0,0,0,dp(20));
        feed.addView(body);
        addView(feed,place(FILL,FILL,left,0,0,0,navBottom));
        banner = new FrameLayout(host);
        LinearLayout.LayoutParams heroLayout=new LinearLayout.LayoutParams(FILL,dp(heroH));
        if (!fullBleed) heroLayout.setMargins(dp(edge),dp(12),dp(edge),0);
        body.addView(banner,heroLayout);
        Catalog.Video video = current.current;
        banner.setBackground(rounded(BLACK,fullBleed ? 0 : corners(20),0,0));
        banner.setClipToOutline(true);
        artwork(banner, video, true);
        shade(banner,GradientDrawable.Orientation.TOP_BOTTOM,0xab000000,0x16000000,0x00000000,0x25000000,
                0x95000000,BLACK);
        banner.setContentDescription("Details for "+video.label());
        banner.setOnClickListener(v -> open(current));
        banner.setFocusable(false);
        LinearLayout panel = stack(false);
        panel.setPadding(dp(17),dp(17),dp(15),dp(16));
        GradientDrawable tint = new GradientDrawable(GradientDrawable.Orientation.TL_BR,
                new int[]{0xb8232323,0x98181818,0xcc141414});
        tint.setCornerRadius(dp(corners(20)));
        tint.setStroke(Math.max(1,dp(.6f)),0x24ffffff);
        if (!fullBleed) panel.setBackground(tint);
        banner.addView(panel,place(FILL,WRAP,base,edge,0,edge,4));
        LinearLayout name = stack(true);
        put(panel,name,FILL,WRAP,0,0);
        TextView title = heading(video.title,width < 355 ? 26 : 32);
        title.setMaxLines(2);
        title.setLineSpacing(0,.98f);
        title.setTextColor(WHITE);
        put(name,title,0,WRAP,0,1);
        Glyph play = glyph("play",video.action(),()->host.play(video));
        interactive(play,()->host.play(video),28,RED,1.07f);
        put(name,play,48,48,9,0);
        String local = summary(current,video);
        TextView note = label(local,13,PAPER,false);
        note.setMaxLines(3);
        note.setLineSpacing(dp(3),1);
        put(panel,note,FILL,WRAP,11,0);
        host.facts.show(note,video,json->{
            String genres = json==null ? "" : json.optString("genres","");
            String rating = json==null ? "" : json.optString("rating","");
            String extra = genres + (rating.isEmpty() ? "" : (genres.isEmpty() ? "" : "   ·   ")+"IMDb "+rating);
            note.setText(extra.isEmpty() ? local : local+"\n"+extra);
        });
        List<Catalog.Row> more = new ArrayList<>(), watching = new ArrayList<>();
        for (Catalog.Row film : host.library.rows) {
            if (!film.current.stream && film != current) more.add(film);
            if (!film.current.hidden && inProgress(film.current)) watching.add(film);
        }
        if (more.isEmpty() && !current.current.stream && watching.isEmpty()) more.add(current);
        List<Catalog.Shelf> grouped = genreShelves();
        if (grouped.isEmpty()) rail(body,"Local",more,edge,RECOMMENDED);
        else for (Catalog.Shelf shelf:grouped) rail(body,shelf.title,shelf.rows,edge,RECOMMENDED);
        rail(body,"Stream",streamed(),edge,STREAM);
        rail(body,"Continue Watching",watching,edge,WATCHING);
        mobileNavigation();
    }

    private void mobileNavigation() {
        FrameLayout header = new FrameLayout(host);
        TextView wordmark = heading("Home",18);
        wordmark.setLetterSpacing(.06f);
        wordmark.setTextColor(WHITE);
        wordmark.setGravity(Gravity.CENTER);
        header.addView(wordmark,place(WRAP,48,Gravity.CENTER,0,0,0,0));
        header.addView(glyph("add","Add video",this::showSources),place(49,49,Gravity.START|Gravity.CENTER_VERTICAL,8,0,0,0));
        header.addView(glyph("cast","Cast",host.server::castScreen),place(44,49,Gravity.START|Gravity.CENTER_VERTICAL,55,0,0,0));
        Glyph navShare=glyph("share","Share",this::sharingMenu);
        header.addView(navShare,place(44,49,Gravity.END|Gravity.CENTER_VERTICAL,0,0,55,0));
        header.addView(glyph("menu","Browse",this::browseMenu),place(49,49,Gravity.END|Gravity.CENTER_VERTICAL,0,0,8,0));
        addView(header,place(FILL,76,left,0,0,0,0));
        feed.setOnScrollChangeListener((v,x,y,oldX,oldY)->{
            float opacity = Math.min(1f, y/(float)dp(75));
            header.setBackgroundColor(Color.argb(Math.round(opacity*255),0,0,0));
        });
        if (feedY > 0) {
            ScrollView owner = feed;
            owner.post(()->{ if (feed==owner) owner.scrollTo(0,feedY); });
        }
        bottomBar();
    }

    private void navigation() {
        if (tall) {
            LinearLayout top = stack(true);
            top.setPadding(dp(15),0,dp(8),0);
            ImageView mark = new ImageView(host);
            mark.setImageResource(R.drawable.brand);
            mark.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
            put(top,mark,32,42,0,0);
            put(top,heading(genre==null ? TABS[tab] : genre,25),0,46,4,1);
            put(top,glyph("share","Share",this::sharingMenu),45,45,0,0);
            put(top,glyph("add","Add video",this::showSources),45,45,0,0);
            put(top,glyph("cast","Cast",host.server::castScreen),45,45,0,0);

            addView(top,place(FILL,52,left,0,11,0,0));
            LinearLayout chips = stack(true);
            chips.setPadding(dp(16),0,dp(16),0);
            for (int target : new int[]{SHOWS,MOVIES,RECENT}) {
                boolean selected = tab == target;
                TextView chip = label(TABS[target],13,selected ? NIGHT : WHITE,true);
                chip.setGravity(Gravity.CENTER);
                chip.setPadding(dp(14),0,dp(14),0);
                interactive(chip,() -> change(selected ? HOME : target), 10, selected ? WHITE : 0x33ffffff,1.035f);
                put(chips,chip,WRAP,37,target == SHOWS ? 0 : 7,0);
            }
            addView(horizontal(chips),place(FILL,43,left,0,68,0,0));

            bottomBar();
        } else {
            int button = Math.min(navHeight-8,width<730 ? 44 : 54);
            int chip = Math.min(navHeight-16,45);
            int edge = tv ? Math.max(30,width/32) : 14;
            LinearLayout top = stack(true);
            top.setGravity(Gravity.CENTER);
            put(top,glyph("search","Search",() -> change(SEARCH)),button,button,0,0);
            for (int target : width>800 ? new int[]{HOME,SHOWS,MOVIES,STREAM} : new int[]{HOME,SHOWS,MOVIES}) {
                boolean on = tab == target;
                TextView text = label(TABS[target],compact ? 14 : 17,on && shelves==null ? NIGHT : WHITE,true);
                text.setGravity(Gravity.CENTER);
                int pad = compact ? 10 : 21;
                text.setPadding(dp(pad),0,dp(pad),0);
                interactive(text,() -> {
                    if (target==STREAM) host.torrent.openNative(0);
                    else change(target);
                },28,on ? (shelves==null ? PAPER : CARD_HOVER) : Color.TRANSPARENT,1.06f);
                put(top,text,WRAP,chip,compact ? 2 : 8,0);
            }
            int reserved = edge+4*button;
            int start = width >= 960 ? reserved : edge+40;
            addView(top, place(FILL,navHeight,Gravity.TOP,start,0,reserved,0));
            ImageView brand = new ImageView(host);
            brand.setImageResource(R.drawable.brand);
            brand.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
            int icon = Math.min(button, 34);
            addView(brand, place(icon,icon,left,edge,(navHeight-icon)/2,0,0));
            LinearLayout actions = stack(true);
            put(actions,glyph("share","Share",this::sharingMenu),button,button,0,0);
            put(actions,glyph("add","Add video",this::showSources),button,button,0,0);
            put(actions,glyph("cast","Cast",host.server::castScreen),button,button,0,0);
            put(actions,glyph("settings","Settings",host::settings),button,button,0,0);
            addView(actions,place(WRAP,navHeight,Gravity.TOP|Gravity.END,0,0,edge,0));
        }
    }

    private void home() {
        int outer = tall ? 15 : Math.max(14, width/40);
        int area = width-outer*2;
        int available = height-navHeight-navBottom;
        int heroH = tall ? Math.max(310, Math.min(Math.min(area*131/100,Math.max(320,available-105)),690))
                : Math.max(216, available- (tv ? 26 : 14));
        feed = new ScrollView(host);
        feed.setVerticalScrollBarEnabled(false);
        feed.setOverScrollMode(OVER_SCROLL_NEVER);
        feed.setClipToPadding(false);
        feed.setFocusable(false);
        LinearLayout content = stack(false);
        content.setPadding(0,dp(2),0,dp(17));
        feed.addView(content);
        addView(feed,place(FILL,FILL,left,0,navHeight,0,navBottom));
        LinearLayout shell = stack(false);
        shell.setPadding(dp(outer),0,dp(outer),0);
        put(content,shell,FILL,heroH,0,0);
        banner = new FrameLayout(host);
        banner.setBackground(rounded(BLACK,corners(tall ? 13 : 21),0,0));
        banner.setClipToOutline(true);
        put(shell,banner,FILL,FILL,0,0);
        Catalog.Video video = current.current;
        artwork(banner, video, true);
        if (!tall) shade(banner,GradientDrawable.Orientation.LEFT_RIGHT,0xd5000000,0x2e000000,0x00000000);
        shade(banner,GradientDrawable.Orientation.BOTTOM_TOP,0xf8000000,0x85000000,0x12000000,0x00000000);
        banner.setContentDescription("Details for "+video.label());
        banner.setOnClickListener(v -> open(current));
        banner.setFocusable(false);
        int inset = tall ? 14 : Math.max(21,area/35);
        int block = tall ? FILL : Math.max(360,(area-inset*2)*58/100);
        LinearLayout synopsis = stack(false);
        synopsis.setGravity(tall ? Gravity.CENTER_HORIZONTAL : Gravity.START);
        banner.addView(synopsis,place(block,WRAP,base,inset,0,inset,tall ? 15 : Math.max(18,heroH/14)));
        String name = video.title;
        int sp = tall ? Math.min(45,area/9) : Math.min(87, heroH/7);
        if (name.length() > 16) sp = Math.max(23, sp*73/100);
        TextView type = label(video.episode >= 0 ? "S E R I E S" : "M O V I E",12,WHITE,true);
        type.setLetterSpacing(.06f);
        put(synopsis,type,WRAP,21,0,0);
        TextView title = title(name,sp,tall);
        put(synopsis,title,FILL,WRAP,0,0);
        String line = summary(current,video);
        TextView meta = label(line,tall ? 13 : compact ? 14 : 17,WHITE,true);
        if (tall) meta.setGravity(Gravity.CENTER);
        put(synopsis,meta,FILL,24,9,0);
        LinearLayout actions = stack(true);
        put(synopsis,actions,FILL,tall ? 44 : compact ? 42 : 51,12,0);
        TextView primary = action(video.action(),"▶︎",PAPER,NIGHT,28,() -> host.play(video));
        put(actions,primary,tall ? 0 : WRAP,FILL,0,tall ? 1 : 0);
        if (tall) {
            banner.addView(glyph("info","Details",() -> open(current)),
                    place(45,45,Gravity.END|Gravity.TOP,0,7,7,0));
        } else {
            put(actions,action("More Info","ⓘ",0xa246464b,WHITE,28,() -> open(current)),WRAP,FILL,11,0);
            TextView side = label("",compact ? 12 : 16,WHITE,true);
            side.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
            side.setMaxLines(2);
            banner.addView(side,place(area*34/100,WRAP,Gravity.END | Gravity.BOTTOM,0,0,inset,heroH/14+11));
            host.facts.show(side,video,data -> {
                String cast = data == null ? "" : data.optString("cast","");
                String rating = data == null ? "" : data.optString("rating","");
                String info = (cast.isEmpty() ? "" : "Starring  "+cast)
                        + (rating.isEmpty() ? "" : (cast.isEmpty() ? "" : "\n")+"IMDb  "+rating);
                side.setText(info);
                side.setVisibility(side.getText().length() == 0 ? GONE : VISIBLE);
            });
        }
        if (!tv) {
            List<Catalog.Row> recent = new ArrayList<>();
            List<Catalog.Row> added = new ArrayList<>(host.library.rows);
            for(Catalog.Row row : host.library.rows) {
                if (!row.current.hidden && inProgress(row.current)) recent.add(row);
            }
            added.sort(Comparator.comparingLong((Catalog.Row row) -> newest(row)).reversed());
            rail(content,"Continue Watching",recent,outer,WATCHING);
            rail(content,"Stream",streamed(),outer,STREAM);
            for (Catalog.Shelf shelf:genreShelves()) rail(content,shelf.title,shelf.rows,outer,RECOMMENDED);
            rail(content,"Recently Added",added,outer,RECENT);
        }
        if (!isInTouchMode()) primary.requestFocus();
        if (feedY > 0) {
            ScrollView currentFeed = feed;
            feed.post(() -> { if (feed == currentFeed) feed.scrollTo(0,feedY); });
        }
    }

    private long newest(Catalog.Row row) {
        long id = 0;
        for (Catalog.Video video : row.entries) id = Math.max(id,video.id);
        return id;
    }

    private void rail(LinearLayout parent, String section, List<Catalog.Row> rows, int edge, int target) {
        if (rows.isEmpty()) return;
        Runnable seeAll = ()->{
            if (target==RECOMMENDED) genre=section;
            change(target);
        };
        LinearLayout title = stack(true);
        title.setPadding(dp(edge),0,dp(edge),0);
        put(title,heading(section,tall ? 21 : 23),0,FILL,0,1);
        if (target != WATCHING) {
            TextView all = label("See all",14,RED,true);
            all.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
            all.setContentDescription("See all " + section);
            interactive(all,seeAll,10,Color.TRANSPARENT,1.05f);
            put(title,all,76,FILL,4,0);
        }
        put(parent,title,FILL,41,13,0);
        LinearLayout row = stack(true);
        int cardW = tall ? Math.max(105,Math.min(width*(width>=600?25:33)/100,204)) : Math.max(142,width*16/100);
        int cardH = cardW * 7/5;
        row.setPadding(dp(edge),dp(5),dp(edge),dp(5));
        for (int i = 0; i < Math.min(12,rows.size()); i++) {
            Catalog.Row film = rows.get(i);
            FrameLayout tile = card(film.current,false,target==WATCHING);
            linkCard(tile,film.current,() -> open(film));
            put(row,tile,cardW,cardH,i==0 ? 0 : 10,0);
        }
        if (rows.size() > 12 && target != WATCHING) put(row,button("See all",false,seeAll),124,cardH,10,0);
        put(parent,horizontal(row),FILL,cardH+10,3,0);
    }

    @Override public boolean dispatchTouchEvent(MotionEvent event) {
        if (tall && banner != null && details == null && current != null) {
            int mode = event.getActionMasked();
            if (mode == MotionEvent.ACTION_DOWN) {
                Rect bounds = new Rect();
                touchX = event.getRawX();
                touchY = event.getRawY();
                swipeCandidate = banner.getGlobalVisibleRect(bounds)
                        && bounds.contains((int)touchX,(int)touchY) && touchY < bounds.bottom-dp(72);
            } else if (mode == MotionEvent.ACTION_MOVE && swipeCandidate) {
                float up = touchY-event.getRawY();
                float across = Math.abs(touchX-event.getRawX());
                if (across > dp(30) || up < -dp(12) || (feed != null && feed.getScrollY() > dp(80))) swipeCandidate = false;
                if (swipeCandidate && up > dp(56) && up > across * 1.8f) {
                    swipeCandidate = false;
                    MotionEvent cancel = MotionEvent.obtain(event);
                    cancel.setAction(MotionEvent.ACTION_CANCEL);
                    super.dispatchTouchEvent(cancel);
                    cancel.recycle();
                    open(current);
                    return true;
                }
            } else if (mode == MotionEvent.ACTION_CANCEL || mode == MotionEvent.ACTION_UP) swipeCandidate = false;
        }
        return super.dispatchTouchEvent(event);
    }

    private List<Catalog.Row> libraryRows() {
        if (tab==STREAM) return streamed();
        if (tab==RECOMMENDED && genre!=null) {
            for (Catalog.Shelf shelf:genreShelves()) if (genre.equals(shelf.title)) return shelf.rows;
            genre=null;
        }
        return host.library.rows;
    }

    private void library() {
        List<Catalog.Row> source = libraryRows();
        LinearLayout page = stack(false);
        addView(page, place(FILL, FILL, Gravity.TOP, gutter, navHeight, gutter, navBottom));
        GridView grid = new GridView(host);
        int columns = tall ? width > 540 ? 4 : width >= 374 ? 3 : 2 : width > 880 ? 5 : 4;
        int cellHeight = (width - gutter * 2 - (columns - 1) * 12) / columns * 7 / 5;
        grid.setNumColumns(columns);
        grid.setHorizontalSpacing(dp(12));
        grid.setVerticalSpacing(dp(12));
        grid.setSelector(rounded(WHITE, 9, WHITE, 2));
        grid.setDrawSelectorOnTop(false);
        grid.setClipToPadding(false);
        grid.setPadding(dp(3), dp(4), dp(3), dp(14));
        grid.setVerticalScrollBarEnabled(false);
        TextView empty = label("", 16, SECONDARY, false);
        empty.setMaxLines(3);
        List<Catalog.Row> rows = new ArrayList<>();
        BaseAdapter adapter = new BaseAdapter() {
            @Override public int getCount() { return rows.size(); }
            @Override public Object getItem(int index) { return rows.get(index); }
            @Override public long getItemId(int index) { return rows.get(index).current.id; }
            @Override public View getView(int index, View recycled, ViewGroup parent) {
                Catalog.Row row = rows.get(index);
                if (recycled != null && Long.valueOf(row.current.id).equals(recycled.getTag())) return recycled;
                FrameLayout tile = card(row.current,false,tab==WATCHING);
                tile.setTag(row.current.id);
                tile.setLayoutParams(new AbsListView.LayoutParams(FILL, dp(cellHeight)));
                return tile;
            }
        };
        Runnable filter = () -> {
            String needle = query.trim().toLowerCase(Locale.ROOT);
            rows.clear();
            for (Catalog.Row row : source) {
                if (tab == RECOMMENDED && genre==null && row.current.stream) continue;
                if (tab == SHOWS && row.current.episode < 0 || tab == MOVIES && row.current.episode >= 0) continue;
                if (tab == WATCHING && (row.current.hidden || !inProgress(row.current))) continue;
                if (needle.isEmpty() || row.matches(needle)) rows.add(row);
            }
            if (tab == RECENT) rows.sort(Comparator.comparingLong((Catalog.Row row) -> newest(row)).reversed());
            empty.setText(tab == SEARCH && !host.library.rows.isEmpty()
                    ? "No matching videos." : "No video");
            adapter.notifyDataSetChanged();
        };
        grid.setOnItemClickListener((parent, view, position, id) -> open(rows.get(position)));
        grid.setOnItemLongClickListener((parent, view, position, id) -> {
            host.preview(rows.get(position).current); return true;
        });
        grid.setAdapter(adapter);
        if (tab == SEARCH) {
            EditText search = new EditText(host);
            search.setHint("Search your videos");
            search.setSingleLine();
            search.setTextSize(18);
            search.setTextColor(WHITE);
            search.setHintTextColor(SECONDARY);
            search.setBackground(rounded(CARD_HOVER, 16, 0x44ffffff, 1));
            search.setPadding(dp(16), 0, dp(16), 0);
            search.setText(query);
            search.setSelection(query.length());
            search.addTextChangedListener(new TextWatcher() {
                @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) { }
                @Override public void onTextChanged(CharSequence s, int start, int before, int count) { }
                @Override public void afterTextChanged(Editable text) { query = text.toString(); filter.run(); }
            });
            search.setOnEditorActionListener((v, action, event) -> {
                host.getSystemService(InputMethodManager.class).hideSoftInputFromWindow(getWindowToken(), 0);
                if (!rows.isEmpty()) grid.requestFocus();
                return true;
            });
            put(page, search, FILL, 46, 0, 0);
            search.requestFocus();
        } else {
            put(page, label(genre==null ? TABS[tab] : genre, compact ? 26 : 34, PAPER, true), FILL, 46, 0, 0);
        }
        put(page, empty, FILL, 84, 12, 0);
        put(page, grid, FILL, 0, 14, 1);
        grid.setEmptyView(empty);
        filter.run();
        if (tab != SEARCH && !rows.isEmpty()) {
            for (int i = 0; i < rows.size(); i++) {
                if (rows.get(i).current.id == selected) { grid.setSelection(i); break; }
            }
            if (!isInTouchMode()) grid.requestFocus();
        }
    }
}
