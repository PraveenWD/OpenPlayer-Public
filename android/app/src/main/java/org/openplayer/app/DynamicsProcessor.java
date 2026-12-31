package org.openplayer.app;

import android.content.Context;
import androidx.media3.common.C;
import androidx.media3.common.Metadata;
import androidx.media3.common.Tracks;
import androidx.media3.common.audio.BaseAudioProcessor;
import androidx.media3.extractor.metadata.id3.CommentFrame;
import androidx.media3.extractor.metadata.id3.InternalFrame;
import androidx.media3.extractor.metadata.id3.TextInformationFrame;
import androidx.media3.extractor.metadata.vorbis.VorbisComment;
import java.nio.ByteBuffer;

/**
 * Linked gain for interleaved PCM. No lookahead, extra frames or per-sample allocation.
 * The long envelope follows programme level. The short envelope tames transients.
 */
@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
final class DynamicsProcessor extends BaseAudioProcessor {
    static final String[] LEVELS={"Off","Gentle","Balanced","Strong"};
    private static final float[] THRESHOLD={1f,.55f,.35f,.21f};
    private static final float[] SLOPE={1f,.67f,.4f,.22f};
    private static final float[] DEPTH={0,.30f,.55f,.80f};
    private final int mode,compressor,normalization,mix;
    private final float[] frame=new float[8];
    private volatile float tag=1f;
    private float energy,peak,level,volume,attack,release,rms,adapt,tagStep;
    private int block;

    static DynamicsProcessor selected(Context context) {
        int mode=Options.index(context,"gain",0,3);
        int compressor=Options.index(context,"compressor",0,LEVELS.length);
        int normalization=Options.index(context,"normalize",0,LEVELS.length);
        int mix=Options.stereoMix(context);
        if(mode==0&&compressor==0&&normalization==0&&mix==0)return null;
        return new DynamicsProcessor(mode,compressor,normalization,mix);
    }

    private DynamicsProcessor(int mode,int compressor,int normalization,int mix) {
        this.mode=mode;
        this.compressor=compressor;
        this.normalization=normalization;
        this.mix=mix;
    }

    void tracks(Tracks tracks) {
        if(mode==0)return;
        // Forget the previous language's gain even if the new track has no tags.
        for(Tracks.Group group:tracks.getGroups())if(group.getType()==C.TRACK_TYPE_AUDIO){
            for(int n=0;n<group.length;n++)if(group.isTrackSelected(n)){
                float next=taggedGain(group.getTrackFormat(n).metadata,mode);
                tag=next>0?next:1f;
                return;
            }
        }
        tag=1f;
    }

    void metadata(Metadata metadata) {
        float next=taggedGain(metadata,mode);
        if(next>0)tag=next;
    }

    static float taggedGain(Metadata metadata,int mode) {
        if(metadata==null||mode==0)return 0;
        String wanted=mode==2?"REPLAYGAIN_ALBUM_GAIN":"REPLAYGAIN_TRACK_GAIN";
        for(int i=0;i<metadata.length();i++){
            Metadata.Entry e=metadata.get(i);
            String name,value;
            if(e instanceof VorbisComment){
                VorbisComment v=(VorbisComment)e;name=v.key;value=v.value;
            }else if(e instanceof TextInformationFrame){
                TextInformationFrame t=(TextInformationFrame)e;
                if(!"TXXX".equals(t.id)||t.values.isEmpty())continue;
                name=t.description;value=t.values.get(0);
            }else if(e instanceof InternalFrame){
                InternalFrame t=(InternalFrame)e;name=t.description;value=t.text;
            }else if(e instanceof CommentFrame){
                CommentFrame t=(CommentFrame)e;name=t.description;value=t.text;
            }else continue;
            if(!wanted.equalsIgnoreCase(name)||value==null||value.length()>32)continue;
            String raw=value.trim();
            if(raw.length()>=2&&raw.regionMatches(true,raw.length()-2,"dB",0,2))
                raw=raw.substring(0,raw.length()-2).trim();
            try {
                float db=Float.parseFloat(raw);
                if(db>=-60f&&db<=24f)return (float)Math.pow(10,db/20f);
            }catch(NumberFormatException ignored){}
        }
        return 0;
    }

    @Override protected AudioFormat onConfigure(AudioFormat input){
        if(input.encoding!=C.ENCODING_PCM_16BIT||input.sampleRate<8000||input.sampleRate>192000
                ||input.channelCount<1||input.channelCount>8)return AudioFormat.NOT_SET;
        return input;
    }

    private static float coefficient(float seconds,int rate){
        return (float)(1-Math.exp(-1.0/(seconds*rate)));
    }

    @Override protected void onFlush(StreamMetadata metadata){
        int hz=inputAudioFormat.sampleRate;
        if(hz<=0)return;
        attack=coefficient(.003f,hz);
        release=coefficient(.25f,hz);
        rms=coefficient(.35f,hz);
        adapt=coefficient(.9f,hz);
        tagStep=coefficient(.01f,hz);
        energy=peak=0;
        block=0;
        level=tag;
        target=volume=1;
    }

    private float target=1;

    @Override public void queueInput(ByteBuffer input){
        int channels=inputAudioFormat.channelCount;
        int frames=input.remaining()/inputAudioFormat.bytesPerFrame;
        if(frames<=0)return;
        ByteBuffer out=replaceOutputBuffer(frames*inputAudioFormat.bytesPerFrame);
        float desired=tag;
        for(int n=0;n<frames;n++){
            for(int c=0;c<channels;c++)frame[c]=input.getShort()*(1f/32768);
            if(mix!=0&&channels==2){
                float left=frame[0],right=frame[1];
                if(mix==4){frame[0]=right;frame[1]=left;}
                else frame[0]=frame[1]=mix==1?(left+right)*.5f:mix==2?left:right;
            }
            float amplitude=0;
            for(int c=0;c<channels;c++)amplitude=Math.max(amplitude,Math.abs(frame[c]));
            level+=tagStep*(desired-level);
            float scale=level;
            amplitude*=level;
            if(normalization!=0){
                energy+=rms*(amplitude*amplitude-energy);
                // Freeze during silence so the room noise isn't amplified between lines.
                if((block++&63)==0&&energy>0.0001f){
                    float correction=Math.min(2.5f,Math.max(.35f,.18f/(float)Math.sqrt(energy)));
                    target=1+DEPTH[normalization]*(correction-1);
                }
                volume+=adapt*(target-volume);
                scale*=volume;
                amplitude*=volume;
            }
            if(compressor!=0){
                peak+=(amplitude>peak?attack:release)*(amplitude-peak);
                float threshold=THRESHOLD[compressor];
                if(peak>threshold)scale*=(threshold+(peak-threshold)*SLOPE[compressor])/peak;
            }
            float outLevel=scale*32768f;
            for(int c=0;c<channels;c++)
                out.putShort((short)Math.max(-32768,Math.min(32767,Math.round(frame[c]*outLevel))));
        }
        out.flip();
    }
}
