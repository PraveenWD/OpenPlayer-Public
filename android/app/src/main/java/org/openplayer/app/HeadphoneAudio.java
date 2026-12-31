package org.openplayer.app;

import androidx.media3.common.C;
import androidx.media3.common.audio.BaseAudioProcessor;
import java.nio.ByteBuffer;
import java.util.Arrays;

/** Stereo headphone mix for ordinary PCM. The original sample rate and frame
 * count are preserved. Delay lines hold less than one millisecond per input.
 * There are no allocations, locks, sensor calls or I/O inside the sample loop. */
@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
final class HeadphoneAudio extends BaseAudioProcessor {
    private static final int LFE=3;
    // Android PCM mask order, indexed by channel count. A single channel is centre.
    private static final int[][] LAYOUTS={
        {},{2},{0,1},{0,1,2},{0,1,4,5},{0,1,2,4,5},
        {0,1,2,3,4,5},{0,1,2,3,8,6,7},{0,1,2,3,4,5,6,7}
    };
    private static final int[] ANGLES={-30,30,0,0,-145,145,-90,90,180};
    private static final float[] WEIGHTS={.61f,.61f,.64f,.22f,.36f,.36f,.4f,.4f,.32f};
    private final HeadPose pose;
    private final float[] side=new float[8],target=new float[8],shadow=new float[8];
    private float[][] line;
    private int[] layout;
    private int mask,write;
    private float maxDelay,smoothing,lowpass,heading=Float.NaN;
    private volatile boolean rendering;

    HeadphoneAudio(HeadPose pose) { this.pose=pose; }
    String description() {
        if(!rendering)return "Waiting for decoded audio";
        return pose==null?"Fixed · headphones":pose.description();
    }

    @Override protected AudioFormat onConfigure(AudioFormat input) {
        if (input.encoding!=C.ENCODING_PCM_16BIT || input.channelCount<1 || input.channelCount>8
                || input.sampleRate<=0 || input.sampleRate>768000) return AudioFormat.NOT_SET;
        return new AudioFormat(input.sampleRate,2,C.ENCODING_PCM_16BIT);
    }

    @Override protected void onFlush(StreamMetadata metadata) {
        rendering=false;
        if (outputAudioFormat==AudioFormat.NOT_SET) return;
        layout=LAYOUTS[inputAudioFormat.channelCount];
        int rate=inputAudioFormat.sampleRate;
        maxDelay=.0006f*rate;
        smoothing=1f-(float)Math.exp(-1.0/(rate*.008));
        lowpass=1f-(float)Math.exp(-2*Math.PI*4300/rate);
        int size=Integer.highestOneBit((int)maxDelay+2)<<1;
        if(line==null || line.length!=layout.length || line[0].length!=size)
            line=new float[layout.length][size];
        else for(float[] history:line)Arrays.fill(history,0);
        mask=size-1;
        write=0;
        Arrays.fill(shadow,0);
        heading=Float.NaN;
        setDirection(pose==null?0:pose.yaw());
        System.arraycopy(target,0,side,0,layout.length);
    }
    @Override protected void onReset() { line=null;rendering=false; }

    void setDirection(float degrees) {
        if(!Float.isFinite(degrees) || Math.abs(degrees-heading)<.25f)return;
        heading=degrees;
        for(int i=0;i<layout.length;i++) {
            int channel=layout[i];
            target[i]=channel==LFE?0:(float)Math.sin(Math.toRadians(ANGLES[channel]-degrees));
        }
    }

    private static short bounded(float value) {
        // Smooth peaks above -2 dB without a look-ahead queue.
        float level=Math.abs(value);
        if(level<=26000f)return (short)value;
        float extra=level-26000f;
        return (short)Math.copySign(26000f+6767f*extra/(extra+6767f),value);
    }

    @Override public void queueInput(ByteBuffer input) {
        int frames=input.remaining()/inputAudioFormat.bytesPerFrame;
        if(frames==0)return;
        if(pose!=null)setDirection(pose.yaw());
        ByteBuffer output=replaceOutputBuffer(frames*4);
        for(int f=0;f<frames;f++) {
            float left=0,right=0;
            for(int i=0;i<layout.length;i++) {
                int channel=layout[i];
                float near=input.getShort()*WEIGHTS[channel];
                float[] history=line[i];
                history[write]=near;
                float pan=side[i]+(target[i]-side[i])*smoothing;
                side[i]=pan;
                float distance=Math.abs(pan);
                float delay=distance*maxDelay;
                int floor=(int)delay;
                int pos=(write-floor)&mask;
                float far=history[pos]+(history[(pos-1)&mask]-history[pos])*(delay-floor);
                shadow[i]+=lowpass*(far-shadow[i]);
                far+=distance*(shadow[i]-far);
                far*=1f-.64f*distance;
                if(pan>0){left+=far;right+=near;}
                else{left+=near;right+=far;}
            }
            write=(write+1)&mask;
            output.putShort(bounded(left));
            output.putShort(bounded(right));
        }
        output.flip();
        rendering=true;
    }
}
