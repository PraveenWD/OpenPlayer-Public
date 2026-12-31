package org.openplayer.app;

import android.Manifest;
import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.ComponentName;
import java.io.File;
import java.util.List;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.os.Build;
import android.os.Bundle;
import android.view.KeyEvent;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.widget.FrameLayout;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

public final class MainActivity extends Activity {
    static final int PICK_VIDEO = 10, PICK_FOLDER = 11, PICK_SUBTITLE = 12, INDEX = 13;
    private static final ExecutorService DISK = Executors.newSingleThreadExecutor();
    private static final ExecutorService PREVIEWS = Executors.newSingleThreadExecutor();

    void thumbnail(Runnable load) { PREVIEWS.execute(load); }
    volatile Catalog.Library library = new Catalog.Library();
    private FrameLayout root;
    private HomeScreen home;
    PlayerScreen player;
    LocalInterface frontend;
    AppPrompt prompt;
    // Only valid while handling a native control. Keyboard shortcuts and
    // delayed responses must not pick up an unrelated previous click.
    View popupButton;
    void fromButton(View button, Runnable action) {
        View previous=popupButton;
        popupButton=button;
        try { action.run(); }
        finally { popupButton=previous; }
    }
    private android.widget.TextView notice;
    private final Runnable hideNotice = () -> {
        if (notice != null) root.removeView(notice);
        notice = null;
    };
    final LocalSession session=new LocalSession(this);
    final LocalServer server=new LocalServer(this);
    final TorrentStream torrent=new TorrentStream(this);
    final FrameExport frames=new FrameExport(this);
    static boolean testNativeControls;
    private Covers covers;
    private long subtitleFor;
    private int requestId;
    private boolean openingPreview, openingVideo;
    long sleepDeadline;
    private Integer browsingOrientation;

    // An episode change keeps the original library orientation. Previewing
    // artwork and television playback never change the activity orientation.
    private void enterPlaybackOrientation() {
        if(tv)return;
        if(browsingOrientation==null)browsingOrientation=getRequestedOrientation();
        if(getRequestedOrientation()!=ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE)
            setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE);
    }

    private void leavePlaybackOrientation() {
        if(browsingOrientation==null)return;
        int restore=browsingOrientation;
        browsingOrientation=null;
        setRequestedOrientation(restore);
    }

    // Android can ignore an orientation request in a narrow split window
    // or on large screens. Keep both the video and controls in one wide
    // viewport without rotating or stretching the source frame.
    static int playbackHeight(int width,int height) {
        return width>0 && height>=width ? Math.max(1,Math.round(width*9f/16f)) : FrameLayout.LayoutParams.MATCH_PARENT;
    }

    private static void setViewport(View view,int height) {
        if(view==null || !(view.getLayoutParams() instanceof FrameLayout.LayoutParams))return;
        FrameLayout.LayoutParams params=(FrameLayout.LayoutParams)view.getLayoutParams();
        params.height=height;
        params.gravity=android.view.Gravity.CENTER;
    }
    private boolean started;
    private boolean onboarding;
    private boolean canResume;
    private boolean tv;
    private Options options;
    private boolean scanning, refreshingLibrary;
    private int libraryImports;

    boolean importingLibrary() { return libraryImports > 0; }
    MovieFacts facts;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        if (Build.VERSION.SDK_INT >= 28) {
            WindowManager.LayoutParams attrs = getWindow().getAttributes();
            attrs.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            getWindow().setAttributes(attrs);
        }
        root = new FrameLayout(this) {
            @Override protected void onMeasure(int widthSpec,int heightSpec) {
                boolean wide=!tv&&player!=null&&!player.isPreview()&&!floating();
                int target=wide?playbackHeight(MeasureSpec.getSize(widthSpec),MeasureSpec.getSize(heightSpec))
                        : LayoutParams.MATCH_PARENT;
                setViewport(player,target);
                if(frontend!=null)setViewport(frontend.view,target);
                super.onMeasure(widthSpec,heightSpec);
            }
        };
        root.setBackgroundColor(Design.NIGHT);
        setContentView(root);
        immersive();
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::back);
        }
        facts = new MovieFacts(this);
        covers = new Covers(this);
        home = new HomeScreen(this, covers);
        root.addView(home);
        tv = home.tv;
        long restore = state == null ? 0 : state.getLong("watch");
        long restoreList = state == null ? -1 : state.getLong("watchList",-1);
        subtitleFor = state == null ? 0 : state.getLong("subtitleFor");
        boolean launch = state == null && !Intent.ACTION_VIEW.equals(getIntent().getAction());
        boolean embedded = !testNativeControls;
        work(() -> {
            // Let the native activity draw before bringing up a WebView. On
            // first use the permission sheet works even with a stalled provider.
            boolean useInterface = embedded && !LocalInterface.recoverNative(this);
            boolean first = launch && !Options.enabled(this,"asked",false);
            if (first) {
                ui(() -> {
                    onboarding = true;
                    home.welcomeBackdrop();
                });
            } else if (useInterface) ui(this::openInterface);
            try {
                Catalog.open(getApplicationContext());
                refresh(restore, false, restoreList);
            } catch (Exception failure) {
                ui(() -> { onboarding = false; home.bind(false); });
                throw failure;
            }
            if (launch) ui(() -> {
                offerLibrary();
                if (!first) return;
                if (prompt == null) finishOnboarding(useInterface);
                else prompt.onDiscoveryClosed(() -> root.post(() -> finishOnboarding(useInterface)));
            });
        });
        if (state == null) accept(getIntent());
    }

    private void finishOnboarding(boolean embedded) {
        if (!onboarding || isDestroyed() || isFinishing()) return;
        onboarding = false;
        if (embedded) openInterface();
        if (frontend == null && player == null && options == null) home.bind(false);
    }

    private void openInterface() {
        if (isFinishing() || isDestroyed() || frontend != null || options != null || player != null) return;
        try {
            if (!LocalInterface.supported(this)) return;
            frontend = new LocalInterface(this,covers,tv);
            root.addView(frontend.view);
            frontend.open();
        } catch (RuntimeException | LinkageError unavailable) {
            if (frontend != null) nativeFallback(frontend);
        }
    }

    void interfaceReady(LocalInterface source) {
        if (source != frontend) return;
        home.suspendArtwork();
        source.view.requestFocus();
    }

    void nativeFallback(LocalInterface source) {
        if(source!=frontend)return;
        frontend=null;
        torrent.clear();
        server.leave();
        root.removeView(source.view);
        source.close();
        if(player!=null)player.layoutControls();
        else {home.setVisibility(View.VISIBLE);home.bind(true);}
    }

    private void offerLibrary() {
        android.content.SharedPreferences prefs = Options.store(this);
        String access = Build.VERSION.SDK_INT >= 33 ? Manifest.permission.READ_MEDIA_VIDEO : Manifest.permission.READ_EXTERNAL_STORAGE;
        boolean granted = checkSelfPermission(access) == PackageManager.PERMISSION_GRANTED ||
                (Build.VERSION.SDK_INT >= 34 && checkSelfPermission(Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED) == PackageManager.PERMISSION_GRANTED);
        if (granted && Options.enabled(this, "autoscan", false)) {
            load(INDEX, null);
            return;
        }
        if (!library.videos.isEmpty() || prefs.getBoolean("asked",false) || !started || player != null) return;
        prefs.edit().putBoolean("asked",true).apply();
        AppPrompt.findVideos(this, () -> {
            prefs.edit().putBoolean("autoscan",true).apply();
            requestIndex();
        });
    }

    void settings() {
        if (options != null || player != null) return;
        facts.cancel();
        home.setDescendantFocusability(android.view.ViewGroup.FOCUS_BLOCK_DESCENDANTS);
        home.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        options = new Options(this, this::closeSettings);
        root.addView(options);
    }

    private void closeSettings() {
        if (options == null) return;
        root.removeView(options);
        options = null;
        home.setDescendantFocusability(android.view.ViewGroup.FOCUS_BEFORE_DESCENDANTS);
        home.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_AUTO);
        home.setVisibility(View.VISIBLE);
        home.bind(true);
    }

    private void immersive() {
        if (Build.VERSION.SDK_INT >= 30) {
            getWindow().setDecorFitsSystemWindows(false);
            WindowInsetsController controller = getWindow().getInsetsController();
            if (controller != null) {
                controller.hide(WindowInsets.Type.systemBars());
                controller.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            }
        } else {
            getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_FULLSCREEN
                    | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                    | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                    | View.SYSTEM_UI_FLAG_LAYOUT_STABLE);
        }
    }

    @Override public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused) immersive();
    }

    @Override protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        if (prompt != null) prompt.dismiss();
        accept(intent);
    }

    private void accept(Intent intent) {
        if (intent != null && Intent.ACTION_VIEW.equals(intent.getAction()) && intent.getData() != null
                && "content".equals(intent.getData().getScheme())) {
            // An exported VIEW intent represents just its own URI.
            load(PICK_VIDEO, new Intent().setData(intent.getData()));
        }
    }

    interface Task { void run() throws Exception; }

    void work(Task task) {
        DISK.execute(() -> {
            try {
                task.run();
            } catch (Exception error) {
                String message = error instanceof SecurityException
                        ? "Access expired. Choose the file or folder again." : "Could not read the local library or file.";
                ui(() -> toast(message));
            }
        });
    }

    private void ui(Runnable action) {
        runOnUiThread(() -> { if (!isFinishing() && !isDestroyed()) action.run(); });
    }

    void toast(String text) {
        if (isDestroyed() || isFinishing() || floating()) return;
        if (frontend != null && frontend.notice(text)) return;
        root.removeCallbacks(hideNotice);
        hideNotice.run();
        notice = home.label(text, tv ? 17 : 15, Design.WHITE, true);
        notice.setMaxLines(4);
        notice.setMaxWidth(Math.round(getResources().getDisplayMetrics().widthPixels * .84f));
        notice.setGravity(android.view.Gravity.CENTER);
        notice.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        notice.setPadding(home.dp(20), home.dp(13), home.dp(20), home.dp(13));
        notice.setBackground(home.rounded(Design.CARD, 22, 0x32ffffff, 1));
        notice.setElevation(home.dp(6));
        root.addView(notice, home.place(Design.WRAP, Design.WRAP,
                android.view.Gravity.TOP | android.view.Gravity.CENTER_HORIZONTAL, 0, tv ? 50 : 64, 0, 0));
        root.postDelayed(hideNotice, 3600);
    }

    private void refresh(long start, boolean keep) throws Exception {
        refresh(start,keep,-1);
    }

    private void refresh(long start, boolean keep, long listId) throws Exception {
        Catalog.Library snapshot = Catalog.read();
        ui(() -> {
            library = snapshot;
            if(frontend!=null)frontend.library();
            Catalog.Video item = snapshot.find(start);
            // Restore the current position. followList checks membership against the new snapshot.
            if (item != null) open(item,false,false,0,listId);
            else if (player == null && frontend==null && !onboarding) home.bind(keep);
        });
    }

    void hideEpisode(Catalog.Video item) {
        work(()->{
            Catalog.hideEpisode(item);
            refresh(0,true);
        });
    }

    void watching(Catalog.Video item,boolean hidden) {
        work(()->{
            Catalog.watching(item,hidden);
            refresh(0,true);
            ui(()->toast(hidden?"Removed from Continue Watching":"Restored to Continue Watching"));
        });
    }

    private boolean canRefreshLibrary() {
        return !importingLibrary() && !changingVideo() && (player==null || player.isPreview())
                && !session.busy() && !server.engaged();
    }

    private void finishRefresh(String message) {
        refreshingLibrary=false;
        if (frontend!=null) frontend.refreshing(false);
        toast(message);
    }

    void refreshLibrary() {
        if (refreshingLibrary) return;
        if (!canRefreshLibrary()) {
            finishRefresh("Finish playback, sharing or scanning before refreshing.");
            return;
        }
        cancelPreview();
        refreshingLibrary=true;
        if (frontend!=null) frontend.refreshing(true);
        Catalog.Library before=library;
        work(()->{
            try {
                LibraryRefresh check=new LibraryRefresh(getApplicationContext());
                JSONArray missing=check.scan(before);
                ui(()->{
                    if (!canRefreshLibrary() || before!=library) {
                        finishRefresh("Library changed. Refresh again.");
                        return;
                    }
                    work(()->{
                        try {
                            JSONArray ids=Catalog.removeMissing(missing);
                            LibraryRefresh.forget(this,ids);
                            for (int i=0;i<ids.length();i++) {
                                long id=ids.getLong(i);
                                thumbnail(()->covers.forget(id));
                            }
                            refresh(0,true);
                            int n=ids.length();
                            String notice=n==0 ? "Library refreshed." : n==1 ? "Removed 1 missing title." :
                                    "Removed "+n+" missing titles.";
                            ui(()->finishRefresh(notice+(check.unavailable ? " Unavailable locations kept." : "")));
                        } catch (Exception error) { ui(()->finishRefresh("Could not refresh the library.")); }
                    });
                });
            } catch (Exception error) { ui(()->finishRefresh("Could not refresh the library.")); }
        });
    }

    void setMetadataId(Catalog.Video item,String value){
        work(()->{
            try{
                // Consent can change while another catalog operation is running.
                if(value!=null&&!Options.enabled(this,"online",false)
                        ||!MovieFacts.sameVideo(item,library.find(item.id))){
                    ui(()->toast("Could not change this title match."));
                    return;
                }
                Catalog.setMetadataId(item.id,value);
                ui(()->facts.retry(item));
                refresh(0,true);
                ui(()->toast(value==null ? "Automatic title matching restored" : "Looking up "+value+"…"));
            }catch(Exception unavailable){
                ui(()->toast("Could not change this title match."));
            }
        });
    }

    void clearArtwork() {
        thumbnail(() -> {
            covers.forget(0);
            Catalog.clearShelves(false);
            ui(() -> toast("Thumbnail cache cleared"));
        });
    }

    void clearLibrary() {
        if (refreshingLibrary || !canRefreshLibrary()) {
            toast("Finish playback, sharing or scanning before clearing the library.");
            return;
        }
        cancelPreview();
        facts.clear();
        refreshingLibrary = true;
        if (frontend != null) frontend.refreshing(true);
        work(() -> {
            try {
                Catalog.clearLibrary();
                // An opt-in launch scan would immediately repopulate the empty library.
                Options.store(this).edit().putBoolean("autoscan", false).apply();
                thumbnail(() -> covers.forget(0));
                refresh(0, false);
                ui(() -> {
                    if (frontend != null) frontend.settingsChanged();
                    finishRefresh("Library cleared. Files remain on your device.");
                });
            } catch (Exception error) {
                ui(() -> finishRefresh("Could not clear the library."));
            }
        });
    }

    void scene(Catalog.Video item, Long position) {
        work(() -> {
            Catalog.scene(item.id,position);
            refresh(0, true);
            ui(() -> toast(position==null ? "Automatic series artwork restored" : "Series artwork saved"));
        });
    }

    void forget(Catalog.Video item) {
        work(() -> {
            Catalog.remove(item);
            thumbnail(()->covers.forget(item.id));
            refresh(0, false);
            ui(() -> toast("Removed from library. The file is still on your device."));
        });
    }

    private boolean available(Intent intent) {
        ComponentName handler = intent.resolveActivity(getPackageManager());
        return handler != null && !handler.getPackageName().equals("com.android.tv.frameworkpackagestubs")
                && !handler.getClassName().endsWith("$DocumentsStub");
    }

    private Intent picker(int choice) {
        boolean folder = choice == PICK_FOLDER;
        Intent intent = new Intent(folder ? Intent.ACTION_OPEN_DOCUMENT_TREE : Intent.ACTION_OPEN_DOCUMENT);
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
        intent.putExtra(Intent.EXTRA_LOCAL_ONLY,true);
        if (!folder) {
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType("*/*");
            if(choice==PICK_VIDEO)intent.putExtra(Intent.EXTRA_MIME_TYPES,new String[]{"video/*","audio/*"});
            intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
        }
        if (!tv || available(intent)) return intent;
        if (!folder) {
            intent.setAction(Intent.ACTION_GET_CONTENT);
            intent.setFlags(intent.getFlags() & ~Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
            if (available(intent)) return intent;
        }
        return null;
    }

    boolean canSaveFrame(){ return available(FrameExport.picker()); }
    boolean canPick(int choice) { return picker(choice) != null; }

    private void transferredSubtitles(long id) {
        work(() -> {
            List<File> files = LocalTracks.list(this);
            ui(() -> {
                if (library.find(id)==null || player!=null && player.item.id!=id) return;
                if (files.isEmpty()) {
                    AppPrompt.confirm(this, "Local subtitles",
                            "Copy SRT, VTT, ASS, SSA or TTML files over USB to this folder, then open this menu again.\n\n"
                                    + LocalTracks.DIRECTORY, null, getString(R.string.close_prompt), false, null);
                } else {
                    String[] names = new String[files.size()];
                    for (int i = 0; i < files.size(); i++) names[i] = files.get(i).getName();
                    AppPrompt.choose(this, "Local subtitles", names, -1, i -> work(() -> {
                        Catalog.attach(id, new JSONArray().put(LocalTracks.track(files.get(i))));
                        JSONArray tracks = Catalog.captions(id);
                        ui(() -> {
                            if (player != null && player.item.id == id) player.replaceTracks(tracks);
                            else if(frontend!=null)frontend.refreshLanguages(id);
                        });
                    }), null);
                }
            });
        });
    }

    void pick(int choice) {
        pick(choice,player==null?0:player.item.id);
    }
    void pick(int choice,long target) {
        if (choice == INDEX) { requestIndex(); return; }
        if (choice == PICK_SUBTITLE) {
            if (target<=0||library.find(target)==null) return;
            subtitleFor = target;
        }
        Intent intent = picker(choice);
        if (intent == null) {
            if (choice == PICK_SUBTITLE) transferredSubtitles(subtitleFor);
            else requestIndex();
            return;
        }
        try {
            startActivityForResult(intent, choice);
            if(choice==PICK_VIDEO || choice==PICK_FOLDER)server.libraryPickerOpened();
        } catch (ActivityNotFoundException error) {
            if (choice == PICK_SUBTITLE) transferredSubtitles(subtitleFor);
            else requestIndex();
        }
    }

    private void requestIndex() {
        String permission = Build.VERSION.SDK_INT >= 33 ? Manifest.permission.READ_MEDIA_VIDEO : Manifest.permission.READ_EXTERNAL_STORAGE;
        if (checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED) load(INDEX, null);
        else if (Build.VERSION.SDK_INT >= 34) {
            requestPermissions(new String[]{permission, Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED}, INDEX);
        } else requestPermissions(new String[]{permission}, INDEX);
    }

    @Override public void onRequestPermissionsResult(int code, String[] names, int[] results) {
        super.onRequestPermissionsResult(code, names, results);
        if (code != INDEX) return;
        for (int access : results) {
            if (access == PackageManager.PERMISSION_GRANTED) { load(INDEX, null); return; }
        }
        Options.store(this).edit().putBoolean("autoscan", false).apply();
        toast("You can still open individual videos.");
    }

    @Override protected void onActivityResult(int code, int result, Intent data) {
        super.onActivityResult(code, result, data);
        if(code==TorrentStream.PICK){
            torrent.picked(result==RESULT_OK?data:null);
            return;
        }
        if (code == LocalServer.PICK) {
            server.picked(result == RESULT_OK ? data : null);
            return;
        }
        if (code==FrameExport.SAVE) {
            frames.finish(result==RESULT_OK&&data!=null?data.getData():null);
            return;
        }
        if (result == RESULT_OK && data != null) load(code, data);
    }

    private void load(int code, Intent data) {
        long target = code == PICK_SUBTITLE ? subtitleFor : 0;
        if (code == PICK_SUBTITLE && target == 0) return;
        if (code == INDEX && scanning) return;
        if (code == INDEX) scanning = true;
        boolean finding = code == INDEX || code == PICK_FOLDER;
        if (finding) {
            libraryImports++;
            if (libraryImports == 1 && frontend != null) frontend.scanning(true);
            if (code == PICK_FOLDER && frontend == null) toast("Looking for videos…");
        }
        work(() -> {
            try {
                Imports files = new Imports(this, tv);
                if (code == INDEX) files.device();
                else if (code == PICK_FOLDER) files.folder(data.getData());
                else files.selected(data, target);
                if (files.count == 0) {
                    ui(() -> toast(target == 0 ? "No available videos found." : "Choose SRT, VTT, ASS, SSA or TTML subtitles."));
                    return;
                }
                if (target != 0) {
                    JSONArray tracks = Catalog.captions(target);
                    ui(() -> {
                        if (player != null && player.item.id == target) player.replaceTracks(tracks);
                        else if(frontend!=null)frontend.refreshLanguages(target);
                    });
                } else refresh(code == PICK_VIDEO ? files.firstId : 0, code == INDEX);
                if (files.temporary) ui(() -> toast("This provider may require you to choose the file again."));
                else if (code != PICK_VIDEO && code != INDEX) ui(() -> toast(files.count + (target == 0 ? " videos indexed" : " subtitles attached")
                        + (files.skipped == 0 ? "" : "   ·   " + files.skipped + " skipped")));
            } finally {
                // Queue completion after refresh() posts the new library to the UI.
                if (finding) ui(() -> {
                    if (code == INDEX) scanning = false;
                    libraryImports--;
                    if (libraryImports == 0 && frontend != null) frontend.scanning(false);
                });
            }
        });
    }

    void play(Catalog.Video item) { open(item, false, false, 0); }
    void restart(Catalog.Video item) { open(item, false, true, 0); }
    void preview(Catalog.Video item) { preview(item, 0); }
    void preview(Catalog.Video item, int bottom) {
        if(item.stream||item.audioOnly||!started||openingVideo||session.busy()||server.engaged()||player!=null&&!player.isPreview()
                ||Options.enabled(this,"low",false)||!Options.enabled(this,"previews",true))return;
        open(item,true,false,bottom);
    }

    void cancelPreview() {
        if(openingVideo)return;
        if(openingPreview){requestId++;openingPreview=false;}
        if(player!=null&&player.isPreview())closePlayer();
    }

    void playList(Catalog.Video item,long listId){open(item,false,true,0,listId);}
    void streamHistory(){if(nativeBrowsing())home.change(HomeScreen.STREAM);}
    boolean changingVideo(){return openingVideo;}
    boolean onScreen(){return started && !isDestroyed() && !isFinishing();}
    boolean inForeground(){return onScreen() && frontend!=null;}
    boolean nativeBrowsing(){
        return started&&frontend==null&&options==null&&!isDestroyed()&&!isFinishing()
                &&(player==null||player.isPreview());
    }

    private void open(Catalog.Video item, boolean preview, boolean restart, int previewBottom) {
        open(item,preview,restart,previewBottom,-1);
    }

    private void open(Catalog.Video item, boolean preview, boolean restart, int previewBottom,long listId) {
        if(item.stream&&(preview||session.busy()||server.engaged())){
            if(!preview)toast("Leave the connected session before streaming.");
            return;
        }
        if(item.stream && frontend==null && !torrent.playing()){
            torrent.openNative(item.id);
            return;
        }
        int streamRequest=torrent.startRequest(item);
        if(item.serverMediaId == 0)server.playerClosed();
        openingPreview=preview;
        openingVideo=!preview;
        // An auto-enter policy belongs to the outgoing player, never the next screen.
        floatingPolicy(false);
        if(!preview)session.opening(item,false);
        int token = ++requestId;
        work(() -> {
            JSONArray tracks;
            JSONObject choices;
            try {
                tracks=preview||item.id==LocalSession.GUEST?new JSONArray():Catalog.captions(item.id);
                choices=item.id==LocalSession.GUEST?new JSONObject():Catalog.choices(item.id,null);
                if(item.stream&&!torrent.restore(item.id,streamRequest)){
                    ui(()->{
                        if(token!=requestId)return;
                        openingPreview=openingVideo=false;
                        // Reopen the saved selection when the proxy cannot
                        // reach it. Direct playback still needs fresh consent.
                        if(frontend!=null&&(player==null||player.isPreview()))
                            frontend.emit(LocalInterface.object("streamReview",item.id));
                        else toast(torrent.hasProxy()?"Open the original stream again on this device.":"Open Stream to set up a proxy or review your torrent.");
                    });
                    return;
                }
            } catch(Exception failure) {
                ui(()->{if(token==requestId)openingPreview=openingVideo=false;});
                throw failure;
            }
            ui(() -> {
                if (token != requestId) return;
                openingPreview=openingVideo=false;
                if(preview||item.id==LocalSession.GUEST)sleepDeadline=0;
                else if(player==null||player.isPreview()) {
                    int minutes=new int[]{0,15,30,45,60,90}[Options.index(this,"sleep",0,6)];
                    sleepDeadline=minutes==0?0:android.os.SystemClock.elapsedRealtime()+minutes*60000L;
                }
                if (player != null) {
                    player.release();
                    root.removeView(player);
                }
                if (options != null) closeSettings();
                if(!preview){
                    facts.cancel();
                    enterPlaybackOrientation();
                }
                home.suspendArtwork();
                covers.inPlayback(true);
                covers.suspend();
                player = new PlayerScreen(this, item, tracks, preview, restart, choices);
                if(floating()&&!player.pipMedia())moveTaskToBack(true);
                if(!preview&&listId>=0)player.followList(listId);
                if(preview)player.previewBottom(previewBottom);
                if(frontend!=null) {
                    root.addView(player,root.indexOfChild(frontend.view));
                    frontend.view.requestFocus();
                } else root.addView(player);
                if(floating()&&player.pipMedia())player.floatingMode(true);
                if (started) player.prepare(true);
                else canResume = true;
            });
        });
    }

    void finishedPlayback(){
        covers.inPlayback(false);
        floatingPolicy(false);
        if(floating())moveTaskToBack(true);
    }

    void closePlayer() {
        sleepDeadline=0;
        requestId++;
        openingPreview=openingVideo=false;
        boolean sample=player!=null&&player.isPreview();
        boolean fromServer=player!=null&&player.item.serverMediaId>0;
        if(!sample)session.end();
        torrent.stop();
        server.playerClosed();
        floatingPolicy(false);
        if(floating())moveTaskToBack(true);
        if (player == null) return;
        player.release();
        root.removeView(player);
        player = null;
        covers.inPlayback(false);
        canResume = false;
        if(!sample)leavePlaybackOrientation();
        if(frontend!=null) {
            frontend.playback(null);
            frontend.view.requestFocus();
        } else home.setVisibility(View.VISIBLE);
        if(frontend==null||(!sample&&!fromServer))work(() -> refresh(0, true));
    }

    @androidx.annotation.ChecksSdkIntAtLeast(api = 26)
    boolean canFloat() {
        return Build.VERSION.SDK_INT >= 26 && getPackageManager()
                .hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE);
    }

    boolean floating() {
        return Build.VERSION.SDK_INT >= 26 && isInPictureInPictureMode();
    }

    boolean hasPlaybackForPip() {
        return onScreen() && options==null && !openingPreview && !openingVideo
                && player!=null && player.pipReady();
    }

    void floatingPolicy(boolean play) {
        if (Build.VERSION.SDK_INT<31 || !canFloat()) return;
        android.app.PictureInPictureParams.Builder params=new android.app.PictureInPictureParams.Builder();
        if (play && hasPlaybackForPip() && Options.enabled(this,"autoPip",false)) {
            android.graphics.Rect area=new android.graphics.Rect();
            if(player.getGlobalVisibleRect(area))params.setSourceRectHint(area);
            if(!tv)params.setAspectRatio(new android.util.Rational(16,9));
            params.setAutoEnterEnabled(true);
        } else params.setAutoEnterEnabled(false);
        try {setPictureInPictureParams(params.build());} catch(IllegalStateException|IllegalArgumentException ignored){ }
    }

    void floatVideo() {
        if (!hasPlaybackForPip() || !canFloat() || floating()) return;
        try {
            android.app.PictureInPictureParams.Builder params=new android.app.PictureInPictureParams.Builder();
            android.graphics.Rect area=new android.graphics.Rect();
            if(player.getGlobalVisibleRect(area))params.setSourceRectHint(area);
            if(!tv)params.setAspectRatio(new android.util.Rational(16,9));
            if (enterPictureInPictureMode(params.build())) return;
        } catch (IllegalStateException | IllegalArgumentException | SecurityException ignored) { }
        toast("Picture-in-picture is unavailable");
    }

    @Override public void onPictureInPictureModeChanged(boolean enabled, Configuration newConfig) {
        super.onPictureInPictureModeChanged(enabled,newConfig);
        if(frontend!=null)frontend.view.setVisibility(enabled?View.INVISIBLE:View.VISIBLE);
        if(enabled&&(player==null||!player.pipMedia())){
            floatingPolicy(false);
            moveTaskToBack(true);
            return;
        }
        if (player != null) {
            if (enabled) player.foregroundPlayback();
            player.floatingMode(enabled);
            if(!enabled&&!player.isPreview())enterPlaybackOrientation();
            if(!enabled)player.publish();
        }
    }

    @Override public void onConfigurationChanged(Configuration config) {
        super.onConfigurationChanged(config);
        if(frontend!=null)frontend.emit(LocalInterface.object("systemDark",frontend.systemDark()));
        immersive();
        if (player != null) {
            if (floating()) player.floatingMode(true);
            else player.layoutControls();
        }
        else if (options != null) {
            root.removeView(options);
            options = null;
            settings();
        } else if (onboarding) home.welcomeBackdrop();
        else if(frontend==null)home.bind(true);
    }

    static String transportKey(int key) {
        switch (key) {
            case KeyEvent.KEYCODE_MEDIA_NEXT: return "MediaTrackNext";
            case KeyEvent.KEYCODE_MEDIA_PREVIOUS: return "MediaTrackPrevious";
            case KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE:
            case KeyEvent.KEYCODE_HEADSETHOOK: return "MediaPlayPause";
            case KeyEvent.KEYCODE_MEDIA_PLAY: return "MediaPlay";
            case KeyEvent.KEYCODE_MEDIA_PAUSE: return "MediaPause";
            case KeyEvent.KEYCODE_MEDIA_FAST_FORWARD: return "MediaFastForward";
            case KeyEvent.KEYCODE_MEDIA_REWIND: return "MediaRewind";
            default: return null;
        }
    }

    @Override public boolean dispatchKeyEvent(KeyEvent event) {
        if (frontend!=null) {
            if(frontend.key(event))return true;
            String key=transportKey(event.getKeyCode());
            if(player!=null&&!player.isPreview()&&key!=null){
                // Dispatch once through the same lock and room policy as the
                // on-screen transport. Only a Watch Party follows a host clock.
                if(openingVideo||(session.guest()&&!session.canControl())||event.getAction()!=KeyEvent.ACTION_DOWN
                        ||event.getRepeatCount()!=0)return true;
                if(floating())player.key(event);
                else frontend.emit(LocalInterface.object("key",key));
                return true;
            }
            return super.dispatchKeyEvent(event);
        }
        if (player != null && player.key(event)) return true;
        return super.dispatchKeyEvent(event);
    }

    private void back() {
        // The activity can still have the window focus during a dialog's
        // first frame. In that window Back belongs to the open prompt.
        if (prompt != null) { prompt.back(); return; }
        if(frontend!=null) { frontend.back(); return; }
        if (player != null) {
            if (!player.back()) closePlayer();
        } else if (options != null) options.close();
        else if (!home.back()) finish();
    }

    @Override public boolean onKeyUp(int keyCode, KeyEvent event) {
        // Newer devices dispatch Back through the platform callback registered in onCreate.
        if (Build.VERSION.SDK_INT < 33 && keyCode == KeyEvent.KEYCODE_BACK) {
            if (!event.isCanceled()) back();
            return true;
        }
        return super.onKeyUp(keyCode, event);
    }

    @Override protected void onStart() {
        super.onStart();
        started = true;
        torrent.background(false);
        if (player != null) {
            player.prepare(canResume);
            player.foregroundPlayback();
        }
    }

    @Override protected void onResume() {
        super.onResume();
        if(frontend!=null)frontend.emit(LocalInterface.object("systemMotionOff",!DiscoveryMotion.systemEnabled(this)));
        root.post(facts::resumed);
        root.post(server::resumed);
        if (PlaybackService.owns(player)) player.foregroundPlayback();
        if (player != null && canResume) player.resumePlayback();
        canResume = false;
    }

    @Override protected void onPause() {
        cancelPreview();
        if (player != null && !floating()) {
            boolean continuing = keepAudioInBackground() && PlaybackService.begin(this, player);
            canResume = !continuing && !keepRoomClock() && player.suspendPlayback();
        }
        super.onPause();
    }

    // A joined party needs its clock even when the host's display is
    // locked. Keep only the approved player. Unrelated films still follow
    // their usual background preference and the room's Stop ends the lease.
    boolean keepRoomClock() {
        return player != null && !openingVideo && !isFinishing() && !isChangingConfigurations()
                && (session.connectedInBackground() || server.keepsClock(player.item.id));
    }

    // A notification can stop a room without bringing the task to the front.
    // Let closePlayer/leave finish before checking whether this decoder is
    // still here. A normal audio notification or a newer room retains it.
    void roomClockStopped() {
        PlayerScreen owner = player;
        if (owner == null || started || isFinishing() || isDestroyed()) return;
        root.post(() -> {
            if (started || player != owner || isFinishing() || isDestroyed() || floating()
                    || PlaybackService.owns(owner) || keepRoomClock()) return;
            canResume = owner.suspendPlayback() || canResume;
            owner.release();
            torrent.background(true);
        });
    }

    private boolean keepAudioInBackground() {
        return player != null && !openingVideo && !isFinishing() && !isChangingConfigurations()
                && player.audioRequested() && Options.enabled(this,"backgroundAudio",true)
                && (!session.busy() || session.connectedInBackground())
                && (!server.engaged() || server.playbackTicket(player.item.serverMediaId) > 0);
    }

    @Override public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        if (covers != null) covers.trimMemory();
        if (facts != null) facts.trimMemory();
    }

    @Override protected void onStop() {
        started = false;
        boolean pip=floating();
        boolean backgroundAudio = !pip && !isFinishing() && (PlaybackService.owns(player) || keepRoomClock());
        if (backgroundAudio) player.enterBackgroundAudio();
        if (!pip && !backgroundAudio) server.background();
        // Only suspend the reader if neither PiP nor background audio still needs it.
        if(!pip&&!backgroundAudio&&!(server.casting()&&server.connectedInBackground())&&!session.connectedInBackground())torrent.background(true);
        // Android may call onStop while the task is in PiP. Keep the decoder
        // and received-media ticket alive for the floating window.
        if(!pip&&!backgroundAudio&&!session.connectedInBackground()){
            if(session.guest())closePlayer();
            else if(session.busy())session.end();
        }
        if (player != null && !pip && !backgroundAudio) {
            canResume = player.suspendPlayback() || canResume;
            player.release();
        }
        if (covers != null) covers.trimMemory();
        if (facts != null) facts.trimMemory();
        super.onStop();
    }

    @Override protected void onSaveInstanceState(Bundle out) {
        if (player != null&&!player.isPreview()&&player.item.id!=LocalSession.GUEST) {
            out.putLong("watch",player.item.id);
            out.putLong("watchList",player.activeListId());
        }
        out.putLong("subtitleFor", subtitleFor);
        super.onSaveInstanceState(out);
    }

    @Override protected void onDestroy() {
        if (prompt != null) prompt.dismiss();
        root.removeCallbacks(hideNotice);
        server.leave();
        torrent.clear();
        torrent.stop();
        session.end();
        if (player != null) player.release();
        if(frontend!=null){ root.removeView(frontend.view);frontend.close();frontend=null; }
        frames.finish(null);
        facts.close();
        covers.close();
        super.onDestroy();
    }
}
