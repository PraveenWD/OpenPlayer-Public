package org.openplayer.app;

import android.content.Context;
import android.net.Uri;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/** Catalog writes use the disk executor. Stateless lookups may run concurrently. */
final class Catalog {
    static { System.loadLibrary("open_player_core"); }
    private static native String request(String json);
    static native void saveShelf(long id,String imdb,String genres,String year,String released,boolean full);
    static native byte[] streamArtwork(String url);
    static native byte[] shelfImage(long id,String role);
    static native void saveShelfImage(long id,String imdb,String role,byte[] data);
    static native void clearShelves(boolean all);

    private static JSONObject command(String command, Object... pairs) throws JSONException {
        JSONObject payload = new JSONObject().put("cmd", command);
        for (int i = 0; i < pairs.length; i += 2) {
            payload.put((String) pairs[i], pairs[i + 1]);
        }
        String raw = request(payload.toString());
        if (raw == null) throw new JSONException("Library unavailable");
        JSONObject response = new JSONObject(raw);
        if (response.has("error")) throw new JSONException(response.getString("error"));
        return response;
    }

    static void open(Context context) throws JSONException {
        File db = new File(context.getNoBackupFilesDir(), "library.sqlite");
        command("open", "path", db.getAbsolutePath());
    }

    static final class Video {
        final long id, position, duration;
        final String title, name, metadataId;
        final Uri uri;
        final int season, episode, serverMediaId;
        final boolean stream;
        final boolean finished, hidden, audioOnly;

        Video(JSONObject item) throws JSONException {
            id = item.getLong("id");
            serverMediaId = id == LocalSession.GUEST ? item.optInt("mediaId") : 0;
            uri = Uri.parse(item.getString("location"));
            stream=id!=LocalSession.GUEST&&id>0&&"opstream".equals(uri.getScheme());
            name = item.getString("name");
            title = item.getString("title");
            position = item.getLong("position");
            duration = item.getLong("duration");
            season = item.optInt("season", -1);
            episode = item.optInt("episode", -1);
            hidden = item.optBoolean("hidden");
            audioOnly=item.optBoolean("audioOnly");
            finished = item.getBoolean("finished");
            Object match=item.opt("metadataId");
            metadataId=id>0&&id!=LocalSession.GUEST&&!audioOnly&&match instanceof String
                    &&MovieFacts.validId((String)match)?(String)match:null;
        }

        String lookupTitle(){return metadataId==null?title:metadataId;}

        String label() {
            return episode < 0 ? title : String.format(Locale.ROOT, "%s  ·  S%02d E%02d", title, season, episode);
        }

        String meta() {
            String line = episode < 0 ? name.substring(name.lastIndexOf('.') + 1).toUpperCase(Locale.ROOT)
                    : "Season " + season + "    ·    Episode " + episode;
            if (duration > 0) line += "    ·    " + formatTime(duration);
            return line;
        }

        String action() { return position > 0 ? "Resume" : finished ? "Play again" : "Play"; }
    }

    static final class Row {
        final Video current;
        final List<Video> entries = new ArrayList<>();
        Row(JSONObject row, List<Video> videos) throws JSONException {
            current = videos.get(row.getInt("current"));
            JSONArray indexes = row.getJSONArray("entries");
            for (int j = 0; j < indexes.length(); j++) entries.add(videos.get(indexes.getInt(j)));
        }

        boolean matches(String query) {
            for (Video item : entries) {
                if (item.name.toLowerCase(Locale.ROOT).contains(query)
                        || item.title.toLowerCase(Locale.ROOT).contains(query)) return true;
            }
            return false;
        }
    }

    static final class Shelf {
        final String title;
        final List<Row> rows = new ArrayList<>();
        Shelf(String name,List<Row> entries) { title=name; rows.addAll(entries); }
        Shelf(JSONObject object, List<Row> all) throws JSONException {
            title = object.getString("title");
            JSONArray numbers = object.getJSONArray("rows");
            for (int i=0; i<numbers.length(); i++) rows.add(all.get(numbers.getInt(i)));
        }
    }

    static final class Library {
        String publicJson = "{\"items\":[],\"rows\":[],\"shelves\":[]}";
        JSONObject scenes=new JSONObject();
        JSONArray matches;
        JSONArray playlists=new JSONArray();

        JSONObject playlist(long listId,long video) {
            if(listId<0||video<=0)return null;
            for(int i=0;i<playlists.length();i++){
                JSONObject list=playlists.optJSONObject(i);
                if(list==null||list.optLong("id",-1)!=listId)continue;
                JSONArray ids=list.optJSONArray("ids");
                if(ids!=null)for(int k=0;k<ids.length();k++){
                    if(ids.optLong(k)==video)return list;
                }
            }
            return null;
        }

        Video following(JSONObject list,long id) {
            JSONArray ids=list.optJSONArray("ids");
            if(ids!=null)for(int k=0;k<ids.length();k++) {
                if(ids.optLong(k)!=id)continue;
                if(k+1<ids.length())return find(ids.optLong(k+1));
                if(list.optBoolean("looping"))return find(ids.optLong(0));
                break;
            }
            return null;
        }
        final List<Shelf> shelves = new ArrayList<>();
        final List<Row> rows = new ArrayList<>();
        final List<Video> videos = new ArrayList<>();

        Video find(long id) {
            for (Video item : videos) if (item.id == id) return item;
            return null;
        }

        Video next(long id) {
            for (Row row : rows) {
                for (int i = 0; i + 1 < row.entries.size(); i++) {
                    if (row.entries.get(i).id == id) return row.entries.get(i + 1);
                }
            }
            return null;
        }
    }

    static JSONObject streamTracks(long id,JSONObject value)throws JSONException{
        JSONObject result=command("streamTracks","id",id,"value",value==null?JSONObject.NULL:value.toString());
        if(value!=null||result.isNull("info"))return new JSONObject();
        return new JSONObject(result.getString("info"));
    }

    static Library read() throws JSONException {
        return readSnapshot(command("list"));
    }

    static Library readSnapshot(JSONObject snapshot) throws JSONException {
        Library library = new Library();
        JSONArray videos = snapshot.getJSONArray("items");
        for (int i = 0; i < videos.length(); i++) library.videos.add(new Video(videos.getJSONObject(i)));
        // The UI receives stable IDs only, never content grants or storage paths.
        for (int i=0;i<videos.length();i++) {
            JSONObject entry=videos.getJSONObject(i);
            entry.remove("location");
            if(library.videos.get(i).stream)entry.put("stream",true).put("streamed",entry.optLong("played")>0);
            entry.remove("name");
            if(library.videos.get(i).metadataId==null)entry.remove("metadataId");
        }
        library.scenes=snapshot.getJSONObject("scenes");
        library.matches=snapshot.optJSONArray("matches");
        library.playlists=snapshot.getJSONArray("playlists");
        snapshot.remove("playlists");
        library.publicJson=snapshot.toString();
        JSONArray rows = snapshot.getJSONArray("rows");
        for (int i = 0; i < rows.length(); i++) library.rows.add(new Row(rows.getJSONObject(i), library.videos));
        JSONArray shelves = snapshot.getJSONArray("shelves");
        for (int i=0; i<shelves.length(); i++) library.shelves.add(new Shelf(shelves.getJSONObject(i),library.rows));
        return library;
    }

    static JSONObject editPlaylist(JSONObject change) throws JSONException {
        return command("editPlaylist","change",change);
    }

    static JSONArray discover(JSONArray files) throws JSONException {
        return command("discover", "files", files).getJSONArray("indexes");
    }

    static JSONObject lookup(JSONObject query, String data, String id) throws JSONException {
        return command("lookup", "query", query, "results", data, "id", id);
    }

    static JSONObject aliasLookup(JSONObject query,String results,String aliases) throws JSONException {
        return command("lookup","query",query,"results",results,"aliases",aliases);
    }

    static JSONObject details(JSONObject query,String metadata,String id,JSONObject summary) throws JSONException {
        return command("lookup","query",query,"results",metadata,"id",id,"summary",summary).optJSONObject("facts");
    }

    static JSONObject portraits(String id,String cast,String people,String media) throws JSONException {
        return command("portraits","id",id,"cast",cast,"people",people,"media",media);
    }

    static JSONArray add(JSONArray sources) throws JSONException {
        return command("import", "sources", sources).getJSONArray("ids");
    }

    static JSONObject label(boolean audio,int index,JSONObject track) {
        try{return command("trackLabel","audio",audio,"index",index,"track",track);}
        catch(JSONException ex){return LocalInterface.object("name","Track "+index,"language","Track "+index);}
    }
    static JSONObject choices(long id,JSONObject pref)throws JSONException{
        return command("trackChoices","id",id,"value",pref);
    }
    static void scene(long id,Long position) throws JSONException {
        command("scene","id",id,"position",position);
    }

    static JSONArray marks(long id,Long position,Boolean keep) throws JSONException {
        return command("marks","id",id,"position",position,"keep",keep).getJSONArray("times");
    }

    static void hideEpisode(Video item) throws JSONException {
        command("hideEpisode","id",item.id);
    }

    static void watching(Video item,boolean hidden) throws JSONException {
        command("watching","id",item.id,"hidden",hidden);
    }

    static void setMetadataId(long id,String value)throws JSONException{
        // JSONObject.put(key, null) removes the key. The bridge requires an
        // explicit JSON null for a reset.
        command("setMetadataId","id",id,"value",value==null?JSONObject.NULL:value);
    }

    static void remove(Video item) throws JSONException { command("forget", "id", item.id); }

    static void clearLibrary() throws JSONException { command("clearLibrary"); }

    // Internal only. Paths and grants are never supplied by, or echoed to, the WebView.
    static JSONArray removeMissing(JSONArray entries) throws JSONException {
        JSONArray removed=new JSONArray();
        for (int start=0;start<entries.length();start+=128) {
            JSONArray batch=new JSONArray();
            int end=Math.min(start+128,entries.length());
            for(int i=start;i<end;i++) batch.put(entries.get(i));
            JSONArray ids=command("removeMissing","entries",batch).getJSONArray("ids");
            for(int i=0;i<ids.length();i++) removed.put(ids.getLong(i));
        }
        return removed;
    }

    static void progress(long id, long position, long duration, boolean ended) throws JSONException {
        if (id == LocalSession.GUEST) return;
        if (ended || (duration > 0 && position > 0)) {
            command("progress", "id", id, "position", position, "duration", duration, "ended", ended);
        }
    }

    static void attach(long id, JSONArray subtitles) throws JSONException {
        command("attach", "id", id, "subtitles", subtitles);
    }

    static JSONArray captions(long id) throws JSONException {
        return command("captions", "id", id).getJSONArray("tracks");
    }

    static String formatTime(long ms) {
        long seconds = Math.max(0, ms) / 1000;
        return seconds < 3600
                ? String.format(Locale.ROOT, "%d:%02d", seconds / 60, seconds % 60)
                : String.format(Locale.ROOT, "%d:%02d:%02d", seconds / 3600, seconds / 60 % 60, seconds % 60);
    }
}
