package org.openplayer.app;

import android.animation.ValueAnimator;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RadialGradient;
import android.graphics.Shader;
import android.media.AudioManager;
import android.media.ToneGenerator;
import android.view.View;
import android.view.ViewGroup;
import org.json.JSONArray;
import org.json.JSONObject;
import java.util.ArrayList;

/** Local Server's single-title flow for Android devices using native controls. */
final class NativeCast {
    private final MainActivity host;
    private final LocalServer server;
    private AppPrompt waiting;
    private boolean sending, joining;
    private int generation;

    NativeCast(MainActivity host, LocalServer server){this.host=host;this.server=server;}

    void open(){
        if(!host.onScreen())return;
        if(server.casting()||server.guest()){status();return;}
        if(server.engaged()||host.session.busy()){host.toast("End the current sharing session first.");return;}
        if(host.player!=null&&!host.player.isPreview()){
            long id=host.player.item.id;
            if(host.player.castPosition(id)<0){host.toast("Wait for playback to start.");return;}
            send(host.player.item,false);
        }else{
            ArrayList<Catalog.Video> titles=new ArrayList<>();
            for(Catalog.Video video:host.library.videos)
                if(video.id>0&&video.id!=LocalSession.GUEST&&!video.hidden)titles.add(video);
            AppPrompt.menu(host,"Cast","Built-in Cast",null,
                    new AppPrompt.Action("play","Cast a title",titles.isEmpty()?"Add a local file first":
                            "Send on the same Wi‑Fi",titles.isEmpty()?null:()->chooseTitle(titles)),
                    new AppPrompt.Action("network","Receive Cast","Watch or listen here",this::receive),
                    mirrorAction());
        }
    }

    private void chooseTitle(ArrayList<Catalog.Video> titles){
        String[] labels=new String[titles.size()];
        for(int i=0;i<titles.size();i++)labels[i]=titles.get(i).label()+"    ·    "+titles.get(i).meta();
        AppPrompt.choose(host,"Cast a title",labels,-1,index->{
            Catalog.Video selected=host.library.find(titles.get(index).id);
            if(selected==null){host.toast("Video unavailable.");return;}
            title(selected);
        },null);
    }

    private AppPrompt.Action mirrorAction(){
        return new AppPrompt.Action("cast","Device Cast",
                "Mirror Android screen",server::mirror);
    }

    private void receive(){
        waitFor("Looking for screens on this Wi-Fi…",false,false);
        server.scan();
        changed();
    }

    void title(Catalog.Video item){
        if(!host.onScreen())return;
        if(server.casting()||server.guest()){status();return;}
        if(server.engaged()||host.session.busy()){host.toast("End the current sharing session first.");return;}
        if(item.stream){
            AppPrompt.menu(host,"Cast",item.label(),"Start the stream here first. You choose when to share it.",
                new AppPrompt.Action("play","Play to cast",item.title,()->host.torrent.openNative(item.id,server::castScreen)),
                mirrorAction());
            return;
        }
        send(item,true);
    }

    private void send(Catalog.Video item,boolean details){
        ArrayList<AppPrompt.Action> actions=new ArrayList<>();
        if(!item.audioOnly) actions.add(new AppPrompt.Action("network","Video & audio",
                "Play on another Open Player on the same Wi-Fi.",()->confirmSend(item,details,false)));
        if(item.audioOnly) actions.add(new AppPrompt.Action("wave","Share audio",
                "Listen on another device with audio visuals.",()->confirmSend(item,details,true)));
        else actions.add(new AppPrompt.Action("wave","Audio only",
                "To stream only the audio from a movie, cast from Windows.",null));
        if(item.stream)actions.add(new AppPrompt.Action("network","Watch Party",
                "Watch this stream together in sync.",host.session::partyScreen));
        actions.add(mirrorAction());
        AppPrompt.menu(host,"Cast","Built-in Cast",item.label(),actions.toArray(new AppPrompt.Action[0]));
    }

    private void confirmSend(Catalog.Video item,boolean details,boolean audioOnly){
        AppPrompt.confirm(host,"Cast this title?",
                (details?"Pair another screen on this Wi-Fi. ":"Playback will pause here. ")+
                "The paired device can read this entire file."+
                (item.stream?" Streaming continues until you stop casting.":""),
                audioOnly?"Share audio":"Start casting","Cancel",false,()->{
            waitFor("Starting Cast…",true,false);
            server.cast(item.id,details,audioOnly);
            changed();
        });
    }

    private void waitFor(String label,boolean start,boolean join){
        int token=++generation;
        sending=start;joining=join;
        waiting=AppPrompt.loading(host,"Cast",label);
        waiting.onCancelled(()->{ if(token==generation){close();server.leave();} });
    }

    void close(){
        generation++;
        if(waiting!=null){ waiting.onCancelled(null);waiting.dismiss();waiting=null; }
    }

    void changed(){
        if(waiting==null||!host.onScreen())return;
        JSONObject data=server.status();
        if(data.optBoolean("scanning")||data.optBoolean("connecting"))return;
        close();
        if(server.casting()){
            status();
            return;
        }
        if(server.guest()){
            JSONObject media=LocalServer.entry(data.optJSONArray("items"),1);
            if(joining&&media!=null&&media.has("castAt"))
                server.play(LocalInterface.object("action","serverPlay","id",1));
            else status();
            return;
        }
        JSONArray rooms=data.optJSONArray("rooms");
        if(sending||joining||rooms==null||rooms.length()==0){
            String error=data.optString("message","");
            AppPrompt.confirm(host,"Cast",error.isEmpty()?"No screens found. Start Cast on the other device and use the same Wi-Fi.":error,
                    "Try again","Close",false,this::open);
            return;
        }
        String[] screens=new String[rooms.length()+1];
        for(int i=0;i<rooms.length();i++)screens[i]="Open Player · "+rooms.optString(i);
        screens[rooms.length()]="Refresh";
        AppPrompt.choose(host,"Nearby servers",screens,-1,index->{
            if(index==rooms.length()){receive();return;}
            String room=rooms.optString(index);
            AppPrompt.castCode(host,room,code->{
                waitFor("Connecting…",false,true);
                server.join(room,code);
                changed();
            });
        },null);
    }

    private void status(){
        JSONObject data=server.status();
        JSONArray items=data.optJSONArray("items");
        JSONObject film=LocalServer.entry(items,1);
        if(film==null||!film.has("castAt")){
            host.toast("Open Share to manage this connection.");
            return;
        }
        String title=film.optString("title");
        if(server.guest()){
            AppPrompt.choose(host,title,new String[]{"Watch here","Listen here","Disconnect"},-1,i->{
                if(i==2)server.leave();
                else server.play(LocalInterface.object("action","serverPlay","id",1,"listenOnly",i==1));
            },null);return;
        }
        long id=data.optLong("castSourceId");
        String code=data.optString("code","");
        String info=code.length()==8?"Code  "+code.substring(0,4)+" "+code.substring(4):
                data.optInt("members")+" connected";
        ArrayList<String> actions=new ArrayList<>();
        actions.add(data.optInt("following")>0?"Watch independently":
                host.player!=null&&host.player.item.id==id?"Keep watching":"Watch here");
        actions.add("New code");
        actions.add("Stop casting");
        actions.add("Refresh screens");
        JSONArray ready=data.optJSONArray("syncDevices");
        if(ready!=null)for(int n=0;n<ready.length();n++)actions.add("Sync with Device "+ready.optInt(n));
        AppPrompt sheet=AppPrompt.choose(host,"Casting · "+data.optString("room")+"\n"+info,actions.toArray(new String[0]),-1,i->{
            if(i==2){server.leave();return;}
            if(i==1){server.renew();status();return;}
            if(i==3){status();return;}
            int device=i>=4&&ready!=null?ready.optInt(i-4):0;
            server.follow(data.optString("room"),device);
            if(host.player!=null&&host.player.item.id==id){
                if(device==0)host.player.resumeHere();
            }else{
                Catalog.Video video=host.library.find(id);
                if(video!=null)host.play(video);else host.toast("Video unavailable.");
            }
        },null);
        sheet.privatePanel();
    }

    static boolean connected(JSONObject state){
        if(state==null||state.optBoolean("connecting"))return false;
        JSONArray items=state.optJSONArray("items");
        if(items==null||items.length()!=1)return false;
        JSONObject media=items.optJSONObject(0);
        if(media==null||media.isNull("castAt"))return false;
        String role=state.optString("role");
        JSONArray devices=state.optJSONArray("devices");
        return "guest".equals(role)||"host".equals(role)&&
                (state.optInt("members")>0||devices!=null&&devices.length()>0);
    }

    static void feedback(MainActivity host){
        long duration=new DiscoveryMotion(host,false).castDuration();
        int volume=host.player==null?100:host.player.castFeedbackVolume();
        AudioManager sound=(AudioManager)host.getSystemService(android.content.Context.AUDIO_SERVICE);
        if(volume>0&&sound!=null&&sound.getStreamVolume(AudioManager.STREAM_MUSIC)>0
                &&sound.getRingerMode()==AudioManager.RINGER_MODE_NORMAL){
            try{
                ToneGenerator tone=new ToneGenerator(AudioManager.STREAM_MUSIC,Math.max(1,volume*14/100));
                tone.startTone(ToneGenerator.TONE_PROP_ACK,160);
                new android.os.Handler(android.os.Looper.getMainLooper()).postDelayed(tone::release,260);
            }catch(RuntimeException ignored){ /* A silent transition is fine. */ }
        }
        if(duration<=0)return;
        ViewGroup root=host.findViewById(android.R.id.content);
        final class Wave extends View {
            final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);
            final RadialGradient[] lights=new RadialGradient[3];
            final int[] hues={0xff468dff,0xff9765ff,0xffff76b9};
            float time;
            Wave(){super(host);setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);}
            protected void onSizeChanged(int w,int h,int oldW,int oldH){
                for(int i=0;i<3;i++)lights[i]=new RadialGradient(0,0,1f,hues[i],hues[i]&0xffffff,Shader.TileMode.CLAMP);
            }
            protected void onDraw(Canvas canvas){
                int w=getWidth(),h=getHeight();
                float depth=Math.min(w,h)*.085f;
                for(int edge=0;edge<4;edge++){
                    boolean horizontal=edge%2==0;
                    for(int i=0;i<3;i++){
                        float p=(i-1)*.48f+.16f+time*.68f;
                        if(edge>1)p=1-p;
                        canvas.save();
                        canvas.translate(horizontal?w*p:edge==1?w:0,horizontal?(edge==0?0:h):h*p);
                        canvas.scale(horizontal?w*.5f:depth,horizontal?depth:h*.5f);
                        paint.setShader(lights[(i+edge)%3]);
                        paint.setAlpha(210);
                        canvas.drawCircle(0,0,1f,paint);
                        canvas.restore();
                    }
                }
            }
        }
        Wave view=new Wave();view.setAlpha(0);
        root.addView(view,new ViewGroup.LayoutParams(-1,-1));
        ValueAnimator clock=ValueAnimator.ofFloat(0,1);
        clock.setDuration(duration);
        clock.addUpdateListener(v->{
            float t=(float)v.getAnimatedValue();
            view.time=t;view.setAlpha(Math.min(1f,Math.min(t*5,(1-t)*4)));view.invalidate();
        });
        clock.addListener(new android.animation.AnimatorListenerAdapter(){
            @Override public void onAnimationEnd(android.animation.Animator a){root.removeView(view);}
        });
        clock.start();
    }
}
