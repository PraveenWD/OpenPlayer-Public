package org.openplayer.app;

import androidx.media3.common.C;
import androidx.media3.common.audio.BaseAudioProcessor;
import java.nio.ByteBuffer;

/** Respect the selected TV speaker limit on decoded PCM. Do not invent
 * surround channels in mono/stereo material. No processing at or below cap. */
@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
final class SpeakerMix extends BaseAudioProcessor {
    private final int cap;
    private final short[] samples=new short[8];
    SpeakerMix(int cap){this.cap=cap;}

    @Override protected AudioFormat onConfigure(AudioFormat input){
        if (input.encoding!=C.ENCODING_PCM_16BIT || input.channelCount<=cap ||
                input.channelCount>8 || (cap!=2&&cap!=6))return AudioFormat.NOT_SET;
        return new AudioFormat(input.sampleRate,cap,C.ENCODING_PCM_16BIT);
    }
    private static short limit(float signal){
        return (short)Math.max(-32768,Math.min(32767,Math.round(signal)));
    }
    @Override public void queueInput(ByteBuffer input){
        int count=inputAudioFormat.channelCount;
        int frames=input.remaining()/inputAudioFormat.bytesPerFrame;
        if (frames==0)return;
        ByteBuffer output=replaceOutputBuffer(frames*cap*2);
        for(int i=0;i<frames;i++){
            for(int n=0;n<count;n++)samples[n]=input.getShort();
            // 7.1 has back and side pairs. 6.1 has a single back centre.
            float rearLeft=0,rearRight=0;
            if (count==8) {
                rearLeft=.7071f*(samples[4]+samples[6]);
                rearRight=.7071f*(samples[5]+samples[7]);
            } else if (count==7) {
                rearLeft=.7071f*samples[4]+samples[5];
                rearRight=.7071f*samples[4]+samples[6];
            } else if (count>=4) {
                rearLeft=samples[count-2];
                rearRight=samples[count-1];
            }
            if (cap==6) {
                for(int n=0;n<4;n++)output.putShort(samples[n]);
                output.putShort(limit(rearLeft)).putShort(limit(rearRight));
            } else {
                float centre=count==4?0:.7071f*samples[2];
                if(count>=6)centre+=.25f*samples[3];
                output.putShort(limit(.55f*(samples[0]+centre+.7071f*rearLeft)));
                output.putShort(limit(.55f*(samples[1]+centre+.7071f*rearRight)));
            }
        }
        output.flip();
    }
}
