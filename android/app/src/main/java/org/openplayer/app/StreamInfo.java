package org.openplayer.app;

import android.content.Context;
import androidx.media3.common.C;
import androidx.media3.common.Format;
import androidx.media3.common.MediaItem;
import androidx.media3.common.MimeTypes;
import androidx.media3.common.TrackGroup;
import androidx.media3.exoplayer.source.TrackGroupArray;
import androidx.media3.inspector.MetadataRetriever;
import java.util.concurrent.TimeUnit;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** Read the local container description. No ExoPlayer, audio sink or playback
 * commands are involved in opening, changing or closing the selector. */
@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
final class StreamInfo {
    final long id;
    final JSONArray audio=new JSONArray(),subtitles=new JSONArray(),files;
    private int width,height;
    private long duration;
    private int sound,text;

    static JSONObject label(Format f,boolean sound,int index) {
        boolean ad=(f.roleFlags&C.ROLE_FLAG_DESCRIBES_VIDEO)!=0;
        boolean cc=(f.roleFlags&(C.ROLE_FLAG_CAPTION|C.ROLE_FLAG_DESCRIBES_MUSIC_AND_SOUND))!=0;
        return Catalog.label(sound,index,LocalInterface.object(
            "language",f.language==null?"":f.language, "title",f.label==null?"":f.label,
            "codec",f.sampleMimeType==null?"":f.sampleMimeType,"channels",f.channelCount,
            "bitrate",f.averageBitrate,"ad",ad,"cc",cc,"atmos",MimeTypes.AUDIO_E_AC3_JOC.equals(f.sampleMimeType)));
    }
    static JSONObject fileLabel(JSONObject file,int index){
        return Catalog.label(false,index,LocalInterface.object(
            "language",file.optString("language",""),"title",file.optString("name","")));
    }
    static int external(JSONObject pref,JSONArray files){
        int sub=pref.optInt("subtitles");
        if(sub>=-1)return sub;
        String link=pref.optString("external","");
        for(int i=0;i<files.length()&&i<256;i++){
            JSONObject file=files.optJSONObject(i);
            if(file!=null&&!link.isEmpty()&&link.equals(file.optString("location")))return -2-i;
        }
        return 0;
    }

    static void remember(long id,androidx.media3.common.Tracks groups)throws JSONException{
        JSONArray audio=new JSONArray(),text=new JSONArray();
        int width=0,height=0;
        for(androidx.media3.common.Tracks.Group group:groups.getGroups()){
            int type=group.getType();
            for(int i=0;i<group.length&&i<256;i++){
                Format f=group.getTrackFormat(i);
                if(type==C.TRACK_TYPE_VIDEO&&f.width>width&&f.height>0){
                    width=f.width;height=f.height;
                }else if(type==C.TRACK_TYPE_AUDIO||type==C.TRACK_TYPE_TEXT){
                    JSONArray out=type==C.TRACK_TYPE_AUDIO?audio:text;
                    if(out.length()>=256)break;
                    int n=out.length()+1;
                    out.put(label(f,type==C.TRACK_TYPE_AUDIO,n).put("id",n));
                }
            }
        }
        if(audio.length()>0||text.length()>0)Catalog.streamTracks(id,
                LocalInterface.object("audio",audio,"subtitles",text,"width",width,"height",height));
    }
    private static void copy(JSONArray from,JSONArray to)throws JSONException{
        if(from!=null)for(int i=0;i<from.length()&&i<256;i++)to.put(from.getJSONObject(i));
    }

    StreamInfo(Context context,Catalog.Video item)throws JSONException {
        id=item.id;
        duration=item.duration;
        files=Catalog.captions(id);
        if(item.stream){
            JSONObject cached=Catalog.streamTracks(id,null);
            copy(cached.optJSONArray("audio"),audio);
            copy(cached.optJSONArray("subtitles"),subtitles);
            width=cached.optInt("width");
            height=cached.optInt("height");
        }else try(MetadataRetriever reader=new MetadataRetriever.Builder(context,MediaItem.fromUri(item.uri)).build()){
            TrackGroupArray groups=reader.retrieveTrackGroups().get(5,TimeUnit.SECONDS);
            for(int g=0;g<groups.length&&g<256;g++){
                TrackGroup group=groups.get(g);
                for(int i=0;i<group.length&&i<256;i++){
                    Format f=group.getFormat(i);
                    if(group.type==C.TRACK_TYPE_VIDEO && f.width>width && f.height>0){
                        width=f.width;height=f.height;
                    }else if(group.type==C.TRACK_TYPE_AUDIO||group.type==C.TRACK_TYPE_TEXT){
                        boolean sound=group.type==C.TRACK_TYPE_AUDIO;
                        JSONArray out=sound?audio:subtitles;
                        if(out.length()>=256)break;
                        int n=out.length()+1;
                        out.put(label(f,sound,n).put("id",n));
                    }
                }
            }
            if(duration<=0)duration=Math.max(0,reader.retrieveDurationUs().get(1,TimeUnit.SECONDS)/1000L);
        }catch(InterruptedException ex){Thread.currentThread().interrupt();}
        catch(Exception ignored){ /* Attached files remain selectable. */ }
        JSONObject prefs=Catalog.choices(id,null);
        sound=prefs.optInt("audio");
        text=external(prefs,files);
        if(sound>audio.length())sound=0;
        if(text>subtitles.length())text=0;
        for(int i=0;i<files.length()&&i<256;i++){
            JSONObject file=files.optJSONObject(i);
            if(file!=null)subtitles.put(fileLabel(file,i+1).put("id",-2-i).put("file",true));
        }
    }

    JSONObject visible(){
        return LocalInterface.object("id",id,"audio",audio,"subtitles",subtitles,
            "width",width,"height",height,"duration",duration,
            "selected",LocalInterface.object("audio",sound,"subtitles",text));
    }
    JSONObject select(String kind,int track)throws JSONException{
        boolean isAudio=kind.equals("audio");
        if(!isAudio&&!kind.equals("subtitles"))throw new JSONException("Invalid track type");
        JSONArray options=isAudio?audio:subtitles;
        boolean valid=track==0||(!isAudio&&track==-1);
        for(int i=0;!valid&&i<options.length();i++)valid=options.getJSONObject(i).getInt("id")==track;
        if(!valid)throw new JSONException("Unknown track");
        if(isAudio)sound=track;else text=track;
        JSONObject choices=LocalInterface.object("audio",sound,"subtitles",text);
        if(text< -1)choices.put("external",files.getJSONObject(-text-2).getString("location"));
        return choices;
    }
}
