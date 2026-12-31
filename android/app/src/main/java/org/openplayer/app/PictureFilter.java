package org.openplayer.app;

import android.content.Context;
import android.opengl.GLES20;
import androidx.media3.common.VideoFrameProcessingException;
import androidx.media3.common.util.GlProgram;
import androidx.media3.common.util.GlUtil;
import androidx.media3.common.util.Size;
import androidx.media3.effect.BaseGlShaderProgram;
import androidx.media3.effect.GlEffect;
import androidx.media3.effect.GlShaderProgram;

import java.util.Scanner;

/** Geometry, colour and spatial filtering share one optional GPU pass. */
@androidx.annotation.OptIn(markerClass = androidx.media3.common.util.UnstableApi.class)
final class PictureFilter implements GlEffect {
    static final String[] CROPS={"Original","16:9","4:3","1.85:1","2.39:1","1:1"};
    static final String[] ROTATIONS={"Original","90°","180°","270°"};
    static final String[] FLIPS={"Off","Horizontal","Vertical"};
    static final String[] LEVELS={"Normal","−30","−15","−5","+5","+15","+30"};
    private static final float[] RATIOS={0f,16f/9f,4f/3f,1.85f,2.39f,1f};
    private static final int[] VALUES={0,-30,-15,-5,5,15,30};
    private final int rotation,flip,brightness,contrast,saturation,hue,gamma;
    private final float ratio;
    private final float noise,detail;
    final boolean advanced;
    private final boolean deinterlace;
    static float aspect(Context context) {
        return RATIOS[Options.index(context,"aspect",0,RATIOS.length)];
    }
    private volatile int levelAndFlags=100|(15<<8);
    void light(int level,int flags){
        if(advanced&&level>=0&&level<=200&&flags>=0&&flags<=31)levelAndFlags=level|(flags<<8);
    }

    static PictureFilter selected(Context context) {
        PictureFilter f=new PictureFilter(context);
        return f.ratio==0 && f.rotation==0 && f.flip==0 && !f.spatial() &&
                !f.colour() && !f.light() && f.gamma==0 && !f.advanced && !f.deinterlace ? null : f;
    }

    private PictureFilter(Context context) {
        deinterlace=Options.index(context,"deinterlace",0,3)==1;
        ratio=RATIOS[Options.index(context,"crop",0,CROPS.length)];
        rotation=Options.index(context,"rotation",0,ROTATIONS.length);
        flip=Options.index(context,"flip",0,FLIPS.length);
        advanced=Options.enabled(context,"advancedBrightness",false);
        brightness=level(context,"brightness");
        contrast=level(context,"contrast");
        saturation=level(context,"saturation");
        hue=level(context,"hue");
        gamma=level(context,"gamma");
        noise=new float[]{0f,.32f,.58f,.82f}[Options.index(context,"denoise",0,4)];
        detail=new float[]{0f,.28f,.54f,.86f}[Options.index(context,"enhance",0,4)];
    }

    private static int level(Context context,String key) {
        return VALUES[Options.index(context,key,0,LEVELS.length)];
    }
    private boolean spatial(){return noise!=0 || detail!=0;}
    private boolean colour(){return saturation!=0 || hue!=0;}
    private boolean light(){return brightness!=0 || contrast!=0;}

    @Override public GlShaderProgram toGlShaderProgram(Context context,boolean hdr)
            throws VideoFrameProcessingException {
        try {
            String shared="";
            if(spatial()){
                try(Scanner input=new Scanner(context.getResources().openRawResource(R.raw.picture),"UTF-8")){
                    shared=input.useDelimiter("\\A").next();
                }
            }
            if(advanced){
                try(Scanner input=new Scanner(context.getResources().openRawResource(R.raw.boost),"UTF-8")){
                    shared+="\n"+input.useDelimiter("\\A").next();
                }
            }
            return new Pass(hdr,shared,this);
        } catch (GlUtil.GlException | RuntimeException problem) {
            throw VideoFrameProcessingException.from(problem);
        }
    }

    private static final class Pass extends BaseGlShaderProgram {
        private static final String VERTEX =
                "attribute vec4 aPosition; varying highp vec2 vUv;\n"+
                "uniform vec2 uX; uniform vec2 uY;\n"+
                "void main(){ gl_Position=aPosition; vUv=0.5*(1.0+aPosition.x*uX+aPosition.y*uY); }";
        private static final String FRAGMENT =
                "precision highp float; varying highp vec2 vUv; uniform highp sampler2D uFrame;\n";
        // Reconstruct the second field from its two neighbours. Auto and Off
        // leave decoded frames untouched, including hardware-deinterlaced video.
        private static final String FIELD =
                "float row=floor(vUv.y/uStep.y);\n"+
                "if(mod(row,2.0)>0.5){vec2 dy=vec2(0.0,uStep.y);\n"+
                "c=0.5*(texture2D(uFrame,vUv-dy)+texture2D(uFrame,vUv+dy));}\n";
        private static final String SAMPLE =
                "vec2 x=vec2(uStep.x,0.0); vec2 y=vec2(0.0,uStep.y);\n"+
                "vec3 mean=(texture2D(uFrame,vUv+x).rgb+texture2D(uFrame,vUv-x).rgb+\n"+
                "           texture2D(uFrame,vUv+y).rgb+texture2D(uFrame,vUv-y).rgb)*0.25;\n"+
                "c.rgb=opPicture(c.rgb,mean,uNoise,uDetail);\n";
        // Rotate chroma while retaining luminance. The weights reflect the working colour space.
        private static final String COLOUR =
                "float luma=dot(c.rgb,uLuma);\n"+
                "vec2 scale=2.0*(1.0-uLuma.br);\n"+
                "vec2 uv=(c.br-luma)/scale;\n"+
                "c.br=luma+scale*(uv*uTint.x+vec2(-uv.y,uv.x)*uTint.y);\n"+
                "c.g=(luma-dot(c.br,uLuma.br))/uLuma.g;\n";
        private final GlProgram program;
        private final PictureFilter filter;

        private final boolean highRange;
        private int applied=-1;
        private final float[] modes=new float[4];
        Pass(boolean hdr,String shader,PictureFilter f) throws GlUtil.GlException {
            super(hdr,1);
            filter=f;
            highRange=hdr;
            // Compile out unused instructions, particularly the four extra reads and pow().
            String fragment=FRAGMENT+
                    (f.spatial()||f.deinterlace?"uniform vec2 uStep;\n":"")+
                    (f.spatial()?"uniform float uNoise; uniform float uDetail;\n":"")+shader+"\n"+
                    (f.advanced?"uniform float uLevel; uniform vec4 uModes;\n":"")+
                    (f.colour()?"uniform vec3 uLuma; uniform vec2 uTint;\n":"")+
                    (f.light()?"uniform vec2 uLight;\n":"")+
                    (f.gamma!=0?"uniform float uGamma;\n":"")+
                    "\nvoid main(){ vec4 c=texture2D(uFrame,vUv);\n"+
                    (f.deinterlace?FIELD:"")+
                    (f.spatial()?SAMPLE:"")+
                    (f.colour()?COLOUR:"")+
                    (f.light()?"c.rgb=c.rgb*uLight.x+uLight.y;\n":"")+
                    (f.gamma!=0?"c.rgb=pow(max(c.rgb,vec3(0.0)),vec3(uGamma));\n":"")+
                    (f.advanced?"c.rgb=opBoost(c.rgb,uLevel,uModes,"+(hdr?"1.0":"0.0")+");\n":"")+
                    "gl_FragColor=c; }";
            program=new GlProgram(VERTEX,fragment);
            program.setBufferAttribute("aPosition",GlUtil.getNormalizedCoordinateBounds(),4);
            if(f.spatial()){
                program.setFloatUniform("uNoise",f.noise);
                program.setFloatUniform("uDetail",f.detail);
            }
            if(f.colour()){
                double radians=Math.toRadians(f.hue);
                float saturation=1f+f.saturation/100f;
                program.setFloatsUniform("uLuma",hdr?new float[]{.2627f,.678f,.0593f}:new float[]{.2126f,.7152f,.0722f});
                program.setFloatsUniform("uTint",new float[]{(float)Math.cos(radians)*saturation,(float)Math.sin(radians)*saturation});
            }
            if(f.light()) program.setFloatsUniform("uLight",new float[]{1f+f.contrast/100f,(f.brightness-.5f*f.contrast)/100f});
            if(f.gamma!=0) program.setFloatUniform("uGamma",1f/(1f+f.gamma/100f));
        }

        @Override public Size configure(int width,int height) {
            if(filter.spatial()||filter.deinterlace)program.setFloatsUniform("uStep",new float[]{1f/width,1f/height});
            boolean swap=(filter.rotation&1)!=0;
            int w=swap?height:width,h=swap?width:height;
            int outW=w,outH=h;
            if(filter.ratio!=0){
                outW=Math.max(1,Math.min(w,Math.round(h*filter.ratio)));
                outH=Math.max(1,Math.min(h,Math.round(w/filter.ratio)));
            }
            // Inverse-map the centred crop and display flips to the unrotated texture.
            float x=(float)outW/w*(filter.flip==1?-1:1);
            float y=(float)outH/h*(filter.flip==2?-1:1);
            int cos=filter.rotation==0?1:filter.rotation==2?-1:0;
            int sin=filter.rotation==1?1:filter.rotation==3?-1:0;
            program.setFloatsUniform("uX",new float[]{cos*x,sin*x});
            program.setFloatsUniform("uY",new float[]{-sin*y,cos*y});
            return new Size(outW,outH);
        }

        @Override public void drawFrame(int texture,long timeUs) throws VideoFrameProcessingException {
            try {
                program.use();
                int request=filter.levelAndFlags;
                if(filter.advanced&&applied!=request){
                    int flags=request>>8;
                    float level=highRange && (flags&16)!=0?1f:(request&255)/100f;
                    program.setFloatUniform("uLevel",level);
                    for(int i=0;i<4;i++)modes[i]=(flags>>i)&1;
                    program.setFloatsUniform("uModes",modes);
                    applied=request;
                }
                program.setSamplerTexIdUniform("uFrame",texture,0);
                program.bindAttributesAndUniforms();
                GLES20.glDrawArrays(GLES20.GL_TRIANGLE_STRIP,0,4);
                GlUtil.checkGlError();
            } catch(GlUtil.GlException failure) {
                throw VideoFrameProcessingException.from(failure,timeUs);
            }
        }

        @Override public void release() throws VideoFrameProcessingException {
            try {
                program.delete();
            } catch(GlUtil.GlException failure) {
                throw VideoFrameProcessingException.from(failure);
            } finally {
                super.release();
            }
        }
    }
}
