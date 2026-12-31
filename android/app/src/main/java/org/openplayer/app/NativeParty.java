package org.openplayer.app;

import java.util.ArrayList;
import org.json.JSONArray;
import org.json.JSONObject;

/** The same paired room on fallback devices with no compatible WebView. */
final class NativeParty {
    private final MainActivity host;
    private final LocalSession session;
    private AppPrompt waiting;
    private boolean hosting;
    private int lastMessage;
    private static final String[] EMOJI={"❤️","😂","👏","🔥","😮","👍"};
    private static final String[] GIF={"love","laugh","cheer"};

    NativeParty(MainActivity host, LocalSession session){this.host=host;this.session=session;}

    void open(){
        if(!host.onScreen()||host.frontend!=null)return;
        if(session.joined()){controls();return;}
        if(host.server.engaged()){host.toast("Leave Local Server first.");return;}
        if(session.busy()){host.toast("Connecting…");return;}
        if(host.player!=null&&host.player.item.stream){
            PlayerScreen owner=host.player;
            AppPrompt.choose(host,"Create a group",new String[]{"Watch only","Group chat · messages, emoji and GIFs"},-1,mode->
                AppPrompt.confirm(host,owner.item.label(),"Guests can read this whole stream over Wi-Fi. Playback will pause while they join.",
                    "Host stream","Cancel",false,()->{
                        long at=owner.castPosition(owner.item.id);
                        if(at<0){host.toast("Wait for playback to start.");return;}
                        waitFor("Starting group…",true);
                        session.shareMoment(owner.item,at,mode==1);
                        if(!session.busy())close();
                    }),null);
            return;
        }
        AppPrompt.choose(host,"Watch Party",new String[]{"Create a group","Join a group"},-1,
                i->{if(i==0)chooseTitle();else discover();},null);
    }

    private void chooseTitle(){
        ArrayList<Catalog.Video> files=new ArrayList<>();
        ArrayList<String> labels=new ArrayList<>();
        for(Catalog.Video video:host.library.videos)if(!video.stream&&video.id>0&&!video.hidden){
            files.add(video);labels.add(video.label());
        }
        if(files.isEmpty()){host.toast("Add a local video or audio file first.");return;}
        AppPrompt.choose(host,"Share a title",labels.toArray(new String[0]),-1,i->{
            Catalog.Video video=files.get(i);
            AppPrompt.choose(host,"Create a group",new String[]{"Watch only","Group chat · messages, emoji and GIFs"},-1,mode->
                AppPrompt.confirm(host,video.label(),"Paired guests can read this entire file over Wi-Fi.",
                    "Host group","Cancel",false,()->{
                        waitFor("Starting group…",true);
                        session.host(video,mode==1);
                        if(!session.busy())close();
                    }),null);
        },null);
    }
    private void waitFor(String label,boolean creating){
        hosting=creating;
        lastMessage=0;
        waiting=AppPrompt.loading(host,"Watch Party",label);
        waiting.onCancelled(()->{waiting=null;session.end();});
    }
    private void close(){
        if(waiting!=null){waiting.onCancelled(null);waiting.dismiss();waiting=null;}
    }
    private void discover(){
        waitFor("Finding groups on this Wi-Fi…",false);
        session.discover();
    }
    void nearby(JSONObject result){
        if(waiting==null||host.prompt!=waiting)return;
        close();
        JSONArray rooms=result.optJSONArray("rooms");
        if(rooms==null||rooms.length()==0){
            AppPrompt.confirm(host,"Watch Party","No groups found on this Wi-Fi.","Refresh","Close",false,this::discover);
            return;
        }
        String[] labels=new String[rooms.length()];
        for(int i=0;i<labels.length;i++)labels[i]="Open Player · "+rooms.optString(i);
        AppPrompt.choose(host,"Join a group",labels,-1,i->{
            String room=rooms.optString(i);
            AppPrompt.castCode(host,room,pin->{
                if(!pin.matches("[0-9]{8}")){host.toast("Enter the 8-digit code.");return;}
                waitFor("Connecting…",false);
                session.connect(null,room+"/"+pin);
                if(!session.busy())close();
            });
        },null);
    }
    void updated(JSONObject data){
        if(data.optBoolean("connecting"))return;
        if(!session.joined()){
            close();
            if(data.has("message"))host.toast(data.optString("message"));
            return;
        }
        if(waiting!=null){
            close();
            if(hosting)host.getWindow().getDecorView().postDelayed(()->{
                if(host.onScreen()&&session.joined()&&host.prompt==null)controls();
            },600);
        }
        JSONArray log=data.optJSONArray("messages");
        if(log!=null&&log.length()>0){
            JSONObject last=log.optJSONObject(log.length()-1);
            int id=last.optInt("id");
            if(id>lastMessage&&host.onScreen()&&last.optInt("device")!=data.optInt("deviceId",0))
                host.toast("New group message");
            lastMessage=id;
        }
    }
    private void send(String kind,String text){
        if(!session.joined())return;
        session.transport(LocalInterface.object("action","partyMessage","content",LocalInterface.object("kind",kind,"text",text)));
    }
    private void chat(){
        JSONObject data=session.status();
        if(!data.optBoolean("chat"))return;
        ArrayList<String> labels=new ArrayList<>();
        labels.add("Message the room");labels.add("Emoji");labels.add("GIF");labels.add("Refresh messages");
        JSONArray log=data.optJSONArray("messages");
        String[] reactions=new String[4+(log==null?0:log.length())];
        if(log!=null)for(int i=log.length()-1;i>=0;i--){
            JSONObject m=log.optJSONObject(i);
            int id=m.optInt("device");
            if("gif".equals(m.optString("kind")))reactions[labels.size()]=m.optString("text");
            labels.add((id==data.optInt("deviceId")?"You":id==0?"Host":"Device "+id)+" · "+
                    ("gif".equals(m.optString("kind"))?"GIF · ":"")+m.optString("text"));
        }
        AppPrompt.choose(host,"Group chat",labels.toArray(new String[0]),-1,i->{
            if(i==0)AppPrompt.partyText(host,value->send("text",value));
            else if(i==1)AppPrompt.choose(host,"Emoji",EMOJI,-1,n->send("emoji",EMOJI[n]),null);
            else if(i==2)AppPrompt.choose(host,"GIF",new String[]{"❤️ Love","😂 Laugh","⭐ Cheer"},-1,n->send("gif",GIF[n]),null,GIF);
            else chat();
        },null,reactions);
    }
    private void controls(){
        JSONObject data=session.status();
        ArrayList<String> names=new ArrayList<>();
        ArrayList<Runnable> actions=new ArrayList<>();
        if(data.optBoolean("chat")){names.add("Group chat");actions.add(this::chat);}
        String heading="Watch Party";
        if(!session.guest()){
            heading+=" · "+data.optString("room");
            String code=data.optString("code","");
            if(code.length()==8)heading+="\n"+code.substring(0,4)+" "+code.substring(4);
            names.add("Refresh devices");actions.add(this::controls);
            names.add("New pairing code");actions.add(session::newCode);
            JSONArray devices=data.optJSONArray("devices");
            if(devices!=null)for(int i=0;i<devices.length();i++){
                JSONObject d=devices.optJSONObject(i);
                int id=d.optInt("id");
                boolean allowed=d.optBoolean("allowed");
                names.add((allowed?"Stop sharing controls":"Share controls")+" · Device "+id);
                actions.add(()->session.transport(LocalInterface.object("action","shareControl","room",
                        data.optString("room"),"device",id,"allowed",!allowed)));
            }
        }
        names.add(session.guest()?"Leave group":"Stop sharing");
        actions.add(()->{if(session.guest())host.closePlayer();else session.end();});
        AppPrompt.choose(host,heading,names.toArray(new String[0]),-1,i->actions.get(i).run(),null).privatePanel();
    }
}
