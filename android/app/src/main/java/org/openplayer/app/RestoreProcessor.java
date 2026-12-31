package org.openplayer.app;

import android.content.Context;
import androidx.media3.common.C;
import androidx.media3.common.audio.BaseAudioProcessor;
import java.nio.ByteBuffer;

/** Media3 supplies interleaved signed PCM. MovieSound processes float samples
 * and never writes extra silence to compensate for its short analysis window. */
@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
final class RestoreProcessor extends BaseAudioProcessor {
    static final String[] MODES={"Off","Quiet recordings","Clear dialogue","Night listening","Studio surround"};
    static final String[] NOISE={"Auto","Off","Light","Strong"};
    static final String[] HUM={"Off","50 Hz","60 Hz"};
    static final String[] REPAIR={"Off","Clicks","Clipping","Both"};
    static final String[] TONE={"Off","Bass","Detail","Bass and detail"};
    static final String[] WIDTH={"Original","Subtle","Wide"};
    private final int[] prefs;
    private MovieSound engine;
    private volatile boolean processing;

    static RestoreProcessor selected(Context host) {
        int[] values={
            Options.index(host,"restore",0,MODES.length),
            Options.index(host,"audioNoise",0,NOISE.length),
            Options.index(host,"hum",0,HUM.length),
            Options.index(host,"repair",0,REPAIR.length),
            Options.index(host,"harmonics",0,TONE.length),
            Options.index(host,"stereoWidth",0,WIDTH.length)
        };
        return enabled(values)?new RestoreProcessor(values):null;
    }
    static boolean enabled(int[] v){
        return v[0]!=0||v[1]>=2||v[2]!=0||v[3]!=0||v[4]!=0||v[5]!=0;
    }

    RestoreProcessor(int[] settings){prefs=settings.clone();}

    String description(){
        if(!processing)return "Waiting for decoded audio";
        return prefs[0]==0?"Custom":MODES[prefs[0]];
    }

    @Override protected AudioFormat onConfigure(AudioFormat input){
        if(input.encoding!=C.ENCODING_PCM_16BIT||input.sampleRate<8000||input.sampleRate>192000
                ||input.channelCount<1||input.channelCount>8||!enabled(prefs))return AudioFormat.NOT_SET;
        return (input.channelCount==1&&(prefs[5]!=0||prefs[0]==4))?
                new AudioFormat(input.sampleRate,2,input.encoding):input;
    }
    @Override protected void onFlush(StreamMetadata metadata) {
        processing=false;
        engine=outputAudioFormat==AudioFormat.NOT_SET?null:
                new MovieSound(inputAudioFormat.sampleRate,inputAudioFormat.channelCount,prefs);
    }
    @Override protected void onReset(){engine=null;processing=false;}
    @Override public void queueInput(ByteBuffer input){
        if(!input.hasRemaining())return;
        int frames=input.remaining()/inputAudioFormat.bytesPerFrame;
        if(frames==0)return;
        ByteBuffer output=replaceOutputBuffer((frames+engine.pendingFrames())*outputAudioFormat.bytesPerFrame);
        engine.process(input,output);
        output.flip();
        processing=true;
    }
    @Override protected void onQueueEndOfStream(){
        if(engine==null||engine.pendingFrames()==0)return;
        ByteBuffer output=replaceOutputBuffer(engine.pendingFrames()*outputAudioFormat.bytesPerFrame);
        engine.drain(output);
        output.flip();
    }
}
