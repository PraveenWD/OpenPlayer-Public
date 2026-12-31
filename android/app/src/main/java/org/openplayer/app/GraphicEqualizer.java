package org.openplayer.app;

import android.content.Context;
import androidx.media3.common.C;
import androidx.media3.common.audio.BaseAudioProcessor;
import java.nio.ByteBuffer;

/**
 * Optional PCM equalizer. A custom curve is independent of the number of bands
 * in the device effect. Only non-zero bands below Nyquist process samples.
 */
@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
final class GraphicEqualizer extends BaseAudioProcessor {
    static final int CUSTOM=5;
    static final String[] PRESETS={"Off","Dialogue","More bass","Clear highs","Night","Custom"};
    static final String[] LEVELS={"0 dB","−12 dB","−9 dB","−6 dB","−3 dB","+3 dB","+6 dB","+9 dB","+12 dB"};
    static final int[] FREQUENCIES={31,62,125,250,500,1000,2000,4000,8000,16000};
    private static final int[] DB={0,-12,-9,-6,-3,3,6,9,12};
    private final double gain;
    private final int[] bands;
    private Peak[] active;
    private volatile boolean processing;

    static int preset(Context context) {
        return Options.index(context,"eq",0,PRESETS.length);
    }

    static GraphicEqualizer selected(Context context) {
        if(preset(context)!=CUSTOM)return null;
        int preamp=DB[Options.index(context,"eqPreamp",0,LEVELS.length)];
        int[] bands=new int[FREQUENCIES.length];
        boolean changed=preamp!=0;
        for(int i=0;i<bands.length;i++){
            bands[i]=DB[Options.index(context,"eq"+FREQUENCIES[i],0,LEVELS.length)];
            changed|=bands[i]!=0;
        }
        return changed?new GraphicEqualizer(preamp,bands):null;
    }

    private GraphicEqualizer(int preamp,int[] bands) {
        gain=Math.pow(10,preamp/20.0);
        this.bands=bands;
    }

    boolean processing(){return processing;}

    private boolean audible(int i,int rate) {
        return bands[i]!=0 && 2*FREQUENCIES[i]<rate;
    }

    @Override protected AudioFormat onConfigure(AudioFormat input) {
        if(input.encoding!=C.ENCODING_PCM_16BIT || input.channelCount<1 || input.channelCount>32
                || input.sampleRate<=0 || input.sampleRate>768000)return AudioFormat.NOT_SET;
        if(gain!=1.0)return input;
        for(int i=0;i<bands.length;i++)if(audible(i,input.sampleRate))return input;
        return AudioFormat.NOT_SET;
    }

    @Override protected void onFlush(StreamMetadata metadata) {
        processing=false;
        active=null;
        if(outputAudioFormat==AudioFormat.NOT_SET)return;
        int rate=inputAudioFormat.sampleRate;
        int n=0;
        for(int i=0;i<bands.length;i++)if(audible(i,rate))n++;
        // New delay registers on a seek or stream change, never within a PCM block.
        active=new Peak[n];
        int at=0;
        for(int i=0;i<bands.length;i++)if(audible(i,rate))
            active[at++]=new Peak(rate,inputAudioFormat.channelCount,FREQUENCIES[i],bands[i]);
    }

    @Override protected void onReset() {
        processing=false;
        active=null;
    }

    @Override public void queueInput(ByteBuffer input) {
        int frames=input.remaining()/inputAudioFormat.bytesPerFrame;
        if(frames==0)return;
        ByteBuffer output=replaceOutputBuffer(frames*inputAudioFormat.bytesPerFrame);
        int channels=inputAudioFormat.channelCount;
        for(int f=0;f<frames;f++){
            for(int channel=0;channel<channels;channel++){
                double sample=input.getShort()*gain;
                for(Peak peak:active)sample=peak.apply(sample,channel);
                output.putShort((short)Math.round(Math.max(-32768,Math.min(32767,sample))));
            }
        }
        output.flip();
        processing=true;
    }

    /** Octave-spaced peaking biquads, transposed direct form II, separate history per channel. */
    private static final class Peak {
        private final double b0,b1,b2,a2;
        private final double[] z1,z2;

        Peak(int rate,int channels,int hz,int db) {
            double amplitude=Math.pow(10,db/40.0);
            double omega=2*Math.PI*hz/rate;
            double alpha=Math.sin(omega)/(2*Math.sqrt(2));
            double a0=1+alpha/amplitude;
            b0=(1+alpha*amplitude)/a0;
            b1=-2*Math.cos(omega)/a0; // a1 == b1 for a peaking filter.
            b2=(1-alpha*amplitude)/a0;
            a2=(1-alpha/amplitude)/a0;
            z1=new double[channels];
            z2=new double[channels];
        }

        double apply(double sample,int channel) {
            double out=b0*sample+z1[channel];
            z1[channel]=b1*(sample-out)+z2[channel];
            z2[channel]=b2*sample-a2*out;
            return out;
        }
    }
}
