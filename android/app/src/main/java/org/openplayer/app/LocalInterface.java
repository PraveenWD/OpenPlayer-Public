package org.openplayer.app;

import android.annotation.SuppressLint;
import android.graphics.Color;
import android.net.Uri;
import android.os.Build;
import android.view.KeyEvent;
import android.view.View;
import android.webkit.JavascriptInterface;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayInputStream;
import java.util.Collections;

/** A local, packaged React view. No HTTP listener, user pages, remote web
 * access or arbitrary dispatch. Native code resolves opted-in title art. */
final class LocalInterface implements MovieFacts.Shelf {
    private static final String HOST="appassets.androidplatform.net";
    private static final String DOCUMENT="https://"+HOST+"/index.html";
    final WebView view;
    private final MainActivity host;
    private final Covers covers;
    private final boolean tv;
    private final PreferencesModel settings;
    private boolean started,closed;
    private boolean pairing;
    private volatile long activeId;
    private volatile int inspection;
    private long inspecting;
    private StreamInfo streams;
    private final Runnable timeout=()->{
        if (!started&&!closed) fallback();
    };

    static JSONObject object(Object... pairs) {
        JSONObject value=new JSONObject();
        try { for(int i=0;i<pairs.length;i+=2)value.put((String)pairs[i],pairs[i+1]); }
        catch (JSONException ignored) { return new JSONObject(); }
        return value;
    }
    // Never record an exit description or another process's metadata.
    // A dependency killed by Android can take down an otherwise healthy app.
    // Use the built-in controls for this launch and retry on a normal restart.
    static boolean recoverNative(android.content.Context context) {
        if (Build.VERSION.SDK_INT < 30) return false;
        try {
            android.app.ActivityManager am=context.getSystemService(android.app.ActivityManager.class);
            String own=context.getPackageName();
            for (android.app.ApplicationExitInfo exit:am.getHistoricalProcessExitReasons(own,0,6)) {
                if (!own.equals(exit.getProcessName())) continue;
                return recentDependencyFailure(exit.getReason(),System.currentTimeMillis()-exit.getTimestamp());
            }
        } catch (RuntimeException unavailable) {
            // No access to historical exit information on this system.
        }
        return false;
    }

    @androidx.annotation.RequiresApi(30)
    static boolean recentDependencyFailure(int reason,long ageMs) {
        return reason==android.app.ApplicationExitInfo.REASON_DEPENDENCY_DIED
                && ageMs>=0 && ageMs<15*60_000L;
    }

    // Keep the native fallback for older or missing engines. A second,
    // downlevel build of the same app runs on stock Android 7 WebViews.
    private final boolean compatibility;
    static int webVersion(String userAgent){
        java.util.regex.Matcher version=java.util.regex.Pattern.compile("Chrome/(\\d{1,4})\\.").matcher(userAgent);
        return version.find()?Integer.parseInt(version.group(1)):Integer.MAX_VALUE;
    }
    static boolean supported(android.content.Context context) {
        return supportedAgent(WebSettings.getDefaultUserAgent(context));
    }
    static boolean supportedAgent(String userAgent) {
        return webVersion(userAgent)>=52;
    }
    @SuppressLint("SetJavaScriptEnabled")
    LocalInterface(MainActivity host, Covers covers, boolean tv) {
        this.host=host;
        this.covers=covers;
        this.tv=tv;
        settings=new PreferencesModel(tv);
        view=tv?new WebView(host){
            @Override public boolean dispatchKeyEventPreIme(KeyEvent event){
                return pairingKey(event)||super.dispatchKeyEventPreIme(event);
            }
        }:new WebView(host);
        view.setBackgroundColor(Color.TRANSPARENT);
        view.setFocusable(true);
        view.setFocusableInTouchMode(true);
        view.setVerticalScrollBarEnabled(false);
        view.setHorizontalScrollBarEnabled(false);
        view.setOverScrollMode(View.OVER_SCROLL_NEVER);
        WebSettings web=view.getSettings();
        compatibility=webVersion(web.getUserAgentString())<88;
        web.setAllowFileAccess(false);
        web.setAllowContentAccess(false);
        web.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        web.setJavaScriptCanOpenWindowsAutomatically(false);
        web.setSupportMultipleWindows(false);
        // The bundled origin stores the user's keyboard shortcuts locally.
        web.setDomStorageEnabled(true);
        web.setJavaScriptEnabled(true);
        web.setCacheMode(WebSettings.LOAD_NO_CACHE);
        web.setBuiltInZoomControls(false);
        web.setSupportZoom(false);
        view.addJavascriptInterface(new Bridge(),"OpenPlayer");
        view.setWebViewClient(new WebViewClient(){
            @Override public boolean shouldOverrideUrlLoading(WebView sender, WebResourceRequest req) {
                return true;
            }
            @Override public WebResourceResponse shouldInterceptRequest(WebView sender, WebResourceRequest req) {
                Uri uri=req.getUrl();
                // Older WebViews pass object URLs to this callback as well.
                // Only the bundled document's object URLs belong to WebView.
                if ("GET".equals(req.getMethod()) && localObjectUrl(uri)) return null;
                if(!"GET".equals(req.getMethod())||!"https".equals(uri.getScheme())||
                        !HOST.equals(uri.getAuthority())||uri.getQuery()!=null)return missing();
                return resource(uri);
            }
            @Override public boolean onRenderProcessGone(WebView sender, RenderProcessGoneDetail detail) {
                fallback();
                return true;
            }
        });
    }
    void open(){
        view.loadUrl(DOCUMENT);
        view.postDelayed(timeout,15000);
        view.requestFocus();
    }
    static boolean localObjectUrl(Uri uri) {
        if (!"blob".equals(uri.getScheme())) return false;
        String prefix="blob:https://"+HOST+"/";
        String url=uri.toString();
        return url.startsWith(prefix) && url.length()==prefix.length()+36
                && url.substring(prefix.length()).matches("[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}");
    }

    private static WebResourceResponse missing(){
        return new WebResourceResponse("text/plain","UTF-8",404,"Not found",Collections.emptyMap(),new ByteArrayInputStream(new byte[0]));
    }
    private WebResourceResponse resource(Uri uri) {
        String path=uri.getPath();
        if(path==null)return missing();
        try {
            String type;
            switch(path) {
                case "/index.html":type="text/html";break;
                case "/focus.js":
                case "/licences.js":
                case "/app.js":type="application/javascript";break;
                case "/app.css":type="text/css";break;
                case "/open-player.png":type="image/png";break;
                default:{
                    java.util.List<String> parts=uri.getPathSegments();
                    if(parts.size()==2&&"review".equals(parts.get(0))){
                        int id=Integer.parseInt(parts.get(1));
                        if(id<=0||!Integer.toString(id).equals(parts.get(1)))return missing();
                        byte[] bytes=host.server.preview(id);
                        if(bytes==null)return missing();
                        return new WebResourceResponse("image/jpeg",null,200,"OK",
                                Collections.singletonMap("Cache-Control","no-store"),new ByteArrayInputStream(bytes));
                    }
                    if(parts.size()==3&&"matched".equals(parts.get(0))){
                        long id=Long.parseLong(parts.get(1));
                        if(!Long.toString(id).equals(parts.get(1)))return missing();
                        Catalog.Video video=host.library.find(id);
                        byte[] bytes=host.facts.picture(video,parts.get(2));
                        android.graphics.BitmapFactory.Options image=MovieFacts.bounds(bytes);
                        if(image==null)return missing();
                        if(!MovieFacts.sameVideo(video,host.library.find(id))||!Options.enabled(host,"online",false))return missing();
                        return new WebResourceResponse(image.outMimeType,null,200,"OK",
                                Collections.singletonMap("Cache-Control","no-store"),new ByteArrayInputStream(bytes));
                    }
                    if(parts.size()!=3||!"art".equals(parts.get(0)))return missing();
                    long id=Long.parseLong(parts.get(1));
                    Catalog.Library library=host.library;
                    Catalog.Video video=library.find(id);
                    if(video==null)return missing();
                    String kind=parts.get(2);
                    if(video.stream){
                        if(!"card".equals(kind))return missing();
                        byte[] bytes=TorrentStream.loadCover(id);
                        android.graphics.BitmapFactory.Options image=MovieFacts.bounds(bytes);
                        if(image==null||!MovieFacts.sameVideo(video,host.library.find(id)))return missing();
                        return new WebResourceResponse(image.outMimeType,null,200,"OK",
                                Collections.singletonMap("Cache-Control","no-store"),new ByteArrayInputStream(bytes));
                    }
                    boolean scene=kind.equals("scene");
                    boolean portrait=kind.equals("portrait");
                    if(portrait&&activeId!=0)return missing();
                    boolean seek=kind.startsWith("at-");
                    if(seek&&activeId!=id)return missing();
                    if(!seek&&!scene&&!portrait&&!kind.equals("hero")&&!kind.equals("card"))return missing();
                    long at=seek?Long.parseLong(kind.substring(3)):-1;
                    if(scene) {
                        if(activeId!=0||video.episode<0)return missing();
                        at=library.scenes.optLong(Long.toString(id),-1);
                    }
                    if((seek||scene)&&(at<0||at>604800000L))return missing();
                    byte[] picture=covers.picture(video,scene||portrait||"hero".equals(kind),at,portrait);
                    if(picture==null)return missing();
                    return new WebResourceResponse("image/jpeg",null,200,"OK",
                            Collections.singletonMap("Cache-Control","no-store"),new ByteArrayInputStream(picture));
                }
            }
            String asset=path.substring(1);
            if(compatibility&&(asset.equals("app.js")||asset.equals("app.css")||asset.equals("focus.js")))
                asset="compat/"+asset;
            return new WebResourceResponse(type,"UTF-8",host.getAssets().open(asset));
        }catch (Exception ignored){return missing();}
    }
    void fallback(){
        if(!closed)host.nativeFallback(this);
    }
    void close(){
        closed=true;
        host.facts.clear();
        inspection++;
        streams=null;
        view.removeCallbacks(timeout);
        view.removeJavascriptInterface("OpenPlayer");
        view.destroy();
    }

    final class Bridge {
        @JavascriptInterface public void postMessage(String raw){
            if(raw==null || raw.length()>4096 && (raw.length()>16640 ||
                !(raw.startsWith("{\"action\":\"magnetOnce\",") || raw.startsWith("{\"action\":\"streamLink\",")))) return;
            host.runOnUiThread(()->{
                if(closed||host.isDestroyed()||host.isFinishing()||!DOCUMENT.equals(view.getUrl()))return;
                try {dispatch(new JSONObject(raw));}
                catch(JSONException | IllegalArgumentException | IllegalStateException | SecurityException e){
                    emit(object("notice","This action is unavailable on this device."));
                }
            });
        }
    }

    private void publish(String json) {
        if(!closed&&started)view.evaluateJavascript("window.playerEvent&&window.playerEvent("+json+")",null);
    }
    boolean systemDark(){
        return (host.getResources().getConfiguration().uiMode & android.content.res.Configuration.UI_MODE_NIGHT_MASK)
                == android.content.res.Configuration.UI_MODE_NIGHT_YES;
    }
    void emit(JSONObject data){publish(data.toString());}
    @Override public Catalog.Library catalog(){return host.library;}
    @Override public boolean browsing(){
        return started&&!closed&&view.isAttachedToWindow()&&view.isShown()&&view.getWindowVisibility()==View.VISIBLE
                &&(host.player==null||host.player.isPreview());
    }
    @Override public void posterMatch(long id,String imdb){
        emit(object("posterMatch",object("id",id,"imdb",imdb)));
    }
    @Override public void posterMatch(long id,String imdb,JSONObject summary){
        emit(object("posterMatch",object("id",id,"imdb",imdb,"genres",summary.optString("genres",""),
                "year",summary.optString("year",""),"releaseDate",summary.optString("releaseDate",""))));
    }
    void refreshing(boolean busy) { emit(object("refreshingLibrary",busy)); }
    void scanning(boolean busy) { emit(object("scanningLibrary",busy)); }
    void settingsChanged() {
        try { emit(object("settings",settings.get(host))); }
        catch (JSONException ignored) { /* Keep the last valid settings. */ }
    }
    void library(){
        host.facts.libraryChanged(host.library);
        if(started&&!closed)publish("{\"library\":"+host.library.publicJson+",\"playlists\":"+host.library.playlists+"}");
    }
    void playback(JSONObject status){
        activeId=status==null?0:status.optLong("id");
        if (started&&!closed&&!host.floating())emit(object("video",status==null?JSONObject.NULL:status));
        if(status==null&&!closed)host.facts.resumePosters();
    }
    boolean notice(String text) {
        if (!started || closed) return false;
        emit(object("notice", text));
        return true;
    }
    void back(){emit(object("back",true));}
    private boolean pairingKey(KeyEvent e) {
        // TV WebViews can swallow hardware digits when the soft keyboard
        // is suppressed. Only route physical number keys to an open keypad.
        if(tv&&pairing&&started&&!closed&&e.hasNoModifiers()){
            int code=e.getKeyCode();
            int digit=code>=KeyEvent.KEYCODE_0&&code<=KeyEvent.KEYCODE_9?code-KeyEvent.KEYCODE_0:
                    code>=KeyEvent.KEYCODE_NUMPAD_0&&code<=KeyEvent.KEYCODE_NUMPAD_9?code-KeyEvent.KEYCODE_NUMPAD_0:-1;
            if(digit>=0){
                if(e.getAction()==KeyEvent.ACTION_DOWN&&e.getRepeatCount()==0)
                    emit(object("key",Integer.toString(digit)));
                return true;
            }
        }
        return false;
    }
    boolean key(KeyEvent e) {
        if(pairingKey(e))return true;
        if(!started || e.getAction()!=KeyEvent.ACTION_DOWN)return false;
        if(e.getKeyCode()==KeyEvent.KEYCODE_ESCAPE){back();return true;}
        return false;
    }
    void refreshLanguages(long id) {
        if(inspecting!=id||!started||closed)return;
        try {dispatch(object("action","inspect","id",id));}catch(JSONException ignored){ }
    }

    // JSONObject's optLong also accepts numeric strings and truncates fractions.
    static long exactNumber(JSONObject data,String key){
        Object value=data.opt(key);
        return value instanceof Integer||value instanceof Long?((Number)value).longValue():-1;
    }

    static boolean metadataChangeAllowed(JSONObject message,Catalog.Video video,
                                         boolean playing,boolean optedIn){
        if(playing||!MovieFacts.eligible(video)||video.id>9_007_199_254_740_991L||
                message.length()!=3||!"setMetadataId".equals(message.opt("action"))
                ||exactNumber(message,"id")!=video.id)return false;
        Object value=message.opt("value");
        return value==JSONObject.NULL||optedIn&&value instanceof String&&MovieFacts.validId((String)value);
    }

    private void playbackTool(String action,JSONObject data){
        long id=exactNumber(data,"id");
        PlayerScreen owner=host.player;
        if(owner==null||id!=activeId||!owner.canUsePlaybackTools(id))return;
        if("repeatRange".equals(action)){
            if(data.length()==2)owner.clearRange();
            else if(data.length()==4)owner.repeatRange(exactNumber(data,"start"),exactNumber(data,"end"));
            return;
        }
        boolean edit=data.length()==4;
        long position=exactNumber(data,"position");
        if(edit){
            if(!(data.opt("keep") instanceof Boolean)||position<0||position>604800000L
                    ||data.optBoolean("keep")&&!owner.canAddMark(position))return;
        }else if(data.length()!=2)return;
        Boolean keep=edit?data.optBoolean("keep"):null;
        host.work(()->{
            JSONArray times=Catalog.marks(id,edit?position:null,keep);
            host.runOnUiThread(()->{
                if(!closed&&activeId==id&&owner.canUsePlaybackTools(id))
                    emit(object("marks",object("id",id,"times",times)));
            });
        });
    }

    private void dispatch(JSONObject message) throws JSONException {
        String action=message.getString("action");
        long id=message.optLong("id");
        Catalog.Video item=host.library.find(id);
        switch (action) {
            case "ready":
                if (started) return;
                started=true;
                host.interfaceReady(this);
                view.removeCallbacks(timeout);
                JSONObject info=object("platform","android","version",BuildConfig.VERSION_NAME,"tv",tv,"compactMotion",covers.compactMotion,
                    "pick",host.canPick(MainActivity.PICK_VIDEO),"folder",host.canPick(MainActivity.PICK_FOLDER),
                    "scan",true,"torrent",true,"pip",host.canFloat(),"share",!tv,"fullscreen",false,"metadataMatch",true,"refreshLibrary",true,"clearLibrary",true,
                    "scene",tv,"inspect",true,"subtitleFile",true,"clearArtwork",true,"stereo",false,
                    "audioDelay",true,"audioDelayLimit",Playback.AUDIO_DELAY_LIMIT_MS,
                    "snapshot",host.canSaveFrame(),"moments",true,"brightness",!tv);
                emit(object("device",info,"settings",settings.get(host),"party",host.session.status(),
                        "scanningLibrary",host.importingLibrary(),
                        "server",host.server.status(),"systemDark",systemDark(),
                        "systemMotionOff",!DiscoveryMotion.systemEnabled(host)));
                library();
                if(host.player!=null)host.player.publish();
                host.torrent.configure(null,null,null);
                return;
            case "streamProxyOnly":
                if(message.length()==2&&message.opt("enabled") instanceof Boolean)
                    host.torrent.setProxyOnly(message.getBoolean("enabled"));
                return;
            case "streamProxy":
                if(message.length()==4&&message.opt("address") instanceof String&&message.opt("user") instanceof String&&message.opt("password") instanceof String)
                    host.torrent.configure(message.getString("address"),message.getString("user"),message.getString("password"));
                return;
            case "reviewStream":
                boolean restartStream=message.length()==3&&Boolean.TRUE.equals(message.opt("restart"));
                if(message.length()==2||restartStream)host.torrent.reviewSaved(exactNumber(message,"id"),restartStream);
                return;
            case "magnetOnce":
            case "streamLink":
                if(message.length()==2&&message.opt("url") instanceof String)host.torrent.openLink(message.getString("url"),"magnetOnce".equals(action));
                return;
            case "torrentPick": if(message.length()==1)host.torrent.pick();return;
            case "torrentPlayOnce":
            case "torrentPlay": host.torrent.play(message);return;
            case "torrentClear": host.torrent.clear();return;
            case "screenCast": if(message.length()==1)host.server.mirror();return;
            case "serverSync": if(message.length()==3)host.server.follow(message.optString("room"),exactNumber(message,"device"));return;
            case "serverCast":
            case "serverCastTitle":
                if(message.length()==(message.has("audioOnly")?3:2)
                        &&(!message.has("audioOnly")||message.opt("audioOnly") instanceof Boolean))
                    host.server.cast(exactNumber(message,"id"),action.equals("serverCastTitle"),message.optBoolean("audioOnly"));
                return;
            case "serverShareEpisodes":
                if(message.length()==2)host.server.shareEpisodes(message.optJSONArray("ids"));
                return;
            case "serverStartEpisodes":
                if(message.length()==2)host.server.startEpisodes(message.optJSONArray("reviewIds"));
                return;
            case "serverShareTitle":
                if(message.length()==2)host.server.shareTitle(host.library.find(exactNumber(message,"id")));
                return;
            case "serverPick": if(message.length()==1)host.server.pick();return;
            case "serverPickFile": if(message.length()==1)host.server.pick(true);return;
            case "serverOnly":
            case "serverExclude":
                if(message.length()==2)host.server.editReview(exactNumber(message,"id"),"serverOnly".equals(message.optString("action")));
                return;
            case "serverUnshare": if(message.length()==2)host.server.unshare(exactNumber(message,"id"));return;
            case "serverRemove": if(message.length()==2)host.server.remove(exactNumber(message,"id"));return;
            case "serverAdd": if(message.length()==2)host.server.add(exactNumber(message,"id"));return;
            case "serverDiscard": if(message.length()==2)host.server.discard(exactNumber(message,"id"));return;
            case "serverKick": if(message.length()==2)host.server.kick(exactNumber(message,"id"));return;
            case "serverCancelCode": if(message.length()==1)host.server.cancelCode();return;
            case "serverClear": if(message.length()==1)host.server.clear();return;
            case "serverStart":
                if(message.length()==1)host.server.start();
                else if(message.length()==2&&message.has("reviewId"))host.server.startTitle(exactNumber(message,"reviewId"));
                return;
            case "serverScan": if(message.length()==1)host.server.scan();return;
            case "serverJoin":
                if(message.length()==3 && message.opt("room") instanceof String && message.opt("code") instanceof String)
                    host.server.join(message.getString("room"),message.getString("code"));
                return;
            case "serverRenew": if(message.length()==1)host.server.renew();return;
            case "serverLeave": if(message.length()==1)host.server.leave();return;
            case "serverPlay": host.server.play(message);return;
            case "pairInput":
                if(tv&&message.length()==2&&message.opt("active") instanceof Boolean)
                    pairing=message.getBoolean("active");
                return;
            case "discover": host.session.discover();return;
            case "marks":
            case "repeatRange": playbackTool(action,message);return;
            case "partyMessage":
            case "shareControl":
            case "partyControl": host.session.transport(message);return;
            case "newCode": host.session.newCode();return;
            case "host":
                if(item!=null)host.session.host(item,message.optBoolean("chat"));
                return;
            case "shareMoment":
                if(item!=null&&activeId==id&&(!message.has("chat")||message.opt("chat") instanceof Boolean))
                    host.session.shareMoment(item,message.getLong("position"),message.optBoolean("chat"));
                return;
            case "join":
                String room=message.getString("room"),code=message.getString("code");
                if(room.matches("[A-F0-9]{6}")&&code.matches("[0-9]{8}"))host.session.connect(null,room+"/"+code);
                return;
            case "leave":
                if(host.session.guest())host.closePlayer();else host.session.end();
                return;
            case "inspect":{
                int generation=++inspection;
                inspecting=item!=null?id:0;
                streams=null;
                emit(object("streams",JSONObject.NULL));
                if(item==null||item.id==LocalSession.GUEST)return;
                host.thumbnail(()->{
                    if(generation!=inspection)return;
                    try{
                        StreamInfo result=new StreamInfo(host.getApplicationContext(),item);
                        view.post(()->{
                            if(closed||generation!=inspection)return;
                            streams=result;
                            emit(object("streams",result.visible()));
                        });
                    }catch(JSONException ignored){}
                });
                return;
            }
            case "titleSubtitle":
                if(item!=null&&inspecting==id&&id>0&&!host.session.guest()){
                    host.cancelPreview();
                    if(host.player==null)host.pick(MainActivity.PICK_SUBTITLE,id);
                }
                return;
            case "preferTrack":{
                host.cancelPreview();
                if(host.player!=null||item==null||streams==null||streams.id!=id)return;
                JSONObject prefs=streams.select(message.getString("kind"),message.getInt("track"));
                emit(object("streams",streams.visible()));
                // DISK serializes this write ahead of any subsequent Play request.
                host.work(()->Catalog.choices(id,prefs));
                return;
            }
            case "scene":
                if(!tv||item==null||item.episode<0)return;
                if(message.isNull("position")) {
                    if(host.player==null)host.scene(item,null);
                } else {
                    long at=message.getLong("position");
                    if(activeId==id&&host.player!=null&&host.player.canPinScene(at))host.scene(item,at);
                }
                return;
            case "open": host.pick(MainActivity.PICK_VIDEO);return;
            case "folder": host.pick(MainActivity.PICK_FOLDER);return;
            case "scan": host.pick(MainActivity.INDEX);return;
            case "refreshLibrary": if(message.length()==1)host.refreshLibrary();return;
            case "clearLibrary": if(message.length()==1)host.clearLibrary();return;
            case "clearArtwork": if(message.length()==1)host.clearArtwork();return;
            case "subtitle": if(host.player!=null&&host.player.item.id!=LocalSession.GUEST)host.pick(MainActivity.PICK_SUBTITLE);return;
            case "hideEpisode":
                if(item!=null&&item.id>0&&item.episode>=0&&(host.player==null||host.player.isPreview())){
                    host.cancelPreview();
                    host.hideEpisode(item);
                }
                return;
            case "watching":
                if(item!=null&&item.id>0&&(host.player==null||host.player.isPreview())&&message.has("hidden")) {
                    host.cancelPreview();
                    host.watching(item,message.getBoolean("hidden"));
                }
                return;
            case "forget": if(item!=null&&host.player==null)host.forget(item);return;
            case "editPlaylist": {
                long request=message.optLong("value");
                if(host.session.busy()){
                    emit(object("listResult",object("request",request,"error",true)));
                    return;
                }
                JSONObject change=message.getJSONObject("change");
                host.work(()->{
                    try {
                        JSONObject result=Catalog.editPlaylist(change);
                        JSONArray lists=result.getJSONArray("playlists");
                        long selected=result.getLong("selected");
                        host.runOnUiThread(()->{
                            if(closed)return;
                            host.library.playlists=lists;
                            if(host.player!=null)host.player.refreshList();
                            emit(object("playlists",lists,"listResult",object("request",request,"selected",selected)));
                        });
                    }catch(JSONException bad){
                        host.runOnUiThread(()->emit(object("listResult",object("request",request,"error",true))));
                    }
                });
                return;
            }
            case "playList": {
                long list=message.optLong("list",-1);
                long origin=host.player==null||host.player.isPreview()?0:host.player.item.id;
                if(!host.session.busy()&&item!=null&&message.optLong("origin",-1)==origin
                        &&host.library.playlist(list,id)!=null) {
                    if(origin==id&&host.player!=null&&host.player.canContinueInList())host.player.followList(list);
                    else host.playList(item,list);
                }
                return;
            }
            case "stopList":
                if(host.player!=null&&host.player.item.id==id)host.player.followList(-1);
                return;
            case "queueMovie":
            case "playNextMovie":
                if(host.player!=null&&!host.session.guest())host.player.chooseMovie(id,
                        message.optLong("target",0),"playNextMovie".equals(message.optString("action")));
                return;
            case "nextEpisode":
                if(host.player!=null&&!host.session.guest())host.player.nextEpisode(id);
                return;
            case "play": if(item!=null)host.play(item);return;
            case "restart":if(item!=null)host.restart(item);return;
            case "preview":if(item!=null)host.preview(item,message.optInt("bottom",0));return;
            case "stopPreview":host.cancelPreview();return;
            case "stop":host.closePlayer();return;
            case "exit":if(host.player==null)host.finish();return;
            case "setting":
                String key=message.getString("key");
                settings.set(host,key,message.getInt("index"));
                if(host.player!=null&&host.player.isPreview()&&key.equals("previewSound"))
                    host.player.previewSound(Options.enabled(host,"previewSound",true));
                else host.cancelPreview();
                JSONObject change=object("settings",settings.get(host));
                if("online".equals(key)) {
                    host.facts.clear();
                    if(!Options.enabled(host,"online",false))host.thumbnail(()->Catalog.clearShelves(true));
                    change.put("facts",JSONObject.NULL);
                }
                emit(change);
                return;
            case "setMetadataId":{
                boolean playing=host.changingVideo()||host.player!=null&&!host.player.isPreview();
                if(!metadataChangeAllowed(message,item,playing,Options.enabled(host,"online",false))){
                    emit(object("notice","Could not change this title match."));
                    return;
                }
                host.cancelPreview();
                host.setMetadataId(item,message.isNull("value")?null:message.getString("value"));
                return;
            }
            case "posterBatch":
                if(message.length()==2)host.facts.posterBatch(message.optJSONArray("ids"),this);
                return;
            case "facts":
                if(id!=exactNumber(message,"id")||!MovieFacts.eligible(item)||host.player!=null&&!host.player.isPreview()) {
                    host.facts.cancel();
                    emit(object("facts",object("id",0,"detail",JSONObject.NULL)));
                } else {
                    if(host.facts.authorizeManual(item))posterMatch(item.id,item.metadataId);
                    host.facts.show(view,item,message.optBoolean("cast",false),data->emit(object("facts",
                            object("id",id,"detail",data==null?JSONObject.NULL:data,
                                    "offline",!host.facts.connected(),"pending",host.facts.pending()))));
                }
                return;
            default:
                if(host.player!=null)host.player.command(action,message);
        }
    }
}
