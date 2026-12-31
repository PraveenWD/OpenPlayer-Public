package org.openplayer.app;

/** Short-time Fourier transform with a square-root Hann window and 50% overlap.
 * One transform plan per stream. Work arrays are reused across channels. */
final class SpectralCleanup {
    private static final int HALF=MovieSound.BLOCK, N=2*HALF;
    private final float[] re=new float[N], im=new float[N];
    private final float[] cos=new float[HALF], sin=new float[HALF], window=new float[N];
    private final int[] reverse=new int[N];
    private final float[][] past, tail, smooth;
    private final float floor, minimum;

    SpectralCleanup(int channels,boolean strong){
        past=new float[channels][HALF];
        tail=new float[channels][HALF];
        smooth=new float[channels][HALF+1];
        // Estimate hiss per bin, preserving transients and a soft gain floor.
        floor=strong?.00040f:.00009f;
        minimum=strong?.316f:.40f;
        for(float[] gains:smooth)java.util.Arrays.fill(gains,1f);
        for(int i=0;i<N;i++){
            reverse[i]=Integer.reverse(i) >>> (32-Integer.numberOfTrailingZeros(N));
            window[i]=(float)Math.sin(Math.PI*(i+.5)/N);
            if(i<HALF){
                cos[i]=(float)Math.cos(2*Math.PI*i/N);
                sin[i]=(float)Math.sin(2*Math.PI*i/N);
            }
        }
    }

    private void transform(boolean inverse){
        for(int i=0;i<N;i++){
            int j=reverse[i];
            if(j<=i)continue;
            float a=re[i],b=im[i];re[i]=re[j];im[i]=im[j];re[j]=a;im[j]=b;
        }
        for(int step=1;step<N;step*=2){
            int delta=HALF/step;
            for(int base=0;base<N;base+=2*step){
                for(int k=0,index=0;k<step;k++,index+=delta){
                    int i=base+k,j=i+step;
                    float c=cos[index],s=inverse?sin[index]:-sin[index];
                    float x=c*re[j]-s*im[j],y=s*re[j]+c*im[j];
                    re[j]=re[i]-x;im[j]=im[i]-y;
                    re[i]+=x;im[i]+=y;
                }
            }
        }
    }

    // Output belongs to the previous hop. Its original sample count is
    // preserved by dropping the initial empty hop and draining the final one.
    void run(float[][] pcm){
        for(int channel=0;channel<pcm.length;channel++){
            float[] current=pcm[channel],before=past[channel],overlap=tail[channel],gains=smooth[channel];
            java.util.Arrays.fill(im,0);
            for(int i=0;i<HALF;i++){
                re[i]=before[i]*window[i];
                re[HALF+i]=current[i]*window[HALF+i];
                before[i]=current[i];
            }
            transform(false);
            for(int i=0;i<=HALF;i++){
                float power=re[i]*re[i]+im[i]*im[i];
                float target=minimum+(1-minimum)*power/(power+floor);
                float gain=gains[i]+(target-gains[i])*(target>gains[i]?.84f:.18f);
                gains[i]=gain;
                re[i]*=gain;im[i]*=gain;
                if(i!=0&&i!=HALF){re[N-i]*=gain;im[N-i]*=gain;}
            }
            transform(true);
            for(int i=0;i<HALF;i++){
                current[i]=overlap[i]+re[i]*window[i]/N;
                overlap[i]=re[i+HALF]*window[i+HALF]/N;
            }
        }
    }
}
