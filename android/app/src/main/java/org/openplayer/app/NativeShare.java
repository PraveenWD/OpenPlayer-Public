package org.openplayer.app;

import org.json.JSONArray;
import org.json.JSONObject;
import java.util.ArrayList;

/** Local file sharing for devices running without the embedded interface. */
final class NativeShare {
    private final MainActivity host;
    private final LocalServer server;
    private boolean pending, finding, allowDiscovery;

    NativeShare(MainActivity host, LocalServer server) {
        this.host=host;
        this.server=server;
    }
    void cancel(){ pending=false; finding=false; }

    private final class Menu {
        final ArrayList<String> labels=new ArrayList<>();
        final ArrayList<Runnable> actions=new ArrayList<>();
        void add(String label,Runnable click){labels.add(label);actions.add(click);}
        void show(String title){
            AppPrompt.choose(host,title,labels.toArray(new String[0]),-1,i->actions.get(i).run(),null).privatePanel();
        }
    }

    private void run(Runnable action){
        pending=true;
        action.run();
        changed();
    }
    void changed(){
        if(!pending)return;
        JSONObject data=server.status();
        if(data.optBoolean("scanning")||data.optBoolean("connecting")||data.optBoolean("adding"))return;
        host.runOnUiThread(()->{
            if(!pending)return;
            // The file picker can post its result before the activity returns.
            if(!host.onScreen())return;
            pending=false;
            if(finding){
                finding=false;
                nearby(data.optJSONArray("rooms"));
            }else open();
        });
    }
    private void nearby(JSONArray rooms){
        if(rooms==null||rooms.length()==0){
            AppPrompt.confirm(host,"Local Server","No hosts found on this Wi-Fi.",
                    "Refresh","Back",false,this::discover);
            return;
        }
        Menu menu=new Menu();
        for(int i=0;i<rooms.length();i++){
            String room=rooms.optString(i);
            menu.add("Open Player · "+room,()->AppPrompt.castCode(host,room,code->run(()->server.join(room,code))));
        }
        menu.add("Refresh",this::discover);
        menu.show("Connect to a server");
    }
    private void discover(){
        finding=true;
        run(server::scan);
    }
    private void chooseTitle(){
        Menu menu=new Menu();
        for(Catalog.Video video:host.library.videos){
            if(video.id>0 && video.id!=LocalSession.GUEST && !video.stream)
                menu.add(video.label(),()->server.shareTitle(video));
        }
        menu.add("Browse files",()->run(()->server.pick(true)));
        menu.show("Share a movie");
    }
    // Direct sharing is limited to the one reviewed handle. File and folder
    // pickers belong only to the separate Local Share flow.
    void reviewTitle(Catalog.Video video,long id){
        String kind=video.audioOnly?"audio":video.episode>=0?"episode":"movie";
        AppPrompt prompt=AppPrompt.confirm(host,"Share this "+kind+"?",video.label()+
                "\n\nPaired devices can read this entire file.",
                "Start sharing","Cancel",false,()->run(()->server.startTitle(id)));
        prompt.onCancelled(()->server.cancelTitle(id));
    }
    private void review(JSONObject item){
        long id=item.optLong("reviewId");
        Menu menu=new Menu();
        menu.add("Only this file",()->run(()->server.editReview(id,true)));
        menu.add("Exclude this file",()->run(()->server.editReview(id,false)));
        menu.add("Back",this::open);
        menu.show(item.optString("title"));
    }
    private void reviewMenu(Menu menu,JSONArray items,JSONObject addition){
        if(items==null||items.length()==0)return;
        long folder=addition==null?0:addition.optJSONObject("folder").optLong("id");
        menu.add(addition==null?"Start sharing":"Share selected files",()->
            AppPrompt.confirm(host,"Share "+items.length()+" file(s)?",
                "Paired devices can read each entire file and its folder name.",
                "Share","Cancel",false,()->run(()->{if(addition==null)server.start();else server.add(folder);})));
        menu.add("Discard selection",()->run(()->{if(addition==null)server.clear();else server.discard(folder);}));
        for(int i=0;i<items.length();i++){
            JSONObject item=items.optJSONObject(i);
            menu.add(item.optString("title"),()->review(item));
        }
    }
    void open(boolean allowDiscovery){
        this.allowDiscovery=allowDiscovery;
        open();
    }
    private void open(){
        if(!host.onScreen()||host.frontend!=null)return;
        if(host.session.busy()){host.toast("Leave Watch Party before sharing files.");return;}
        if(server.casting()){host.toast("Stop casting before sharing files.");return;}
        JSONObject data=server.status();
        String message=data.optString("message","");
        if(!message.isEmpty())host.toast(message);
        String title="Local Server";
        Menu menu=new Menu();
        JSONArray items=data.optJSONArray("items");
        if(server.guest()){
            if(items!=null)for(int i=0;i<items.length();i++){
                JSONObject item=items.optJSONObject(i);
                menu.add(item.optString("title"),()->server.play(item.optLong("id")));
            }
            menu.add("Refresh",this::open);
            menu.add("Disconnect",server::leave);
        }else if("host".equals(data.optString("role"))){
            String pin=data.optString("code","");
            title+=" · "+data.optString("room");
            if(pin.length()==8)title+="\n"+pin.substring(0,4)+" "+pin.substring(4);
            JSONObject addition=data.optJSONObject("pending");
            if(addition!=null)reviewMenu(menu,addition.optJSONArray("items"),addition);
            else{
                menu.add("Add file",()->run(()->server.pick(true)));
                menu.add("Add folder",()->run(server::pick));
            }
            menu.add("New code",()->run(server::renew));
            if(pin.length()==8)menu.add("Cancel code",()->run(server::cancelCode));
            menu.add("Refresh devices",this::open);
            JSONArray devices=data.optJSONArray("devices");
            if(devices!=null)for(int i=0;i<devices.length();i++){
                int id=devices.optInt(i);
                menu.add("Disconnect device "+id,()->run(()->server.kick(id)));
            }
            menu.add("Stop sharing",server::leave);
            if(items!=null)for(int i=0;i<items.length();i++){
                JSONObject item=items.optJSONObject(i);
                menu.add("Unshare · "+item.optString("title"),()->run(()->server.unshare(item.optLong("id"))));
            }
        }else{
            if(items==null||items.length()==0){
                ArrayList<AppPrompt.Action> actions=new ArrayList<>();
                actions.add(new AppPrompt.Action("play","Share a movie","Choose one title from your library.",this::chooseTitle));
                actions.add(new AppPrompt.Action("folder","Share a folder","Review your files before sharing.",()->run(server::pick)));
                if(allowDiscovery)actions.add(new AppPrompt.Action("network","Find a server","Use a code from another device.",this::discover));
                AppPrompt.menu(host,title,null,null,actions.toArray(new AppPrompt.Action[0]));
                return;
            }
            menu.add("Add file",()->run(()->server.pick(true)));
            menu.add("Add folder",()->run(server::pick));
            reviewMenu(menu,items,null);
        }
        menu.show(title);
    }
}
