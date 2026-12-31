package org.openplayer.app;

import androidx.media3.common.C;
import androidx.media3.common.Format;
import androidx.media3.common.MimeTypes;
import androidx.media3.common.TrackSelectionOverride;
import androidx.media3.common.Tracks;

import org.json.JSONArray;

import java.math.BigDecimal;
import java.util.List;
import java.util.regex.Pattern;

/** Live Media3 video choices. IDs use the same group and index as audio and text. */
@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
final class VideoTracks {
    private static final Pattern ART=Pattern.compile(
            "(?i)(?:album[ _-]*(?:art(?:work)?|cover)|cover(?:[ _-]*(?:art(?:work)?|image|\\((?:front|back)\\)))?"
                    +"|attached[ _-]*pic(?:ture)?|thumbnails?(?:[ _-]*[0-9]+)?|poster)");
    private Tracks snapshot;
    private JSONArray rows;

    private static boolean visible(Format format){
        // Image tracks, seek thumbnails and depth maps are not camera angles.
        if((format.roleFlags&C.ROLE_FLAG_TRICK_PLAY)!=0
                ||format.tileCountHorizontal>0||format.tileCountVertical>0
                ||format.auxiliaryTrackType!=C.AUXILIARY_TRACK_TYPE_UNDEFINED
                &&format.auxiliaryTrackType!=C.AUXILIARY_TRACK_TYPE_ORIGINAL)return false;
        if(format.sampleMimeType!=null&&!MimeTypes.isVideo(format.sampleMimeType))return false;
        if(MimeTypes.VIDEO_MJPEG.equals(format.sampleMimeType)&&!(format.frameRate>0))return false;
        return format.label==null||!ART.matcher(format.label.trim()).matches();
    }

    private static String name(Format format,int number){
        StringBuilder text=new StringBuilder("Video ").append(number);
        if(format.width>0&&format.height>0)
            text.append(" · ").append(format.width).append(" × ").append(format.height);
        if(Float.isFinite(format.frameRate)&&format.frameRate>0){
            long thousandths=Math.round(format.frameRate*1000.0);
            if(thousandths>0)text.append(" · ").append(BigDecimal.valueOf(thousandths,3)
                    .stripTrailingZeros().toPlainString()).append(" fps");
        }
        return text.toString();
    }

    JSONArray rows(Tracks tracks){
        // Tracks is immutable. Reuse its formatted rows across playback ticks.
        if(snapshot==tracks)return rows;
        JSONArray result=new JSONArray();
        List<Tracks.Group> groups=tracks.getGroups();
        for(int g=0;g<groups.size()&&g<=0x7fff;g++){
            Tracks.Group group=groups.get(g);
            if(group.getType()!=C.TRACK_TYPE_VIDEO)continue;
            for(int index=0;index<group.length&&index<65536;index++){
                Format format=group.getTrackFormat(index);
                if(!visible(format))continue;
                result.put(LocalInterface.object("id",g*65536+index,"name",name(format,result.length()+1),
                        "selected",group.isTrackSelected(index),"unsupported",!group.isTrackSupported(index)));
            }
        }
        snapshot=tracks;
        rows=result;
        return result;
    }

    static TrackSelectionOverride selection(Tracks tracks,long id){
        if(id<0||id>Integer.MAX_VALUE)return null;
        int g=(int)id/65536,index=(int)id%65536;
        List<Tracks.Group> groups=tracks.getGroups();
        if(g>=groups.size())return null;
        Tracks.Group group=groups.get(g);
        if(group.getType()!=C.TRACK_TYPE_VIDEO||index>=group.length
                ||!group.isTrackSupported(index)||!visible(group.getTrackFormat(index)))return null;
        return new TrackSelectionOverride(group.getMediaTrackGroup(),index);
    }
}
