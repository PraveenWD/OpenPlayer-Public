package org.openplayer.app;

import android.content.Context;
import android.net.Uri;
import android.net.wifi.WifiManager;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import androidx.media3.common.C;
import androidx.media3.common.MediaItem;
import androidx.media3.datasource.BaseDataSource;
import androidx.media3.datasource.DataSpec;
import androidx.media3.exoplayer.source.ProgressiveMediaSource;
import org.json.JSONObject;
import java.io.IOException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** One local room, one seekable video. Decoded frames stay in MediaCodec. */
@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
final class LocalSession implements SharingService.Link {
    static final long GUEST=2147483647L;
    private static final ExecutorService CONNECT=Executors.newSingleThreadExecutor();
    // Both discovery modes use the same mDNS scan lock in the core. A panel
    // switch can queue one scan without blocking explicit Host or Join actions.
    private static final ExecutorService DISCOVERY=Executors.newSingleThreadExecutor();
    static void scanAsync(Runnable scan){DISCOVERY.execute(scan);}
    private static native String scan();
    static native void issue(long ticket);
    static native long reserve();
    private static native String start(long ticket,int descriptor,String argument,boolean audioOnly,boolean chat);
    static native void leave(long ticket);
    static native String scanServers();
    static native String serverItem(String name);
    static native long serverFileSize(int descriptor);
    static native String hostCast(long ticket,int descriptor,String title,long at,boolean audioOnly);
    static native String hostStream(long ticket,long stream,String title,long at,boolean audioOnly,boolean chat);
    static native boolean followCast(long ticket,String room,long device);
    static native void castPause(long ticket,boolean paused);
    static native String castTick(long ticket,long time,boolean playing,double speed);
    static native void castSeek(long ticket,long time);
    static native String hostServer(long ticket,int[] descriptors,String manifest);
    static native boolean addServerMedia(long ticket,int[] descriptors,String manifest);
    static native boolean removeServerMedia(long ticket,int[] mediaIds);
    static native boolean kickServerDevice(long ticket,int deviceId);
    static native boolean cancelServerCode(long ticket);
    static native String joinServer(long ticket,String invite);
    static native String pollServer(long ticket,long changes);
    static native long selectMedia(long ticket,int mediaId,boolean listenOnly);
    private static native String sync(long ticket,long time,boolean playing,double speed,long changes);
    private static native void transport(long ticket,String message);
    boolean canControl(){return guest()&&info!=null&&info.optBoolean("canControl");}
    void transport(JSONObject message){
        if(joined()&&activity.player!=null&&activity.player.item.id==video&&!activity.changingVideo())
            transport(ticket,message.toString());
    }
    private static native long length(long ticket);
    private static native int read(long ticket,long position,byte[] target,int offset,int count);
    private final MainActivity activity;
    private final Handler main=new Handler(Looper.getMainLooper());
    private final Runnable pulse=this::update;
    private long ticket,video;
    private JSONObject info;
    private NativeParty nativeParty;
    void partyScreen(){
        if(nativeParty==null)nativeParty=new NativeParty(activity,this);
        nativeParty.open();
    }
    private boolean scanning,hosting;
    private WifiManager.MulticastLock multicast;

    LocalSession(MainActivity activity){this.activity=activity;}
    boolean joined(){return video!=0;}
    @Override public boolean guest(){return video==GUEST;}
    @Override public String notificationTitle(){return "Watch Party";}
    @Override public boolean hasPeerOrCode(){
        return joined() && info!=null && (guest() || info.optInt("members")>0
                || info.optString("code","").length()==8);
    }
    boolean connectedInBackground(){return joined()&&SharingService.owns(this);}
    @Override public void leave(){
        if(guest() && activity.player!=null && activity.player.item.id==GUEST)activity.closePlayer();
        else end();
    }
    boolean busy(){return ticket!=0;}
    JSONObject status(){return info==null?LocalInterface.object("role","off"):info;}
    private void publish(){
        SharingService.changed(this);
        if(activity.frontend!=null)activity.frontend.emit(LocalInterface.object("party",status()));
        else if(nativeParty!=null)nativeParty.updated(status());
    }

    // Multicast reception can keep a Wi-Fi radio awake. Hold it only for
    // the bounded discovery scan and while advertising a host session.
    void multicast() {
        try {
            if(scanning||hosting||activity.server.needsMulticast()){
                if(multicast!=null)return;
                WifiManager wifi=(WifiManager)activity.getApplicationContext().getSystemService(Context.WIFI_SERVICE);
                if(wifi==null)return;
                WifiManager.MulticastLock lock=wifi.createMulticastLock("OpenPlayer:discovery");
                lock.setReferenceCounted(false);
                lock.acquire();
                multicast=lock;
            }else if(multicast!=null){
                WifiManager.MulticastLock lock=multicast;
                multicast=null;
                if(lock.isHeld())lock.release();
            }
        }catch(RuntimeException unavailable){
            // Wired TVs may not expose a Wi-Fi service.
        }
    }
    void discover(){
        if(scanning||busy()||activity.server.engaged()||!activity.onScreen())return;
        scanning=true;
        multicast();
        if(activity.frontend!=null)activity.frontend.emit(LocalInterface.object("nearby",LocalInterface.object("scanning",true,"rooms",new org.json.JSONArray())));
        scanAsync(()->{
            JSONObject data;
            try{data=new JSONObject(scan());}
            catch(Exception unavailable){data=LocalInterface.object("unavailable",true,"rooms",new org.json.JSONArray());}
            final JSONObject result=data;
            main.post(()->{
                scanning=false;
                multicast();
                if(!busy()&&!activity.isDestroyed()&&activity.frontend!=null){
                    activity.frontend.emit(LocalInterface.object("nearby",result));
                }else if(!busy()&&activity.onScreen()&&nativeParty!=null)nativeParty.nearby(result);
            });
        });
    }
    void newCode(){
        if(joined()&&!guest())issue(ticket);
    }
    void shareMoment(Catalog.Video item,long position){
        shareMoment(item,position,false);
    }
    void shareMoment(Catalog.Video item,long position,boolean chat){
        PlayerScreen owner=activity.player;
        if(guest()||owner==null||!owner.canShareMoment(item.id,position))return;
        if(joined()){
            if(hosting&&video==item.id)owner.shareMoment(this,position);
            return;
        }
        connect(item,null,owner,position,chat);
    }
    void connect(Catalog.Video item,String invite){
        connect(item,invite,null,0,false);
    }
    void host(Catalog.Video item,boolean chat){connect(item,null,null,0,chat);}
    private void connect(Catalog.Video item,String invite,PlayerScreen owner,long position,boolean chat){
        if(busy()||!activity.onScreen())return;
        final long stream=item!=null&&item.stream&&owner!=null?owner.streamForSharing(item.id):0;
        if((item!=null&&item.stream)!=(stream>0)||activity.torrent.playing()!=(stream>0))return;
        if(activity.server.engaged()){
            activity.toast("Leave Local Server before starting Watch Party.");
            return;
        }
        if(owner==null)activity.cancelPreview();
        if(activity.player!=owner)return;
        final long key=reserve();
        if(key<=0){
            info=LocalInterface.object("role","off","message","Local session unavailable");
            publish();
            return;
        }
        ticket=key;
        hosting=item!=null;
        multicast();
        info=LocalInterface.object("role","off","connecting",true);
        publish();
        CONNECT.execute(()->{
            try {
                String response;
                if(stream>0){
                    response=hostStream(key,stream,item.label(),-1,item.audioOnly,chat);
                }else if(item!=null){
                    try(ParcelFileDescriptor fd=activity.getContentResolver().openFileDescriptor(item.uri,"r")){
                        if(fd==null)throw new IOException();
                        response=start(key,fd.detachFd(),item.title,item.audioOnly,chat);
                    }
                }else response=start(key,-1,invite,false,false);
                if(response==null||response.isEmpty())throw new IOException();
                JSONObject data=new JSONObject(response);
                Catalog.Video media=item!=null?item:new Catalog.Video(LocalInterface.object(
                        "id",GUEST,"location","opsession://selected-video","name","Session",
                        "title",data.getString("title"),"audioOnly",data.optBoolean("audioOnly"),"position",0,"duration",0,"finished",false));
                main.post(()->{
                    if(key!=ticket)return;
                    // A late result cannot start a different file or restart a closed player.
                    if(activity.player!=owner||!activity.onScreen()||
                            (owner!=null&&!owner.canShareMoment(media.id,position))){end();return;}
                    info=data;video=media.id;
                    if(!SharingService.begin(activity,this))
                        activity.toast("Keep Open Player open during Watch Party on this device.");
                    if(owner!=null){
                        owner.followList(-1);
                        owner.shareMoment(this,position);
                        if(key!=ticket)return;
                    }
                    publish();
                    if(owner==null)activity.play(media);
                    main.postDelayed(pulse,400);
                });
            } catch(Exception failure) {
                main.post(()->{
                    if(ticket!=key)return;
                    end();
                    info=LocalInterface.object("role","off","message",item!=null?
                            "Check that the video is ready and connect to Wi-Fi first.":"Could not join. Check the code or ask the host for a new one.");
                    publish();
                });
            }
        });
    }
    void opening(Catalog.Video file,boolean preview){
        if(busy()&&(preview||video!=file.id))end();
    }
    void end(){
        if (connectedInBackground()) activity.roomClockStopped();
        SharingService.end(this);
        main.removeCallbacks(pulse);
        hosting=false;
        if(activity.isDestroyed())scanning=false;
        multicast();
        if(ticket==0)return;
        leave(ticket);
        ticket=0;video=0;info=null;
        publish();
    }
    private void update(){
        if(!joined())return;
        if(activity.player!=null && activity.player.item.id==video)activity.player.sessionTick(this);
        if(joined())main.postDelayed(pulse,400);
    }
    JSONObject adjust(long time,boolean playing,float speed){
        try{
            JSONObject data=new JSONObject(sync(ticket,time,playing,speed,info.optLong("changes",-1)));
            if(data.has("party")){
                info=data.getJSONObject("party");
                publish();
            }
            return data;
        }catch(Exception unavailable){
            boolean watching=guest();
            end();
            if(watching) main.post(()->{
                if(activity.player!=null&&activity.player.item.id==GUEST)activity.closePlayer();
            });
            activity.toast("Local session ended");
            return null;
        }
    }
    ProgressiveMediaSource media(){
        return media(ticket);
    }
    static ProgressiveMediaSource media(long key){
        return new ProgressiveMediaSource.Factory(()->new Source(key))
                .createMediaSource(MediaItem.fromUri("opsession://selected-video"));
    }

    private static final class Source extends BaseDataSource {
        private final long ticket;
        private Uri uri;
        private long offset,remaining;
        // Container parsers often request just a few bytes at a time. Avoid
        // a JNI call, two locks and a native copy for every block header.
        private final byte[] buffer=new byte[64*1024];
        private int head,tail;
        Source(long key){super(true);ticket=key;}
        @Override public long open(DataSpec spec) throws IOException {
            transferInitializing(spec);
            long size=length(ticket);
            if(size<=0||spec.position>size)throw new IOException("Session ended");
            head=tail=0;
            offset=spec.position;
            if(ticket<0&&offset<size)TorrentStream.seekHint(-ticket,offset);
            remaining=spec.length==C.LENGTH_UNSET?size-offset:Math.min(size-offset,spec.length);
            uri=spec.uri;
            transferStarted(spec);
            return remaining;
        }
        @Override public Uri getUri(){return uri;}
        @Override public int read(byte[] b,int off,int len)throws IOException{
            if(len==0)return 0;
            if(remaining==0)return C.RESULT_END_OF_INPUT;
            int n;
            if(head==tail && len>=buffer.length) {
                n=LocalSession.read(ticket,offset,b,off,(int)Math.min(remaining,len));
                if(n<=0)throw new IOException("Local video unavailable");
            }else {
                if(head==tail){
                    head=0;
                    tail=LocalSession.read(ticket,offset,buffer,0,(int)Math.min(remaining,buffer.length));
                    if(tail<=0)throw new IOException("Local video unavailable");
                }
                n=Math.min(len,tail-head);
                System.arraycopy(buffer,head,b,off,n);
                head+=n;
            }
            offset+=n;remaining-=n;
            bytesTransferred(n);
            return n;
        }
        @Override public void close(){if(uri!=null){uri=null;transferEnded();}}
    }
}
