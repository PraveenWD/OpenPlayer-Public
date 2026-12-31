package org.openplayer.app;

import android.content.Intent;
import android.net.Uri;
import android.security.keystore.KeyProperties;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import org.json.JSONObject;

/** The library holds a display name and a stable ID. The replay source is
 * protected by a device key. Neither media bytes nor SAF grants are retained. */
final class TorrentStream {
    static final int PICK=16;
    private static final int LIMIT=4*1024*1024;
    private final MainActivity host;
    private int generation;
    private long pending,lookup,firstId;
    private volatile long active;
    private volatile int playbackGeneration;
    private boolean selecting,backgrounded;
    private Runnable deferredStart;

    static { System.loadLibrary("open_player_core"); }
    static native String inspect(byte[] bytes);
    static native long reserveLookup();
    static native String proxy(String address,String user,String password);
    static native String magnetOnce(long key,String url);
    static native String review(long id);
    static native boolean route(long key,int slot,boolean allowOnce);
    private static native String proxyOnly(boolean enabled);
    private boolean proxyReady;
    private NativeStreams nativeStreams;
    private long menuFor;
    private Runnable menuWhenReady;

    void openNative(long saved){ openNative(saved,null); }

    void openNative(long saved,Runnable menu){
        if(!host.nativeBrowsing()||!free()){host.toast("Close the current session first.");return;}
        menuFor=saved;
        menuWhenReady=menu;
        host.cancelPreview();
        clear();
        nativeStreams=new NativeStreams(host);
        nativeStreams.open(saved);
    }

    void nativeReady(PlayerScreen player){
        if(menuWhenReady==null||host.player!=player)return;
        Runnable menu=menuWhenReady;
        menuWhenReady=null;
        if(menuFor==player.item.id&&host.onScreen()&&player.castPosition(menuFor)>=0)menu.run();
    }

    void setProxyOnly(boolean enabled){
        configure(null,null,null,enabled);
    }
    void configure(String address,String user,String password){
        configure(address,user,password,null);
    }
    private void configure(String address,String user,String password,Boolean only){
        if(address!=null&&!free()){error("Close the current video first.");return;}
        final NativeStreams caller=nativeStreams;
        host.work(()->{
            JSONObject response;
            try{response=new JSONObject(only==null?proxy(address,user,password):proxyOnly(only));}
            catch(Exception ignored){response=LocalInterface.object("ready",false,"only",true,"error","Could not set up the stream proxy.");}
            JSONObject status=response;
            host.runOnUiThread(()->{
                proxyReady=status.optBoolean("ready");
                if(host.frontend!=null)host.frontend.emit(LocalInterface.object("streamProxy",status));
                else if(caller!=null&&caller==nativeStreams)caller.status(status);
            });
        });
    }
    private boolean restartSaved;
    void reviewSaved(long id){reviewSaved(id,false);}
    void reviewSaved(long id,boolean restart){
        if(!free()||id<=0)return;
        clear();
        restartSaved=restart;
        int request=generation;
        update(LocalInterface.object("pending",true,"savedId",id));
        host.work(()->{
            JSONObject data;
            try{data=new JSONObject(review(id)).put("savedId",id);}
            catch(Exception invalid){data=LocalInterface.object("error","Open this stream again.");}
            deliver(request,data);
        });
    }
    boolean hasProxy(){return proxyReady;}

    static native void cancelLookup(long key);
    static native String resolve(long key,String link);
    static native String begin(long key,int id,boolean ram,boolean compact,String folder);
    static native long remember(long key,int id);
    static native long reopen(long video,boolean ram,boolean compact,String folder);

    private String cacheFolder(){
        if(!Options.enabled(host,"streamDisk",false))return null;
        java.io.File folder=host.getCacheDir();
        return folder==null?null:folder.getAbsolutePath();
    }
    static native boolean saveCover(long id,byte[] image);
    static native byte[] loadCover(long id);
    private static final String KEY_NAME="org.openplayer.stream.v1";
    // Called from the catalog executor, never the WebView or decoder thread.
    static synchronized byte[] protect(byte[] input,boolean seal) {
        if(input==null||input.length==0||input.length>LIMIT+4096)return null;
        try{
            java.security.KeyStore store=java.security.KeyStore.getInstance("AndroidKeyStore");
            store.load(null);
            java.security.Key key=store.getKey(KEY_NAME,null);
            if(key==null){
                if(!seal)return null;
                javax.crypto.KeyGenerator generator=javax.crypto.KeyGenerator.getInstance("AES","AndroidKeyStore");
                generator.init(new android.security.keystore.KeyGenParameterSpec.Builder(KEY_NAME,
                        KeyProperties.PURPOSE_ENCRYPT|KeyProperties.PURPOSE_DECRYPT)
                        .setKeySize(256).setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build());
                key=generator.generateKey();
            }
            javax.crypto.Cipher cipher=javax.crypto.Cipher.getInstance("AES/GCM/NoPadding");
            if(seal){
                cipher.init(javax.crypto.Cipher.ENCRYPT_MODE,key);
                byte[] iv=cipher.getIV();
                if(iv.length!=12)return null;
                byte[] payload=cipher.doFinal(input);
                byte[] combined=java.util.Arrays.copyOf(iv,12+payload.length);
                System.arraycopy(payload,0,combined,12,payload.length);
                return combined;
            }
            if(input.length<=28)return null;
            cipher.init(javax.crypto.Cipher.DECRYPT_MODE,key,new javax.crypto.spec.GCMParameterSpec(128,input,0,12));
            return cipher.doFinal(input,12,input.length-12);
        }catch(Exception unavailable){return null;}
        finally{if(seal)java.util.Arrays.fill(input,(byte)0);}
    }
    private static native void setBackground(long key,boolean away);
    static native void seekHint(long key,long offset);
    static native void tunePlayback(long key,long duration,boolean compact);
    static native boolean interruptedAtEnd(long key,long position,long duration);
    static native String opening(long key);
    static native String failure(long key);
    static native void release(long key);

    TorrentStream(MainActivity activity){host=activity;}
    boolean playing(){return active>0;}
    private void update(JSONObject data){
        if(host.frontend!=null)host.frontend.emit(LocalInterface.object("torrent",data==null?JSONObject.NULL:data));
        else if(nativeStreams!=null)nativeStreams.update(data);
    }
    private void error(String message){update(LocalInterface.object("error",message));}

    private boolean free(){
        return !playing()&&!host.session.busy()&&!host.server.engaged()&&!host.changingVideo()
                &&(host.inForeground()||host.nativeBrowsing())&&(host.player==null||host.player.isPreview());
    }
    void clear(){
        restartSaved=false;
        deferredStart=null;
        generation++;
        if(lookup!=0)cancelLookup(lookup);
        lookup=0;
        selecting=false;
        if(pending>0)release(pending);
        pending=0;
        update(null);
    }
    long ticket(){return active;}
    synchronized void background(boolean away){
        backgrounded=away;
        if(active>0)setBackground(active,away);
        if(!away&&deferredStart!=null){
            Runnable next=deferredStart;
            deferredStart=null;
            pending=0;
            next.run();
        }
    }
    private void whenStarted(int expected,long key,Runnable start){
        if(expected!=generation||host.isFinishing()||host.isDestroyed()){release(key);return;}
        if(backgrounded){
            pending=key;
            deferredStart=start;
        }else start.run();
    }
    synchronized void stop(){
        playbackGeneration++;
        firstId=0;
        if(active>0)release(active);
        active=0;
    }
    int startRequest(Catalog.Video video){
        if(video.stream&&video.id==firstId&&active>0)firstId=0;
        else stop();
        return playbackGeneration;
    }
    boolean restore(long video,int expected){
        if(expected!=playbackGeneration)return false;
        if(active>0)return true;
        long ticket=reopen(video,Options.enabled(host,"streamRam",true),Options.enabled(host,"low",false),cacheFolder());
        synchronized(this){
            if(expected!=playbackGeneration||ticket<=0){
                if(ticket>0)release(ticket);
                return false;
            }
            active=ticket;
            if(backgrounded)setBackground(ticket,true);
            return true;
        }
    }
    void pick(){
        if(!free()){error("Leave the connected session first.");return;}
        clear();
        selecting=true;
        update(LocalInterface.object("pending",true));
        Intent intent=new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                .setType("*/*").putExtra(Intent.EXTRA_LOCAL_ONLY,true)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        try{
            host.startActivityForResult(intent,PICK);
        }catch(RuntimeException unavailable){
            try{host.startActivityForResult(intent.setAction(Intent.ACTION_GET_CONTENT),PICK);}
            catch(RuntimeException missing){selecting=false;error("No file picker is available on this device.");}
        }
    }
    static byte[] read(InputStream input)throws IOException{
        ByteArrayOutputStream out=new ByteArrayOutputStream();
        byte[] block=new byte[16384];
        while(true){
            int n=input.read(block);
            if(n<0)return out.toByteArray();
            if(n==0||n>LIMIT-out.size())throw new IOException();
            out.write(block,0,n);
        }
    }
    void openLink(String url,boolean once){
        if(!free()){error("Leave the connected session first.");return;}
        clear();
        if(url==null||url.trim().isEmpty()||url.length()>16384){
            error("Enter a valid video or torrent link.");return;
        }
        final int expected=generation;
        final long key=reserveLookup();
        lookup=key;
        update(LocalInterface.object("pending",true,"link",true));
        // Keep DNS, TLS and peer discovery off both UI and catalogue queues.
        new Thread(()->{
            JSONObject result;
            try{result=new JSONObject(once?magnetOnce(key,url):resolve(key,url));}
            catch(Exception e){result=LocalInterface.object("error","Could not open the link.");}
            cancelLookup(key);
            deliver(expected,result);
        },"stream-lookup").start();
    }
    private void deliver(int expected,JSONObject data){
        host.runOnUiThread(()->{
            long key=data.optLong("token");
            if(expected!=generation||host.isFinishing()||host.isDestroyed()||(host.frontend==null&&nativeStreams==null)){
                if(key>0)release(key);
                return;
            }
            lookup=0;
            whenStarted(expected,key,()->{
                pending=key;
                update(data);
            });
        });
    }
    void picked(Intent intent){
        if(!selecting)return;
        selecting=false;
        Uri uri=intent==null?null:intent.getData();
        if(uri==null){clear();return;}
        if(!"content".equals(uri.getScheme())){error("Choose a local .torrent file.");return;}
        int expected=generation;
        host.work(()->{
            JSONObject result;
            try(InputStream input=host.getContentResolver().openInputStream(uri)){
                if(input==null)throw new IOException();
                result=new JSONObject(inspect(read(input)));
            }catch(Exception e){result=LocalInterface.object("error","Choose a valid .torrent file up to 4 MB.");}
            deliver(expected,result);
        });
    }
    void play(JSONObject command){
        long key=LocalInterface.exactNumber(command,"token"),id=LocalInterface.exactNumber(command,"id");
        if(!free()||key<=0||pending!=key||id<=0||id>512||command.length()!=3)return;
        if(!route(key,(int)id,"torrentPlayOnce".equals(command.optString("action")))){
            error("Set up a trusted HTTPS proxy or choose another torrent.");return;
        }
        int expected=generation;
        boolean restart=restartSaved;
        restartSaved=false;
        pending=0;
        update(LocalInterface.object("pending",true));
        host.work(()->{
            long video=remember(key,(int)id);
            Catalog.Library library=null;
            if(video>0)try{library=Catalog.read();}catch(Exception ignored){}
            final Catalog.Library snapshot=library;
            host.runOnUiThread(()->whenStarted(expected,key,()->{
                if(generation!=expected||!free()){release(key);if(generation==expected)clear();return;}
                Catalog.Video entry=snapshot==null?null:snapshot.find(video);
                if(entry==null||!entry.stream||begin(key,(int)id,Options.enabled(host,"streamRam",true),Options.enabled(host,"low",false),cacheFolder())==null){
                    release(key);error("Could not save this stream on this device. Try again.");return;
                }
                firstId=video;
                active=key;
                host.library=snapshot;
                if(host.frontend!=null)host.frontend.library();
                update(null);
                if(restart)host.restart(entry);else host.play(entry);
            }));
        });
    }
}
