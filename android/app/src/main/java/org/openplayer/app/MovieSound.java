package org.openplayer.app;

import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.Arrays;

/** Offline PCM restoration. All working storage is per playback, per format.
 * A single gain envelope and output limiter preserve inter-channel balance. */
final class MovieSound {
    static final int BLOCK=256;
    private final int channels,outputChannels,mode,repair;
    private final float[][] block;
    private final Filter[] eq;
    private final SpectralCleanup denoise;
    private final NightBands night;
    private final float attack,release,limiterRelease,brightPole,lowPole;
    private final float[] bottom,high,dc,delay;
    private final float spread,brightness;
    private final boolean bass;
    private int count,previous,delayAt;
    private float envelope=.03162f,level=1,limiter=1,priorMid;

    MovieSound(int rate,int channels,int[] options){
        this.channels=channels;
        mode=options[0];
        int noise=options[1],hum=options[2],tone=options[4],width=options[5];
        repair=options[3];
        boolean quiet=mode==1||mode==4;
        outputChannels=width!=0||mode==4?Math.max(channels,2):channels;
        block=new float[channels][BLOCK];
        ArrayList<Filter> filters=new ArrayList<>();
        if(hum!=0){
            int fundamental=hum==1?50:60;
            filters.add(Filter.notch(rate,channels,fundamental,20));
            filters.add(Filter.notch(rate,channels,fundamental*2,28));
        }
        if(quiet){
            filters.add(Filter.highPass(rate,channels,mode==4?50:68));
            addPeak(filters,rate,152,1.1,2.6);
            addPeak(filters,rate,295,1,-2.5);
            addPeak(filters,rate,840,.74,2.6);
            addPeak(filters,rate,1700,1.12,1.1);
            addPeak(filters,rate,3820,.93,mode==4?-2.8:-4.7);
            addPeak(filters,rate,4700,2.5,mode==4?-1.6:-2.9);
        }else if(mode==2){
            filters.add(Filter.highPass(rate,channels,75));
            addPeak(filters,rate,290,1,-2);
            addPeak(filters,rate,2200,.9,3);
        }
        eq=filters.toArray(new Filter[0]);
        denoise=(noise>=2||noise==0&&quiet)?new SpectralCleanup(channels,noise==3):null;
        attack=coefficient(rate,.007);
        release=coefficient(rate,quiet?.8:.21);
        limiterRelease=coefficient(rate,.09);
        night=mode==3?new NightBands(rate,channels):null;
        bass=(tone&1)!=0||mode==4;
        brightness=(tone&2)!=0?.18f:mode==4?.12f:quiet?.07f:0;
        spread=width==2?.22f:width==1?.1f:mode==4?.16f:0;
        bottom=new float[channels];
        high=new float[channels];
        dc=new float[channels];
        brightPole=pole(rate,Math.min(rate*.38,3750));
        lowPole=pole(rate,155);
        delay=spread>0&&channels<=2?new float[Math.max(1,(int)(rate*.012))]:null;
    }

    private static float coefficient(int rate,double seconds){return (float)(1-Math.exp(-1/(seconds*rate)));}
    private static float pole(int rate,double hz){return (float)(1-Math.exp(-2*Math.PI*hz/rate));}
    private void addPeak(ArrayList<Filter> chain,int rate,int hz,double q,double gain){
        if(hz<rate*.48)chain.add(Filter.peak(rate,channels,hz,q,gain));
    }

    int outputChannels(){return outputChannels;}
    int pendingFrames(){return count+previous;}
    void process(ByteBuffer input,ByteBuffer output){
        while(input.remaining()>=channels*2){
            for(int c=0;c<channels;c++)block[c][count]=input.getShort()/32768f;
            if(++count==BLOCK)finishBlock(output);
        }
    }
    void drain(ByteBuffer output){
        if(count!=0)finishBlock(output);
        if(previous!=0)finishBlock(output);
    }
    private void finishBlock(ByteBuffer output){
        int frames=count;
        for(float[] ch:block){
            Arrays.fill(ch,count,BLOCK,0);
            if(repair!=0)repairPeaks(ch,count,repair);
        }
        // The second pass, if any, works only on the previous FFT hop.
        for(int i=0;i<count;i++){
            float largest=0;
            for(int c=0;c<channels;c++){
                float v=block[c][i];
                for(Filter filter:eq)v=filter.apply(c,v);
                largest=Math.max(largest,Math.abs(v));
                block[c][i]=v;
            }
            if(night!=null)night.apply(block,i);
            else if(mode!=0){
                envelope+=(largest-envelope)*(largest>envelope?attack:release);
                if((i&15)==0){
                    if(mode==2)level=1.35f/(1+Math.max(0,envelope-.14f)*2.5f);
                    else level=quietGain(envelope);
                }
                for(int c=0;c<channels;c++)block[c][i]*=level;
            }
        }
        if(denoise!=null){
            denoise.run(block);
            frames=previous;
            previous=count;
        }
        for(int i=0;i<frames;i++){
            float largest=0;
            for(int c=0;c<channels;c++){
                float v=block[c][i];
                if(bass){
                    bottom[c]+=lowPole*(v-bottom[c]);
                    float harmonic=Math.abs(bottom[c]);
                    dc[c]+=.14f*lowPole*(harmonic-dc[c]);
                    v+=.21f*bottom[c]+.27f*(harmonic-dc[c]);
                }
                if(brightness!=0){
                    high[c]+=brightPole*(v-high[c]);
                    float treble=v-high[c];
                    v+=brightness*treble/(1+Math.abs(treble)*3);
                }
                block[c][i]=v;
                largest=Math.max(largest,Math.abs(v));
            }
            float left=block[0][i],right=channels>1?block[1][i]:left;
            if(delay!=null){
                // A short, band-limited side reflection cancels on mono fold-down.
                float mid=(left+right)*.5f;
                priorMid+=lowPole*(mid-priorMid);
                float side=delay[delayAt]*spread;
                delay[delayAt]=mid-priorMid;
                if(++delayAt==delay.length)delayAt=0;
                left+=side;right-=side;
                largest=Math.max(largest,Math.max(Math.abs(left),Math.abs(right)));
            }
            float bound=largest>.82f?.82f/largest:1f;
            limiter=Math.min(bound,limiter+(1-limiter)*limiterRelease);
            for(int c=0;c<outputChannels;c++){
                float value=(c==0?left:c==1?right:block[c][i])*limiter;
                output.putShort((short)Math.round(32767f*value));
            }
        }
        count=0;
    }

    private static final int[] IN={-100,-85,-69,-61,-47,-38,-25,-13,0};
    private static final int[] OUT={-100,-85,-40,-27,-13,-9,-8,-7,-3};
    private static float quietGain(float value){
        if(value<=.00001f)return 1f;
        double db=Math.min(0,20*Math.log10(value));
        for(int n=1;n<IN.length;n++)if(db<=IN[n]){
            double t=(db-IN[n-1])/(IN[n]-IN[n-1]);
            return (float)Math.pow(10,(OUT[n-1]+t*(OUT[n]-OUT[n-1])-db)/20);
        }
        return 1f;
    }

    // Repair isolated discontinuities and very short flat tops only. Longer
    // plateaus lack enough neighbouring context for a useful estimate.
    static void repairPeaks(float[] s,int n,int mode){
        if((mode&2)!=0)for(int i=2;i<n-2;i++){
            if(Math.abs(s[i])<.995f||Math.abs(s[i-1])>=.995f)continue;
            int j=i+1;
            while(j<n&&Math.abs(s[j])>=.995f&&s[i]*s[j]>0)j++;
            if(j+1>=n||j-i>20||s[i-1]*s[j]<=0)continue;
            float start=s[i-1],end=s[j];
            int length=j-i+1;
            float rise=(start-s[i-2])*length,fall=(s[j+1]-end)*length;
            for(int k=i;k<j;k++){
                float t=(k-i+1f)/length,u=1-t;
                float smooth=(1+2*t)*u*u*start+t*u*u*rise+t*t*(3-2*t)*end-t*t*u*fall;
                s[k]=Math.max(-1.24f,Math.min(1.24f,smooth));
            }
            i=j;
        }
        if((mode&1)!=0)for(int i=2;i<n-2;i++){
            float a=s[i-1],b=s[i+1];
            float jump=Math.abs(s[i]-(a+b)*.5f);
            float local=Math.max(Math.abs(a-b),Math.max(Math.abs(a-s[i-2]),Math.abs(b-s[i+2])));
            if(jump>.035f&&jump>6*local&&(s[i]-a)*(s[i]-b)>0)s[i]=(a+b)*.5f;
        }
    }

    private static final class NightBands {
        private final float[] bass,mid,envelope=new float[3],gain=new float[3];
        private final float lo,hi,rise,fall;
        NightBands(int rate,int channels){
            bass=new float[channels];mid=new float[channels];
            lo=pole(rate,230);hi=pole(rate,3100);
            rise=coefficient(rate,.006);fall=coefficient(rate,.22);
        }
        void apply(float[][] block,int index){
            float a=0,b=0,d=0;
            for(int c=0;c<block.length;c++){
                float v=block[c][index];
                bass[c]+=lo*(v-bass[c]);
                mid[c]+=hi*(v-mid[c]);
                a=Math.max(a,Math.abs(bass[c]));
                b=Math.max(b,Math.abs(mid[c]-bass[c]));
                d=Math.max(d,Math.abs(v-mid[c]));
            }
            for(int i=0;i<3;i++){
                float peak=i==0?a:i==1?b:d;
                envelope[i]+=(peak-envelope[i])*(peak>envelope[i]?rise:fall);
                gain[i]=(i==1?1.42f:1f)/(1+Math.max(0,envelope[i]-.065f)*(i==1?3.6f:5.5f));
            }
            for(int c=0;c<block.length;c++){
                block[c][index]=bass[c]*gain[0]+(mid[c]-bass[c])*gain[1]+(block[c][index]-mid[c])*gain[2];
            }
        }
    }

    private static final class Filter {
        private final float b0,b1,b2,a1,a2;
        private final float[] z1,z2;
        private Filter(int count,double b0,double b1,double b2,double a0,double a1,double a2){
            this.b0=(float)(b0/a0);this.b1=(float)(b1/a0);this.b2=(float)(b2/a0);
            this.a1=(float)(a1/a0);this.a2=(float)(a2/a0);
            z1=new float[count];z2=new float[count];
        }
        static Filter highPass(int rate,int channels,int frequency){
            double w=2*Math.PI*frequency/rate,c=Math.cos(w),a=Math.sin(w)/Math.sqrt(2);
            return new Filter(channels,(1+c)/2,-1-c,(1+c)/2,1+a,-2*c,1-a);
        }
        static Filter notch(int rate,int channels,int frequency,double q){
            double w=2*Math.PI*frequency/rate,c=Math.cos(w),a=Math.sin(w)/(2*q);
            return new Filter(channels,1,-2*c,1,1+a,-2*c,1-a);
        }
        static Filter peak(int rate,int channels,int frequency,double q,double db){
            double w=2*Math.PI*frequency/rate,c=Math.cos(w),a=Math.sin(w)/(2*q),g=Math.pow(10,db/40);
            return new Filter(channels,1+a*g,-2*c,1-a*g,1+a/g,-2*c,1-a/g);
        }
        float apply(int c,float input){
            float v=b0*input+z1[c];
            z1[c]=b1*input-a1*v+z2[c];
            z2[c]=b2*input-a2*v;
            return v;
        }
    }
}
