package org.openplayer.app;

import org.json.JSONArray;
import org.json.JSONException;

/** An in-memory catalogue with no media, cached covers, credits or network. */
final class OtherTitles {
    static Catalog.Library library() throws JSONException {
        JSONArray items = new JSONArray(), rows = new JSONArray();
        String[] titles = {"Detour", "The Rain", "Last Tide", "Last Tide", "Night Train"};
        for (int i=0; i<titles.length; i++) {
            boolean show = i==2 || i==3;
            items.put(LocalInterface.object("id",8101+i,"title",titles[i],"name",titles[i]+".mp4",
                    "location","file:///nonexistent/open-player-test-"+i+".mp4",
                    "position",0,"duration",0,"finished",false,
                    "season",show ? 1 : org.json.JSONObject.NULL,
                    "episode",show ? i-1 : org.json.JSONObject.NULL));
            if (i!=3) rows.put(LocalInterface.object("current",i,"entries",
                    show ? new JSONArray().put(2).put(3) : new JSONArray().put(i)));
        }
        return Catalog.readSnapshot(LocalInterface.object("items",items,"rows",rows,
                "shelves",new JSONArray().put(LocalInterface.object("title","Recently Added",
                        "rows",new JSONArray().put(0).put(1).put(2).put(3))),
                "scenes",new org.json.JSONObject(),"playlists",new JSONArray()));
    }
}
