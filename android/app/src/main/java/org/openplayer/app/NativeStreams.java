package org.openplayer.app;

import org.json.JSONArray;
import org.json.JSONObject;

/** Stream controls for devices without a compatible local WebView. All
 * playback, route checks and saved selections use the existing Rust path. */
final class NativeStreams {
    private final MainActivity host;
    private final TorrentStream stream;
    private boolean only=true, ready;
    private long saved;
    private AppPrompt busy;

    NativeStreams(MainActivity host) {
        this.host=host;
        stream=host.torrent;
    }

    void open(long id) {
        saved=id;
        stream.configure(null,null,null);
    }

    void status(JSONObject state) {
        if(!host.nativeBrowsing())return;
        only=state.optBoolean("only",true);
        ready=state.optBoolean("ready");
        if(!state.isNull("error")) {
            host.toast(state.optString("error"));
            saved=0;
        }
        if(saved>0) {
            long id=saved;
            saved=0;
            stream.reviewSaved(id);
            return;
        }
        String[] actions={"Open torrent file","Open link","Stream history",
                ready?"Change HTTPS proxy":"Set up HTTPS proxy",
                only?"Proxy only · On":"Proxy only · Off","Remove proxy"};
        if(!ready)actions=java.util.Arrays.copyOf(actions,5);
        AppPrompt.choose(host,"Stream",actions,-1,index->{
            switch(index) {
                case 0: stream.pick(); break;
                case 1: AppPrompt.streamInput(host,false,values -> link(values[0].trim())); break;
                case 2: host.streamHistory(); break;
                case 3: proxy(); break;
                case 4: stream.setProxyOnly(!only); break;
                case 5:
                    AppPrompt.confirm(host,"Remove proxy?","Video links will be blocked until you add a proxy.",
                            "Remove","Cancel",true,()->stream.configure("","",""));
                    break;
            }
        },null);
    }

    private void proxy() {
        AppPrompt.streamInput(host,true,values->{
            if(values[0].trim().isEmpty()) {host.toast("Enter an HTTPS proxy address.");return;}
            stream.configure(values[0].trim(),values[1],values[2]);
        });
    }

    private void consent(Runnable approved) {
        if(only){stream.clear();return;}
        AppPrompt.confirm(host,"Allow direct torrent access?",
                "Trackers, peers and discovery nodes can see your IP address and torrent ID. This applies to this session only.",
                "Allow once","Cancel",true,approved).onCancelled(stream::clear);
    }

    private void link(String url) {
        if(url.regionMatches(true,0,"magnet:?",0,8)&&!only) {
            Runnable direct=()->consent(()->stream.openLink(url,true));
            if(!ready){direct.run();return;}
            AppPrompt.choose(host,"Open magnet",new String[]{"Use proxy","Review direct access"},-1,
                    i->{if(i==0)stream.openLink(url,false);else direct.run();},null);
        }else if(!ready) {
            proxy();
        }else stream.openLink(url,false);
    }

    void update(JSONObject data) {
        if(busy!=null) {
            AppPrompt old=busy;
            busy=null;
            old.dismiss();
        }
        if(data==null||!host.nativeBrowsing())return;
        if(data.optBoolean("pending")) {
            AppPrompt dialog=AppPrompt.loading(host,"Stream","Opening stream…");
            busy=dialog;
            dialog.onCancelled(()->{if(busy==dialog)stream.clear();});
            return;
        }
        JSONArray files=data.optJSONArray("files");
        long ticket=data.optLong("token");
        if(files==null||files.length()==0||ticket<=0) {
            stream.clear();
            host.toast(data.optString("error","No playable videos found."));
            return;
        }
        boolean once=data.optBoolean("once");
        boolean mayAsk=data.optBoolean("peerOption")&&!only&&!once;
        boolean needsDirect=!once&&(!ready||!data.optBoolean("proxyCompatible",true));
        if((needsDirect&&!mayAsk)||(only&&once)){
            stream.clear();
            if(!ready)proxy();
            else host.toast("Choose a torrent with a proxy-compatible source.");
            return;
        }
        String[] names=new String[files.length()];
        for(int i=0;i<files.length();i++)names[i]=files.optJSONObject(i).optString("title","Video");
        AppPrompt.choose(host,"Choose a video",names,-1,index->{
            int id=files.optJSONObject(index).optInt("id");
            Runnable regular=()->stream.play(LocalInterface.object("action","torrentPlay","token",ticket,"id",id));
            Runnable direct=()->consent(()->stream.play(LocalInterface.object("action","torrentPlayOnce","token",ticket,"id",id)));
            if(needsDirect)direct.run();
            else if(mayAsk)AppPrompt.choose(host,"Play torrent",new String[]{"Use proxy","Review direct access"},-1,
                    i->{if(i==0)regular.run();else direct.run();},null).onCancelled(stream::clear);
            else regular.run();
        },null).onCancelled(stream::clear);
    }
}
