package org.openplayer.app;

import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.pm.ProviderInfo;
import android.content.pm.ResolveInfo;
import android.net.Uri;
import android.os.CancellationSignal;
import android.os.Handler;
import android.os.Looper;
import android.os.Process;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.IOException;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import android.os.ParcelFileDescriptor;

/** One opt-in server or client. No library writes or Watch Party clock. */
final class LocalServer implements SharingService.Link {
    static final int PICK = 15;
    private static final ExecutorService FILES = Executors.newSingleThreadExecutor();
    private static final ExecutorService CONNECT = Executors.newSingleThreadExecutor();
    private final MainActivity activity;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final Runnable pulse = this::poll;
    private final Runnable pickerDeadline = this::leave;
    private boolean openingLibrary;
    private final HashMap<Integer, Long> positions = new HashMap<>();
    private final ArrayList<ServerFolder> shared = new ArrayList<>();
    private ArrayList<ServerFolder> staged = new ArrayList<>();
    private int nextFolder = 1, selected;
    private volatile int discovery;
    private long ticket, castSource;
    private NativeCast nativeCast;
    private NativeShare nativeShare;
    void shareScreen(boolean allowDiscovery){
        if(nativeShare==null)nativeShare=new NativeShare(activity,this);
        nativeShare.open(allowDiscovery);
    }
    boolean casting(){ return castSource>0; }
    boolean muteSender(long id){
        return id==castSource && casting() && managing() && active.optBoolean("senderMuted");
    }
    void castScreen(){
        if(nativeCast==null) nativeCast=new NativeCast(activity,this);
        nativeCast.open();
    }
    void castTitle(Catalog.Video video){
        if(nativeCast==null) nativeCast=new NativeCast(activity,this);
        nativeCast.title(video);
    }
    private boolean picking, pickingFile, scanning, hosting, committing;
    private final HashMap<Integer,ParcelFileDescriptor> previews=new HashMap<>();
    private final Object decoder=new Object();
    private CancellationSignal loading;
    private JSONObject active;
    private JSONArray rooms;
    private JSONObject roomModes;
    private String message;

    LocalServer(MainActivity activity) { this.activity = activity; }

    boolean engaged() { return ticket != 0 || picking || scanning || loading != null || !staged.isEmpty(); }
    boolean needsMulticast() { return scanning || hosting; }
    @Override public boolean guest() { return active != null && !hosting; }
    @Override public String notificationTitle() {
        return guest() ? "Connected to Open Player" : casting() ? "Casting" : "Local Share";
    }
    boolean keepsClock(long id) { return connectedInBackground() && casting() && castSource == id; }
    @Override public boolean hasPeerOrCode() {
        return active != null && (guest() || active.optInt("members") > 0
                || active.optString("code","").length() == 8);
    }
    boolean connectedInBackground() { return active != null && SharingService.owns(this); }
    private boolean managing() { return hosting && active != null && ticket > 0; }
    private boolean editing() { return picking || loading != null || committing; }
    long playbackTicket() { return playbackTicket(selected); }
    long playbackTicket(int id) { return guest() && id > 0 && id == selected ? ticket : 0; }
    // Closing the player returns to the active Cast/Share menu. Disconnect is explicit.
    void playerClosed() { selected = 0; }

    void remember(int id, long position) {
        if (!guest() || entry(active.optJSONArray("items"), id) == null) return;
        if (position > 0) positions.put(id, position);
        else positions.remove(id);
    }

    byte[] preview(int id) {
        synchronized(decoder){
            ParcelFileDescriptor copy;
            synchronized(previews){
                ParcelFileDescriptor grant=previews.get(id);
                if(grant==null)return null;
                try{copy=grant.dup();}catch(Exception unavailable){return null;}
            }
            try(ParcelFileDescriptor fd=copy){
                byte[] bytes=ReviewImage.from(fd);
                synchronized(previews){return previews.containsKey(id)?bytes:null;}
            }catch(Exception invalid){return null;}
        }
    }

    JSONObject status() {
        synchronized(previews){
            previews.clear();
            if(!editing()&&(ticket==0||managing()))ServerFolder.authorize(staged,previews);
        }
        if (active != null) {
            try {
                active.put("message", message);
                if (managing()) {
                    if(casting())active.put("castSourceId",castSource);
                    active.put("folders", ServerFolder.descriptions(shared));
                    active.put("adding", editing());
                    active.put("pending", staged.isEmpty() ? null : LocalInterface.object(
                            "folder", ServerFolder.descriptions(staged).optJSONObject(0),
                            "items", ServerFolder.review(staged)));
                }
            } catch (JSONException ignored) { }
            return active;
        }
        return LocalInterface.object("role", "off", "connecting", ticket != 0 || picking || loading != null,
                "scanning", scanning, "rooms", rooms, "roomModes", roomModes,
                "items", staged.isEmpty() ? null : ServerFolder.review(staged),
                "folders", staged.isEmpty() ? null : ServerFolder.descriptions(staged), "message", message,
                "episodeReview", episodeReview());
    }

    private void publish() {
        if (activity.frontend != null) activity.frontend.emit(LocalInterface.object("server", status()));
        else {
            if(nativeCast!=null)nativeCast.changed();
            if(nativeShare!=null)nativeShare.changed();
        }
    }

    private void notice(String text) {
        message = text;
        publish();
    }

    private boolean available() {
        if (!activity.onScreen() || ticket != 0 || picking || scanning || loading != null) return false;
        if (activity.session.busy()) {
            notice("Leave Watch Party before using Local Server.");
            return false;
        }
        return true;
    }

    static Intent picker() {
        return new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                .putExtra(Intent.EXTRA_LOCAL_ONLY, true);
    }

    void pick(){pick(false);}
    void pick(boolean single) {
        if(casting())return;
        if (managing()) {
            if (!activity.onScreen() || editing() || !staged.isEmpty()) return;
        } else if (!available()) return;
        if (ServerFolder.count(shared) + ServerFolder.count(staged) >= ServerFolder.MAX_FILES) {
            notice(ServerFolder.TOO_LARGE);
            return;
        }
        activity.cancelPreview();
        if (activity.player != null || activity.changingVideo()) return;
        stopScan();
        // A TV with no tree picker must never fall back to a device scan.
        Intent intent = single?new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*")
                .addCategory(Intent.CATEGORY_OPENABLE).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                .putExtra(Intent.EXTRA_LOCAL_ONLY,true)
                .putExtra(Intent.EXTRA_MIME_TYPES,new String[]{"video/*","audio/*","application/x-matroska"}):picker();
        pickingFile=single;
        try {
            for (ResolveInfo match : activity.getPackageManager().queryIntentActivities(intent,
                    PackageManager.MATCH_SYSTEM_ONLY | PackageManager.MATCH_DEFAULT_ONLY)) {
                ActivityInfo info = match.activityInfo;
                if (info == null || !info.exported || "com.android.tv.frameworkpackagestubs".equals(info.packageName)
                        || info.name.endsWith("$DocumentsStub")) continue;
                picking = true;
                activity.startActivityForResult(intent.setClassName(info.packageName, info.name), PICK);
                notice(null);
                return;
            }
        } catch (RuntimeException unavailable) {
            picking = false;
        }
        notice(single?"No system file picker. Choose a downloaded title from your library.":
                "This device has no system folder picker. You can still connect to another server.");
    }

    void shareTitle(Catalog.Video video) {
        if (!available() || casting()) return;
        if (!staged.isEmpty()) {
            notice("Finish reviewing the previous selection first.");
            return;
        }
        if (video == null || video.stream || video.id <= 0 || video.id == LocalSession.GUEST
                || activity.library.find(video.id) == null || activity.changingVideo()
                || activity.player != null && !activity.player.isPreview()) {
            notice("Choose a local title when playback is ready.");
            return;
        }
        activity.cancelPreview();
        review(null,true,activity.library.find(video.id));
    }

    void shareEpisodes(JSONArray ids) {
        if (!available() || !staged.isEmpty() || activity.changingVideo()
                || activity.player != null && !activity.player.isPreview()) return;
        if (ids == null || ids.length() == 0 || ids.length() > ServerFolder.MAX_FILES) {
            notice("Select between one and 128 episodes.");
            return;
        }
        ArrayList<Catalog.Video> selected = new ArrayList<>();
        java.util.Set<Long> unique = new java.util.HashSet<>();
        String title = null;
        for (int i=0; i<ids.length(); i++) {
            Object raw = ids.opt(i);
            long id = raw instanceof Integer || raw instanceof Long ? ((Number)raw).longValue() : 0;
            Catalog.Video video = id>0 && id!=LocalSession.GUEST && unique.add(id) ? activity.library.find(id) : null;
            if (video == null || video.episode < 0 || video.stream || video.audioOnly || video.hidden
                    || title != null && !title.equalsIgnoreCase(video.title)) {
                notice("Choose available local episodes from one series.");
                return;
            }
            title = video.title;
            selected.add(video);
        }
        activity.cancelPreview();
        CancellationSignal request = new CancellationSignal();
        loading = request;
        int folderId = nextFolder++;
        notice("Checking selected episodes.");
        FILES.execute(() -> {
            try {
                ServerFolder batch = ServerFolder.readEpisodes(activity.getContentResolver(), selected, folderId, request);
                main.post(() -> {
                    if (loading != request) { batch.close(); return; }
                    loading = null;
                    staged.add(batch);
                    notice(null);
                });
            } catch (Exception invalid) {
                main.post(() -> {
                    if (loading != request) return;
                    loading = null;
                    notice(invalid instanceof ServerFolder.SelectionError ? invalid.getMessage() :
                            "Could not read every selected episode. Nothing was added.");
                });
            }
        });
    }

    void picked(Intent result) {
        if (!picking) return;
        picking = false;
        if (result == null) { notice(pickingFile?"No file selected.":null); return; }
        final boolean single=pickingFile;
        Uri tree = result.getData();
        boolean valid=single ? ServerFolder.documentId(tree)!=null || ServerFolder.mediaDocument(tree) : ServerFolder.rootId(tree)!=null;
        ProviderInfo provider = valid ? activity.getPackageManager().resolveContentProvider(tree.getAuthority(), 0) : null;
        if (provider == null || provider.applicationInfo == null
                || (provider.applicationInfo.flags & (ApplicationInfo.FLAG_SYSTEM | ApplicationInfo.FLAG_UPDATED_SYSTEM_APP)) == 0
                || (result.getFlags() & Intent.FLAG_GRANT_READ_URI_PERMISSION) == 0
                || activity.checkUriPermission(tree, Process.myPid(), Process.myUid(), Intent.FLAG_GRANT_READ_URI_PERMISSION)
                        != PackageManager.PERMISSION_GRANTED) {
            notice(single?ServerFolder.LOCAL_FILE:ServerFolder.LOCAL_ONLY);
            return;
        }
        review(tree,single,null);
    }

    private void review(Uri tree, boolean single, Catalog.Video video) {
        // No persistable permission, no catalog import, and no stored content URI.
        CancellationSignal request = new CancellationSignal();
        loading = request;
        List<ServerFolder> previous = new ArrayList<>(shared);
        previous.addAll(staged);
        int id = nextFolder++;
        notice(single?"Checking the selected file…":"Checking the selected folder…");
        FILES.execute(() -> {
            try {
                ServerFolder folder = video!=null?ServerFolder.readTitle(activity.getContentResolver(),video,id,previous,request)
                        :single?ServerFolder.readFile(activity.getContentResolver(),tree,id,previous,request)
                        :ServerFolder.read(activity.getContentResolver(), tree, id, previous, request);
                main.post(() -> {
                    if (loading != request) { folder.close(); return; }
                    loading = null;
                    staged.add(folder);
                    notice(null);
                    if(video!=null&&activity.frontend==null&&activity.onScreen()){
                        if(nativeShare==null)nativeShare=new NativeShare(activity,this);
                        nativeShare.reviewTitle(video,ServerFolder.review(staged).optJSONObject(0).optLong("reviewId"));
                    }
                });
            } catch (Exception error) {
                String reason = error instanceof ServerFolder.SelectionError ? error.getMessage()
                        : single && error instanceof SecurityException ? "File access expired. Choose the file again."
                        : single && error instanceof java.io.FileNotFoundException ? "File not found. Choose it from this device."
                        : single?"Could not read this file. Check storage access and try again."
                        : "Could not read the complete folder. Select a smaller local folder and try again.";
                main.post(() -> {
                    if (loading != request) return;
                    loading = null;
                    notice(reason);
                    if(video!=null&&activity.frontend==null&&activity.onScreen())activity.toast(reason);
                });
            }
        });
    }

    void editReview(long id,boolean only){
        if(editing()||id<=0||ticket!=0&&!managing()||episodeReview())return;
        if(ServerFolder.edit(staged,id,only))notice(null);
    }

    void unshare(long id){
        if(id<=0||id>Integer.MAX_VALUE||!managing()||editing())return;
        for(int i=0;i<shared.size();i++){
            int[] media=ServerFolder.mediaIds(shared,active.optJSONArray("items"),i);
            if(media==null)return;
            for(int n=0;n<media.length;n++){
                if(id!=media[n])continue;
                if(media.length==1){remove(shared.get(i).id);return;}
                if(LocalSession.removeServerMedia(ticket,new int[]{media[n]})){
                    shared.get(i).forgetShared(n);
                    message=null;
                }else message="Could not stop sharing this file.";
                refresh();
                return;
            }
        }
    }

    void remove(long id) {
        if (editing()) return;
        if (managing()) {
            for (int i = 0; i < shared.size(); i++) {
                if (shared.get(i).id != id) continue;
                if (shared.size() == 1) { leave(); return; }
                int[] ids = ServerFolder.mediaIds(shared, active.optJSONArray("items"), i);
                if (ids != null && LocalSession.removeServerMedia(ticket, ids)) {
                    shared.remove(i);
                    message = null;
                } else message = "Could not remove this folder. Check the shared files.";
                refresh();
                return;
            }
            return;
        }
        if (ticket != 0) return;
        for (int i = 0; i < staged.size(); i++) {
            if (staged.get(i).id == id) {
                staged.remove(i).close();
                notice(null);
                return;
            }
        }
    }

    private boolean reviewing(long id) {
        return managing() && !editing() && staged.size() == 1 && staged.get(0).id == id;
    }

    void discard(long id) {
        if (!reviewing(id)) return;
        close(staged);
        notice(null);
    }

    void add(long id) {
        if (!reviewing(id) || !activity.onScreen()) return;
        // Hand off ownership until Rust finishes duplicating the descriptors.
        // A concurrent stop may clear this session, but cannot reuse those FDs.
        final long key = ticket;
        final ArrayList<ServerFolder> batch = staged;
        staged = new ArrayList<>();
        committing = true;
        notice(null);
        CONNECT.execute(() -> {
            boolean added;
            try {
                added = LocalSession.addServerMedia(key, ServerFolder.descriptors(batch),
                        ServerFolder.items(batch).toString());
            } catch (RuntimeException invalid) {
                added = false;
            }
            final boolean success = added;
            if (success) for (ServerFolder folder : batch) folder.close();
            main.post(() -> {
                if (key != ticket || !managing()) { close(batch); return; }
                committing = false;
                if (success) shared.addAll(batch);
                else {
                    staged = batch;
                    message = "Could not add this folder. Review the files or discard it.";
                }
                refresh();
            });
        });
    }

    void kick(long id) {
        if (!managing() || id <= 0 || id > Integer.MAX_VALUE) return;
        message = LocalSession.kickServerDevice(ticket, (int)id) ? null : "Device already disconnected.";
        refresh();
    }

    void cancelCode() {
        if (!managing()) return;
        message = LocalSession.cancelServerCode(ticket) ? null : "Pairing code is no longer active.";
        refresh();
    }

    void clear() {
        if (active == null) leave();
    }

    private static void close(List<ServerFolder> folders) {
        for (ServerFolder folder : folders) folder.close();
        folders.clear();
    }

    void scan() {
        if (!available() || !staged.isEmpty()) return;
        activity.cancelPreview();
        if (activity.player != null || activity.changingVideo()) return;
        int run = ++discovery;
        scanning = true;
        rooms = new JSONArray();
        roomModes = null;
        activity.session.multicast();
        notice(null);
        LocalSession.scanAsync(() -> {
            if (discovery != run) return;
            JSONObject result;
            try { result = new JSONObject(LocalSession.scanServers()); }
            catch (Exception unavailable) { result = LocalInterface.object("unavailable", true); }
            JSONObject data = result;
            main.post(() -> {
                if (discovery != run) return;
                scanning = false;
                activity.session.multicast();
                rooms = data.optJSONArray("rooms");
                if (rooms == null) rooms = new JSONArray();
                // Native local discovery supplies only validated fixed Cast modes.
                // These values are cosmetic and never consulted when connecting.
                roomModes = data.optJSONObject("roomModes");
                notice(data.optBoolean("unavailable") ? "Connect both devices to the same Wi-Fi and try again." : null);
            });
        });
    }

    private void stopScan() {
        discovery++;
        scanning = false;
        rooms = null;
        roomModes = null;
        activity.session.multicast();
    }

    private boolean episodeReview() {
        for (ServerFolder folder : staged) if (folder.episodeBatch()) return true;
        return false;
    }

    void startEpisodes(JSONArray reviews) {
        if (!available()) return;
        JSONArray captured = ServerFolder.review(staged);
        if (staged.size() != 1 || !episodeReview() || reviews == null || reviews.length() == 0 || reviews.length() != captured.length()) {
            notice("Selection changed. Review the chosen episodes again.");
            return;
        }
        for (int i=0; i<reviews.length(); i++) {
            Object id = reviews.opt(i);
            if (!(id instanceof Integer || id instanceof Long)
                    || ((Number)id).longValue() != captured.optJSONObject(i).optLong("reviewId")) {
                notice("Selection changed. Review the chosen episodes again.");
                return;
            }
        }
        connect(null);
    }

    private boolean reviewingTitle(long review) {
        JSONArray items = ServerFolder.review(staged);
        return review>0 && !episodeReview() && staged.size()==1 && items.length()==1 && items.optJSONObject(0).optLong("reviewId")==review;
    }

    void cancelTitle(long review) {
        if(ticket==0 && !editing() && reviewingTitle(review)) clear();
    }

    void startTitle(long review) {
        if (!available()) return;
        if (!reviewingTitle(review)) {
            notice("Selection changed. Choose the title again.");
            return;
        }
        start();
    }

    void start() {
        if (!available()) return;
        if (episodeReview()) { notice("Review the chosen episodes before starting."); return; }
        if (staged.isEmpty()) { notice("Choose a folder and review the titles first."); return; }
        connect(null);
    }

    void join(String room, String code) {
        if (!available() || !staged.isEmpty()) return;
        if (rooms != null && room.matches("[A-F0-9]{6}") && code.matches("[0-9]{8}")) {
            for (int index = 0; index < rooms.length(); index++) {
                if (room.equals(rooms.optString(index))) {
                    connect(room + "/" + code);
                    return;
                }
            }
        }
        notice("Choose a nearby server and enter its eight-digit code.");
    }

    void mirror() {
        try {
            activity.startActivity(new android.content.Intent(android.provider.Settings.ACTION_CAST_SETTINGS));
        } catch (android.content.ActivityNotFoundException | SecurityException unsupported) {
            activity.toast("Screen mirroring is unavailable on this device.");
        }
    }

    private boolean castPlayer(PlayerScreen owner) {
        return active != null && activity.player == owner && !activity.changingVideo() && !owner.isPreview()
                && (casting() && owner.item.id == castSource || guest() && selected == 1 && owner.item.serverMediaId == 1);
    }

    void transport(PlayerScreen owner, boolean paused) {
        if (castPlayer(owner)) LocalSession.castPause(ticket, paused);
    }

    void seek(PlayerScreen owner, long position) {
        if (castPlayer(owner)) LocalSession.castSeek(ticket, position);
    }

    void follow(String room,long device) {
        if(!casting() || !managing() || !room.equals(active.optString("room")))return;
        if(!LocalSession.followCast(ticket,room,device)){
            activity.toast("This screen is not playing yet.");
            return;
        }
        refresh();
    }

    void cast(long id, boolean details, boolean audioOnly) {
        if (!available() || !staged.isEmpty()) return;
        Catalog.Video source=details?activity.library.find(id):activity.player==null?null:activity.player.item;
        if(source==null || id<=0 || id==LocalSession.GUEST || source.id!=id
                || source.serverMediaId!=0 || (source.stream ? details || activity.player.streamForSharing(id)==0
                        : !("content".equals(source.uri.getScheme())||"file".equals(source.uri.getScheme())))
                || activity.changingVideo() || details&&activity.player!=null&&!activity.player.isPreview()){
            notice("Choose a title when playback is ready.");return;
        }
        if(audioOnly&&!source.audioOnly){notice("To stream only the audio from a movie, cast from Windows.");return;}
        long start=details?(source.finished||source.position>=source.duration?0:Math.max(0,source.position))
                :activity.player.castPosition(id);
        if(start<0){notice("Wait for playback to start.");return;}
        connect(null,source,start,audioOnly||source.audioOnly);
    }

    private void connect(String invite) { connect(invite,null,0,false); }
    private void connect(String invite,Catalog.Video source,long start,boolean audioOnly) {
        activity.cancelPreview();
        if ((source==null && activity.player != null) || activity.changingVideo()) {
            notice("Wait for playback to finish opening, then try again.");
            return;
        }
        final long stream=source!=null&&source.stream&&activity.player!=null?
                activity.player.streamForSharing(source.id):0;
        if(source!=null&&source.stream&&stream==0){notice("Play the stream before casting.");return;}
        final long key = LocalSession.reserve();
        if (key <= 0) { notice("Local Server is unavailable."); return; }
        ticket = key;
        hosting = invite == null;
        castSource=source!=null?source.id:0;
        activity.session.multicast();
        notice(null);
        // The worker owns all FDs until JNI has duplicated the entire batch.
        // A concurrent leave invalidates the ticket without closing a borrowed FD.
        ArrayList<ServerFolder> batch = staged;
        staged = new ArrayList<>();
        CONNECT.execute(() -> {
            try {
                String response;
                if (stream>0){
                    response=LocalSession.hostStream(key,stream,source.label(),start,audioOnly,false);
                } else if (source!=null){
                    try(ParcelFileDescriptor fd=activity.getContentResolver().openFileDescriptor(source.uri,"r")){
                        if(fd==null)throw new IOException();
                        response=LocalSession.hostCast(key,fd.getFd(),source.label(),start,audioOnly);
                    }
                } else response = invite == null
                        ? LocalSession.hostServer(key, ServerFolder.descriptors(batch), ServerFolder.items(batch).toString())
                        : LocalSession.joinServer(key, invite);
                if (response == null) throw new IOException();
                JSONObject data = new JSONObject(response);
                if (!data.optBoolean("server") || !(invite == null ? "host" : "guest").equals(data.optString("role"))
                        || data.getJSONArray("items").length() < 1
                        || data.getJSONArray("items").length() > ServerFolder.MAX_FILES) throw new IOException();
                for (ServerFolder folder : batch) folder.close();
                main.post(() -> {
                    if (key != ticket) return;
                    rooms = null;
                    roomModes = null;
                    if (hosting) shared.addAll(batch);
                    if(source!=null&&activity.player!=null&&activity.player.item==source&&!activity.changingVideo())
                        activity.player.pauseForCast();
                    update(data);
                    if (!SharingService.begin(activity,this))
                        notice("Keep Open Player open while sharing on this device.");
                    main.postDelayed(pulse, 800);
                });
            } catch (Exception failed) {
                main.post(() -> {
                    if (key != ticket) { close(batch); return; }
                    LocalSession.leave(key);
                    ticket = 0;
                    hosting = false;
                    castSource=0;
                    activity.session.multicast();
                    staged = batch;
                    notice(source!=null?"Could not cast. Check your Wi-Fi and the video.":invite == null ? "Could not start sharing. Check your Wi-Fi and try again."
                            : "Could not connect. Check the server and ask for a fresh code.");
                });
            }
        });
    }

    private void update(JSONObject data) {
        data.remove("server");
        boolean joined=active==null;
        boolean connected=NativeCast.connected(active);
        active = data;
        if(activity.player!=null)activity.player.refreshCastAudio();
        SharingService.changed(this);
        if (guest()) {
            JSONArray items = data.optJSONArray("items");
            JSONObject first=entry(items,1);
            if (joined && first!=null && first.has("castAt")) positions.put(1,first.optLong("castAt",0));
            positions.keySet().removeIf(id -> entry(items, id) == null);
            if (selected > 0 && entry(items, selected) == null) {
                activity.closePlayer();
                message = "The host stopped sharing this file.";
            }
        }
        publish();
        if(activity.frontend==null&&!connected&&NativeCast.connected(data)&&activity.onScreen()){
            NativeCast.feedback(activity);
        }
    }

    void renew() {
        if (!managing()) return;
        message = null;
        LocalSession.issue(ticket);
        refresh();
    }

    private void refresh() {
        main.removeCallbacks(pulse);
        poll(true);
    }

    private void poll() { poll(false); }

    private void poll(boolean force) {
        if (active == null) return;
        // The addition callback publishes the new directory and its catalogue
        // together. Never show a server row without the corresponding folder.
        if (committing) { main.postDelayed(pulse, 800); return; }
        try {
            String change = LocalSession.pollServer(ticket, force ? -1 : active.optLong("changes", -1));
            if (change == null) throw new IOException();
            if (!change.isEmpty()) update(new JSONObject(change));
            PlayerScreen owner=activity.player;
            boolean here=owner!=null&&!activity.changingVideo()&&!owner.isPreview()&&
                    (casting()&&owner.item.id==castSource || guest()&&selected==1&&owner.item.serverMediaId==1
                    &&active.optJSONArray("items").getJSONObject(0).has("castAt"));
            if(here)owner.castTick(ticket);
            main.postDelayed(pulse, here ? (guest() ? 140 : 400) : 800);
        } catch (Exception stopped) {
            leave();
            notice("Local Server disconnected.");
        }
    }

    static JSONObject entry(JSONArray items, int id) {
        if (items == null || id <= 0) return null;
        for (int i = 0; i < items.length(); i++) {
            JSONObject item = items.optJSONObject(i);
            if (item != null && LocalInterface.exactNumber(item, "id") == id) return item;
        }
        return null;
    }

    static int requestedMedia(JSONObject command, int current) {
        if (!"serverPlay".equals(command.opt("action"))) return 0;
        long id = LocalInterface.exactNumber(command, "id");
        if (id <= 0 || id > Integer.MAX_VALUE) return 0;
        boolean previous = command.has("previous");
        boolean restart = command.has("restart");
        boolean listen = command.has("listenOnly");
        if (command.length() != 2 + (previous ? 1 : 0) + (restart ? 1 : 0) + (listen ? 1 : 0)
                || listen && !(command.opt("listenOnly") instanceof Boolean)
                || previous != (current > 0)
                || previous && LocalInterface.exactNumber(command, "previous") != current
                || restart && !(command.opt("restart") instanceof Boolean)) return 0;
        return (int)id;
    }

    void play(long id) {
        play(LocalInterface.object("action", "serverPlay", "id", id));
    }

    void play(JSONObject command) {
        if (!guest() || !activity.onScreen() || activity.changingVideo()) return;
        int mediaId = requestedMedia(command, selected);
        JSONObject entry = entry(active.optJSONArray("items"), mediaId);
        if (entry == null) return;
        boolean restart = command.optBoolean("restart");
        if (mediaId == selected && !restart) return;
        activity.cancelPreview();
        if (selected == 0 ? activity.player != null :
                activity.player == null || activity.player.item.serverMediaId != selected) return;
        try {
            Catalog.Video item = new Catalog.Video(LocalInterface.object("id", LocalSession.GUEST,
                    "location", "opsession://selected-video", "name", "Local Server", "mediaId", mediaId,
                    "title", entry.getString("title"), "audioOnly", entry.getBoolean("audioOnly") || entry.has("castAt") && command.optBoolean("listenOnly"),
                    "position", restart ? 0L : positions.getOrDefault(mediaId, 0L),
                    "duration", 0, "finished", false));
            long token = LocalSession.selectMedia(ticket,mediaId,item.audioOnly);
            if (token <= 0) { activity.toast("This title is unavailable."); return; }
            ticket = token;
            // Retire the previous decoder on this UI turn. Its old ticket is
            // invalid, so delayed error messages must not close the new file.
            if (activity.player != null) activity.player.release();
            if (restart) positions.remove(mediaId);
            selected = mediaId;
            if (message != null) notice(null);
            activity.play(item);
        } catch (JSONException invalid) {
            // Unlisted IDs and malformed selection requests cannot open a stream.
        }
    }

    void resumed() {
        openingLibrary=false;
        main.removeCallbacks(pickerDeadline);
        if(nativeShare!=null&&activity.frontend==null)nativeShare.changed();
    }

    void libraryPickerOpened() {
        // Keep only the already approved handles alive while the host picks
        // another film for local playback. Guests and pending requests never
        // gain this exception. Returning to the app clears the exception.
        openingLibrary=managing();
    }

    void background() {
        // The system picker temporarily covers the app when adding a folder.
        // Only the pre-existing reviewed catalogue remains available then.
        if(nativeCast!=null)nativeCast.close();
        if(nativeShare!=null&&!picking)nativeShare.cancel();
        if (connectedInBackground() && !activity.isFinishing()) {
            // The connected-device service owns only this approved session.
            // Neither closing the playback UI nor the system picker ends it.
            openingLibrary=false;
            main.removeCallbacks(pickerDeadline);
            return;
        }
        if (openingLibrary && managing()) {
            openingLibrary=false;
            main.removeCallbacks(pickerDeadline);
            main.postDelayed(pickerDeadline,120_000);
        } else if (!picking) leave();
    }

    @Override public void leave() {
        if (activity.player != null && keepsClock(activity.player.item.id)) activity.roomClockStopped();
        SharingService.end(this);
        openingLibrary=false;
        main.removeCallbacks(pickerDeadline);
        synchronized(previews){previews.clear();}
        main.removeCallbacks(pulse);
        if (loading != null) loading.cancel();
        loading = null;
        picking = false;
        close(staged);
        if (ticket != 0) LocalSession.leave(ticket);
        ticket = 0;
        active = null;
        castSource=0;
        if(activity.player!=null)activity.player.refreshCastAudio();
        shared.clear();
        committing = false;
        hosting = false;
        stopScan();
        if (selected != 0) activity.closePlayer();
        selected = 0;
        positions.clear();
        notice(null);
    }
}
