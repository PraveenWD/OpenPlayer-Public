package org.openplayer.app;

import android.content.Context;
import android.content.SharedPreferences;
import android.graphics.Color;
import android.text.Editable;
import android.text.InputFilter;
import android.text.InputType;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import java.util.Arrays;
import java.util.Locale;

/** A single, local settings store, also used by the TV remote. */
final class Options extends MenuPanel {
    static final String[] SPEEDS = {"0.5×", "0.75×", "1×", "1.25×", "1.5×", "1.75×", "2×", "0.25×", "2.25×", "2.5×", "2.75×", "3×"};
    static final float[] RATES = {.5f, .75f, 1f, 1.25f, 1.5f, 1.75f, 2f, .25f, 2.25f, 2.5f, 2.75f, 3f};
    static final String[] LANGS = {"Auto","Tamil","English","Sinhala","Hindi","Malayalam","Telugu","Kannada","Spanish","French","Japanese","Korean","Arabic"};
    static final String[] CODES = {"","ta","en","si","hi","ml","te","kn","es","fr","ja","ko","ar"};
    static final String[] MODES = {"Auto", "Software first"};
    static final int DEVICE_TIMING = 0, KEEP_FRAMES = 1, AUTO_SYNC = 2;
    static final String[] FRAME_TIMING = {"Device default", "Keep every frame", "Auto sync"};
    static final String FRAMES_HELP = "Keep every frame sends late frames to the screen too. If the picture falls behind the sound, choose Auto sync to skip late frames. Your display limits visible fps.";
    static final String[] SPATIAL = {"Device", "Fixed", "Head tracking", "Off"};
    static final String[] TV_SOUND = {"Auto","Stereo","Up to 5.1","Up to 7.1","HDMI passthrough","Mono","Left only","Right only","Swap left and right"};
    static final String[] PHONE_SOUND = {"Auto","Stereo","Up to 5.1","Up to 7.1","Mono","Left only","Right only","Swap left and right"};
    static final String TV_HELP = "Surround sound depends on the speaker layout. HDMI passthrough sends supported formats to a compatible receiver. The file and connected device determine the actual output.";
    static final String SPATIAL_HELP = "Use headphones for Fixed or Head tracking. Tracking follows an accessible headset sensor or a local OpenTrack sender on port 4242. Without a signal, the mix stays fixed. Device uses the system sound settings.";
    static final String[] FIT = {"Fit", "Fill", "Stretch"};
    static final int[] SKIPS = {5,10,15,30};
    static final String[] HIDE_TIMES = {"1 second","2 seconds","3 seconds","4 seconds","5 seconds",
            "6 seconds","7 seconds","8 seconds","9 seconds","10 seconds","Never"};
    static final int DEFAULT_HIDE = 2;
    // Keep the original Android storage order (2, 3, 5, 10, Never) for
    // existing choices while presenting all durations in ascending order.
    private static final int[] HIDE_STORAGE = {5,0,1,6,2,7,8,9,10,3,4};
    static final int[] SIZES = {85,100,115,130};
    private final PreferencesModel settings;
    private final Runnable exit;
    private Runnable refreshEqualizer;
    private LinearLayout body;
    private LinearLayout openRows, openHeader;
    private Glyph openArrow;
    private ScrollView scroll;
    private String expanded = "Home", query = "";

    static SharedPreferences store(Context context) {
        return context.getSharedPreferences("preferences", Context.MODE_PRIVATE);
    }
    static boolean enabled(Context context, String key, boolean fallback) {
        return store(context).getBoolean(key, fallback);
    }
    static int lightFlags(Context c) {
        return (enabled(c,"lightSmart",true)?1:0) |
                (enabled(c,"lightShadows",true)?2:0) |
                (enabled(c,"lightHighlights",true)?4:0) |
                (enabled(c,"lightContrast",true)?8:0) |
                (index(c,"lightHdr",0,2)<<4);
    }
    static int index(Context context, String key, int fallback, int count) {
        if ("hide".equals(key)) {
            int stored=store(context).getInt(key,HIDE_STORAGE[DEFAULT_HIDE]);
            for (int i=0;i<HIDE_STORAGE.length;i++) if (HIDE_STORAGE[i]==stored) return i;
            return DEFAULT_HIDE;
        }
        return Math.max(0, Math.min(count - 1, store(context).getInt(key, fallback)));
    }
    static int storedIndex(String key,int index) {
        return "hide".equals(key)?HIDE_STORAGE[index]:index;
    }
    static long hideDelayMs(Context context) {
        int choice=index(context,"hide",DEFAULT_HIDE,HIDE_TIMES.length);
        return choice==HIDE_TIMES.length-1?0:(choice+1)*1000L;
    }
    static boolean television(Context c) {
        return c.getResources().getBoolean(R.bool.tv_build);
    }
    static int spatial(Context c) {
        int old=enabled(c,"spatial",true)?0:3;
        return television(c)?3:index(c,"spatialMode",old,SPATIAL.length);
    }
    static int tvSound(Context c) {
        return index(c,"tvSound",index(c,"channels",0,4),TV_SOUND.length);
    }
    static int styling(Context c) {
        // Older builds stored a boolean. Keep it as the default on upgrade.
        return index(c,"styling",enabled(c,"subtitleStyle",true)?0:1,3);
    }
    static int channelLimit(Context c) {
        int mode=television(c)?tvSound(c):index(c,"channels",0,PHONE_SOUND.length);
        if(mode<4)return new int[]{0,2,6,8}[mode];
        return television(c)&&mode==4?0:2;
    }
    static int stereoMix(Context c) {
        return Math.max(0,television(c)?tvSound(c)-4:index(c,"channels",0,PHONE_SOUND.length)-3);
    }
    static float rate(Context c) { return RATES[index(c,"rate",2,SPEEDS.length)]; }
    static int skip(Context c) { return SKIPS[index(c,"skip",1,SKIPS.length)]; }
    static String language(Context c, String key) { return CODES[index(c,key,0,CODES.length)]; }

    Options(MainActivity host, Runnable close) {
        super(host);
        settings = new PreferencesModel(tv);
        exit = close;
        setBackgroundColor(0x44000000);
        setOnClickListener(v -> close());
        buildPanel();
        enterPanel(getChildAt(0));
    }

    @Override protected void onMeasure(int w,int h) {
        fitPanel(MeasureSpec.getSize(w),MeasureSpec.getSize(h));
        super.onMeasure(w,h);
    }

    void close() {
        android.view.inputmethod.InputMethodManager keyboard = host.getSystemService(android.view.inputmethod.InputMethodManager.class);
        if (keyboard != null) keyboard.hideSoftInputFromWindow(getWindowToken(),0);
        exit.run();
    }

    private void buildPanel() {
        removeAllViews();
        readAppearance();
        LinearLayout page = stack(false);
        int edge = dp(tall ? 1.1f*unit : 1.25f*unit);
        page.setPadding(edge,dp(4),edge,0);
        framePanel(page);
        page.getLayoutParams().height = FILL;
        put(page,panelHeader("Settings",this::close),FILL,WRAP,0,0);
        FrameLayout bar = new FrameLayout(host);
        put(page,bar,FILL,WRAP,3,0);
        EditText search = new EditText(host);
        search.setSingleLine();
        search.setHint("Search settings");
        search.setContentDescription("Search settings");
        search.setHintTextColor(secondary);
        search.setTextColor(ink);
        search.setTextSize(unit);
        search.setMinHeight(dp(48));
        search.setPadding(dp(43),dp(11),dp(12),dp(11));
        search.setBackground(menuSurface(rowFill,corners(28)));
        search.setSaveEnabled(false);
        search.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        search.setFilters(new InputFilter[]{new InputFilter.LengthFilter(90)});
        if (android.os.Build.VERSION.SDK_INT >= 26) search.setImportantForAutofill(IMPORTANT_FOR_AUTOFILL_NO);
        search.setText(query);
        search.setSelection(query.length());
        bar.addView(search,new LayoutParams(FILL,WRAP));
        bar.addView(icon("search",secondary),place(36,36,Gravity.START|Gravity.CENTER_VERTICAL,6,0,0,0));
        scroll = new ScrollView(host);
        scroll.setOverScrollMode(OVER_SCROLL_NEVER);
        scroll.setVerticalScrollBarEnabled(false);
        scroll.setSmoothScrollingEnabled(smoothMotion());
        put(page,scroll,FILL,0,8,1);
        body = stack(false);
        body.setPadding(0,0,0,edge);
        scroll.addView(body,new ScrollView.LayoutParams(FILL,WRAP));
        populate();
        search.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s,int start,int count,int after) {}
            @Override public void onTextChanged(CharSequence s,int start,int before,int count) {}
            @Override public void afterTextChanged(Editable value) {
                query = value.toString();
                populate();
                scroll.scrollTo(0,0);
            }
        });
        if (tv || !isInTouchMode()) {
            View first = body.findViewWithTag("group:"+expanded);
            if (first == null) first = body.getChildAt(0);
            if (first != null) first.requestFocus();
        }
    }

    private static String guide(String name) {
        switch (name) {
            case "Home": return "Genres, previews and title details";
            case "Stream": return "RAM and temporary disk cache";
            case "Playback": return "Resume, autoplay and sleep timer";
            case "Appearance": return "Theme, text and animation speed";
            case "Audio": return "Language, sound and equalizer";
            case "Video": return "Picture size, quality and decoder";
            case "Controls": return "Player buttons and gestures";
            case "Auto pause": return "Pause while these controls are open. Resume on close.";
            case "Subtitles": return "Language, size and style";
            case "Files": return "Choose what to scan";
            default: return "";
        }
    }

    private void heading(String name) {
        TextView text = label(name,unit,ink,true);
        text.setPadding(dp(5),0,0,dp(3));
        if (android.os.Build.VERSION.SDK_INT >= 28) text.setAccessibilityHeading(true);
        put(body,text,FILL,WRAP,16,0);
    }

    private void populate() {
        body.removeAllViews();
        openRows = openHeader = null;
        openArrow = null;
        refreshEqualizer = null;
        String needle = query.trim().toLowerCase(Locale.ROOT);
        for (String name:settings.groupNames(host)) {
            if (needle.isEmpty()) {
                addSection(name);
                continue;
            }
            boolean found = false;
            for (PreferencesModel.Field f:settings.controls(name)) {
                String words = name+" "+f.id+" "+f.title+" "+f.hint+" "+TextUtils.join(" ",f.labels)
                        +" "+f.title.replace(" ","");
                if (!words.toLowerCase(Locale.ROOT).contains(needle)) continue;
                if (!found) heading(name);
                found = true;
                addControl(body,f);
            }
        }
        if (needle.isEmpty()) {
            heading("Manage files");
            action("Find movies & series",()->{ close(); host.pick(MainActivity.INDEX); });
        }
        if ("refresh library remove missing deleted videos".contains(needle)) {
            action("Refresh library",()->{ close(); host.refreshLibrary(); });
        }
        if ("clear thumbnail cache storage".contains(needle)) action("Clear thumbnail cache",host::clearArtwork);
        if ("clear library remove all titles empty library files stay on device".contains(needle)) {
            action("Clear library · files stay on device",()->AppPrompt.confirm(host,"Clear library?",
                    "Remove all titles and viewing progress from this app? Your video and audio files stay on this device.",
                    "Clear library","Cancel",true,()->{ close(); host.clearLibrary(); }));
        }
        if ("about open source notices licences licenses".contains(needle)) action("Open-source licences",this::licences);
        if (needle.isEmpty() || "display hdr".contains(needle)) {
            heading("Display");
            put(body,copy("HDR formats reported by this display\n"+Signals.display(host)),FILL,WRAP,7,0);
        }
        if (needle.isEmpty()) put(body,copy("Open Player"),FILL,WRAP,18,0);
        if (body.getChildCount()==0) put(body,copy("No settings found"),FILL,WRAP,18,0);
    }

    private void action(String title,Runnable run) {
        put(body,entry(null,title,"",run),FILL,WRAP,6,0);
    }

    private void addSection(String name) {
        LinearLayout header = stack(true);
        header.setTag("group:"+name);
        header.setContentDescription(name);
        header.setMinimumHeight(dp(50));
        header.setPadding(dp(6),dp(.85f*unit),dp(2),dp(.85f*unit));
        LinearLayout labels = stack(false);
        put(header,labels,0,WRAP,0,1);
        put(labels,label(name,1.06f*unit,ink,true),FILL,WRAP,0,0);
        String help = guide(name);
        if (!help.isEmpty()) put(labels,copy(help),FILL,WRAP,4,0);
        Glyph arrow = icon("down",secondary);
        put(header,arrow,32,32,4,0);
        put(body,header,FILL,WRAP,0,0);
        LinearLayout rows = stack(false);
        rows.setPadding(0,0,0,dp(10));
        rows.setVisibility(GONE);
        put(body,rows,FILL,WRAP,0,0);
        View line = new View(host);
        line.setBackgroundColor(divider);
        put(body,line,FILL,1,0,0);
        menuAction(header,()->{
            if (openRows != null) {
                openRows.animate().cancel();
                openRows.setAlpha(1);
                openRows.setTranslationY(0);
                openRows.setVisibility(GONE);
                openRows.removeAllViews();
                openHeader.setSelected(false);
                rotate(openArrow,0);
                openRows = openHeader = null;
                openArrow = null;
                refreshEqualizer = null;
            }
            expanded = name.equals(expanded) ? "" : name;
            if (!expanded.isEmpty()) {
                expand(name,header,rows,arrow);
                rotate(arrow,180);
                int duration = motionMs(250);
                if (duration>0) {
                    rows.setAlpha(0);
                    if (smoothMotion()) rows.setTranslationY(dp(6));
                    rows.animate().alpha(1).translationY(0).setDuration(duration).setInterpolator(EASE).start();
                }
            }
            header.post(()->header.requestRectangleOnScreen(new android.graphics.Rect(
                    0,0,header.getWidth(),header.getHeight()+Math.min(rows.getHeight(),dp(64))),!smoothMotion()));
        },Color.TRANSPARENT,corners(15));
        if (name.equals(expanded)) {
            expand(name,header,rows,arrow);
            arrow.setRotation(180);
        }
    }

    private void rotate(View arrow,int angle) {
        arrow.animate().cancel();
        if (smoothMotion()) arrow.animate().rotation(angle).setDuration(motionMs(260)).setInterpolator(EASE).start();
        else arrow.setRotation(angle);
    }

    private void expand(String name,LinearLayout header,LinearLayout rows,Glyph arrow) {
        openHeader = header;
        openRows = rows;
        openArrow = arrow;
        header.setSelected(true);
        for (PreferencesModel.Field f:settings.controls(name)) addControl(rows,f);
        rows.setVisibility(VISIBLE);
    }

    private void addControl(LinearLayout target,PreferencesModel.Field f) {
        LinearLayout row = stack(true);
        row.setTag(f.id);
        row.setMinimumHeight(dp(Math.max(48,3.2f*unit)));
        row.setPadding(dp(14),dp(11),dp(11),dp(11));
        TextView name = label(f.title,unit,ink,true);
        name.setMaxLines(3);
        put(row,name,0,WRAP,0,1);
        put(target,row,FILL,WRAP,6,0);
        if (f.toggle()) {
            FrameLayout rail = new FrameLayout(host);
            int h = Math.round(1.55f*unit), w = Math.round(2.65f*unit);
            View knob = new View(host);
            rail.addView(knob,place(h-6,h-6,Gravity.START|Gravity.CENTER_VERTICAL,3,0,0,0));
            put(row,rail,w,h,8,0);
            row.setAccessibilityDelegate(new AccessibilityDelegate() {
                @Override public void onInitializeAccessibilityNodeInfo(View view,android.view.accessibility.AccessibilityNodeInfo info) {
                    super.onInitializeAccessibilityNodeInfo(view,info);
                    info.setClassName("android.widget.Switch");
                    info.setCheckable(true);
                    info.setChecked(PreferencesModel.current(host,f)==1);
                }
            });
            row.setContentDescription(f.title);
            Runnable update = ()->{
                boolean on = PreferencesModel.current(host,f)==1;
                rail.setBackground(rounded(on?accent:track,h,divider,1));
                knob.setBackground(rounded(on?accentInk:WHITE,h,0,0));
                int x = on ? dp(w-h) : 0;
                knob.animate().cancel();
                if (row.isLaidOut() && smoothMotion()) {
                    knob.animate().translationX(x).setDuration(motionMs(230)).setInterpolator(EASE).start();
                } else knob.setTranslationX(x);
            };
            update.run();
            menuAction(row,()->{
                int value = 1-PreferencesModel.current(host,f);
                settings.set(host,f.id,value);
                if (f.id.equals("online") && value==0) host.facts.clear();
                if (f.id.equals("advancedBrightness") && query.trim().isEmpty()) {
                    for (int i=0;i<target.getChildCount();i++) {
                        View child = target.getChildAt(i);
                        if (String.valueOf(child.getTag()).startsWith("light")) child.setVisibility(value==1?VISIBLE:GONE);
                    }
                }
                if (f.id.equals("low") || f.id.equals("smoothMotion")) scroll.setSmoothScrollingEnabled(smoothMotion());
                update.run();
            },rowFill,corners(Math.round(1.6f*unit)));
            if (!f.hint.isEmpty()) {
                TextView hint = copy(f.hint);
                hint.setPadding(dp(6),0,dp(6),dp(4));
                put(target,hint,FILL,WRAP,6,0);
            }
        } else {
            if ("accent".equals(f.id)) {
                View chip = new View(host);
                chip.setBackground(rounded(accent,12,divider,1));
                put(row,chip,15,15,4,0);
            }
            TextView value = label("",unit,secondary,false);
            value.setMaxLines(3);
            value.setGravity(Gravity.CENTER_VERTICAL|Gravity.END);
            put(row,value,0,WRAP,6,.9f);
            put(row,icon("right",secondary),22,22,4,0);
            Runnable update = ()->{
                String text = f.labels[PreferencesModel.current(host,f)];
                int colour = index(host,"accent",0,0x1000001);
                if ("accent".equals(f.id) && colour>0) text=String.format(Locale.ROOT,"#%06X",colour-1);
                value.setText(text);
                row.setContentDescription(f.title+", "+text);
            };
            if ("eq".equals(f.id)) refreshEqualizer = update;
            update.run();
            menuAction(row,()->choose(f,update),rowFill,corners(Math.round(1.6f*unit)));
        }
        if (f.id.startsWith("light") && query.trim().isEmpty() && !enabled(host,"advancedBrightness",false))
            row.setVisibility(GONE);
    }

    private void choose(PreferencesModel.Field f,Runnable update) {
        Integer[] order = new Integer[f.labels.length];
        for (int i=0;i<order.length;i++) order[i]=i;
        int current = PreferencesModel.current(host,f);
        String[] labels = f.labels.clone();
        if (f.id.equals("rate")) {
            Arrays.sort(order,(a,b)->Float.compare(RATES[a],RATES[b]));
            for (int i=0;i<order.length;i++) labels[i]=f.labels[order[i]];
        } else if (f.id.equals("accent")) {
            labels = new String[]{"Red","Coral","Orange","Gold","Mint","Green","Cyan","Sky","Blue","Violet","Rose","Silver"};
            order = new Integer[]{0,0xff554e+1,0xf18a30+1,0xffcc41+1,0x42d9ab+1,0x46d369+1,
                    0x00bdd6+1,0x51a7ff+1,0x386df3+1,0x996bff+1,0xe93d91+1,0xd7d8de+1};
            current = index(host,"accent",0,0x1000001);
        }
        Integer[] ids = order;
        AppPrompt.choices(host,f.title,labels,Arrays.asList(ids).indexOf(current),i->{
            settings.set(host,f.id,ids[i]);
            if (f.labels==GraphicEqualizer.LEVELS && refreshEqualizer!=null) refreshEqualizer.run();
            if (f.id.equals("motion")) scroll.setSmoothScrollingEnabled(smoothMotion());
            if (f.id.equals("theme") || f.id.equals("accent") || f.id.equals("corners") || f.id.equals("interfaceSize")) {
                int y = scroll.getScrollY();
                buildPanel();
                View row = body.findViewWithTag(f.id);
                scroll.post(()->{
                    scroll.scrollTo(0,y);
                    if (row != null && (tv || !isInTouchMode())) row.requestFocus();
                });
            } else update.run();
        },null,null,f.hint);
    }

    // Read the packaged notices as inert data, including on devices without a WebView.
    private void licences() {
        host.work(()->{
            StringBuilder text = new StringBuilder();
            try (java.io.Reader reader=new java.io.InputStreamReader(host.getAssets().open("licences.js"),
                    java.nio.charset.StandardCharsets.UTF_8)) {
                char[] part = new char[8192];
                int n;
                while ((n=reader.read(part))!=-1) text.append(part,0,n);
            }
            org.json.JSONArray entries = new org.json.JSONObject(
                    text.substring(text.indexOf("{"),text.lastIndexOf("}")+1)).getJSONArray("licences");
            AppPrompt.Action[] items = new AppPrompt.Action[entries.length()];
            for (int i=0;i<items.length;i++) {
                org.json.JSONArray entry = entries.getJSONArray(i);
                String name = entry.getString(0), notice = entry.getString(1);
                items[i] = new AppPrompt.Action(name,()->AppPrompt.menu(host,name,null,notice));
            }
            host.runOnUiThread(()->{
                if (isAttachedToWindow()) AppPrompt.menu(host,"Open-source licences",null,null,items);
            });
        });
    }
}
