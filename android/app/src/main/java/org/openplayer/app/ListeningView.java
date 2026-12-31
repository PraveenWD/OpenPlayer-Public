package org.openplayer.app;

import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RadialGradient;
import android.graphics.Shader;
import android.os.SystemClock;
import android.text.TextPaint;
import android.text.TextUtils;
import android.view.View;

/** Playback-driven animation for receivers without the embedded interface.
 * Does not record the microphone or change the decoded audio. */
final class ListeningView extends View {
    private final Paint wash = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint line = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint glow = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint ribbon = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Shader[] petals = new Shader[6];
    private final Shader[] waves = new Shader[3];
    private final TextPaint text = new TextPaint(Paint.ANTI_ALIAS_FLAG);
    private final Path path = new Path();
    private final String title;
    private String label = "";
    private int visual;
    private final boolean motion;
    private final float speed;
    private float phase;
    private long previous;
    private boolean playing;
    private boolean covered = true;

    ListeningView(MainActivity host, String name) {
        super(host);
        title = name;
        visual = Options.index(host,"audioVisual",0,4);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        setBackgroundColor(Color.BLACK);
        motion = Options.index(host,"motion",0,3)==0 && Options.enabled(host,"smoothMotion",true)
                && !Options.enabled(host,"low",false)
                && android.provider.Settings.Global.getFloat(host.getContentResolver(),
                android.provider.Settings.Global.ANIMATOR_DURATION_SCALE,1f)>0;
        speed = new float[]{.00053f,.00075f,.00095f}[Options.index(host,"motionSpeed",1,3)];
        wash.setShader(new RadialGradient(240,225,233,0x42ff6620,0x00541a30,Shader.TileMode.CLAMP));
        line.setStyle(Paint.Style.STROKE);
        line.setShader(new LinearGradient(76,80,367,387,
                new int[]{0xffffab49,0xffff702e,0xffff4755,0xff9183ff},null,Shader.TileMode.CLAMP));
        glow.setShader(new RadialGradient(240,220,225,0x663f38b2,0x00180626,Shader.TileMode.CLAMP));
        int[] colors = {0xff64faff,0xff5256ff,0xffca4fff,0xffff4490,0xffff9849,0xff56aaff};
        for(int i=0;i<6;i++){
            petals[i]=new LinearGradient(-170,0,165,0,new int[]{
                colors[(i+2)%6],colors[(i+1)%6],colors[i],0xfffff0e1
            },null,Shader.TileMode.CLAMP);
        }
        for(int i=0;i<3;i++){
            waves[i]=new LinearGradient(-216,0,216,0,new int[]{
                0x001846ff,colors[(5+i)%6],colors[(i+1)%6],colors[(i+3)%6],0x00ff7048
            },null,Shader.TileMode.CLAMP);
        }
        text.setTextAlign(Paint.Align.CENTER);
        text.setColor(Color.WHITE);
        text.setFakeBoldText(true);
    }

    void visual(int mode) {
        if(mode<0 || mode>=4 || mode==visual)return;
        visual=mode;
        previous=0;
        invalidate();
    }

    @Override protected void onSizeChanged(int w,int h,int oldW,int oldH) {
        super.onSizeChanged(w,h,oldW,oldH);
        text.setTextSize(Math.min(h*.06f,getResources().getDisplayMetrics().scaledDensity*24));
        label=TextUtils.ellipsize(title,text,w*.88f,TextUtils.TruncateAt.END).toString();
    }

    void update(boolean running, boolean controls) {
        if (playing==running && covered==controls) return;
        playing=running;
        covered=controls;
        previous=0;
        invalidate();
    }

    @Override protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        boolean animate = visual!=3 && motion && playing && isShown() && getWindowVisibility()==VISIBLE
                && (hasWindowFocus() || ((MainActivity)getContext()).floating());
        long now=SystemClock.uptimeMillis();
        if (animate && previous!=0) phase+=Math.min(now-previous,64)*speed;
        previous=animate?now:0;
        float side=Math.min(getWidth()*.8f,getHeight()*.65f);
        canvas.save();
        canvas.translate(getWidth()*.5f,getHeight()*(covered?.5f:.43f));
        canvas.scale(side/480,side/480);
        canvas.translate(-240,-240);
        canvas.drawCircle(240,225,233,visual==2?wash:glow);
        if(visual==2)orbit(canvas);
        else if(visual==1)silk(canvas);
        else bloom(canvas,visual==3?0:phase);
        canvas.restore();
        if(!covered)canvas.drawText(label,getWidth()*.5f,getHeight()*.84f,text);
        if(animate)postInvalidateDelayed(33);
    }

    private void bloom(Canvas canvas,double time) {
        canvas.translate(240,240);
        for(int i=0;i<6;i++){
            double a=Math.PI*i/3, tilt=.56+.48*Math.sin(time*.82+a);
            double ct=Math.cos(tilt),st=Math.sin(tilt);
            canvas.save();
            canvas.rotate((float)Math.toDegrees(a+time*.24));
            ribbon.setShader(petals[i]);
            for(int j=0;j<5;j++){
                double f=j*.25;
                path.rewind();
                for(int n=0;n<64;n++){
                    double b=n*Math.PI/32;
                    double r=140+17*Math.sin(3*b+time*1.27+a*1.4)
                            +15*Math.cos(2*b+time*.77-a)-34*f*f;
                    double u=r*Math.cos(b)+16,v=r*Math.sin(b);
                    double z=46*Math.sin(2*b+time*1.27+a*1.4)+19*Math.sin(a+time)-f*26;
                    double k=655/(655-v*st-z*ct);
                    float x=(float)(u*k),y=(float)((v*ct-z*st)*k);
                    if(n==0)path.moveTo(x,y);else path.lineTo(x,y);
                }
                path.close();
                ribbon.setStyle(Paint.Style.FILL);
                ribbon.setAlpha(j==0?41:6);
                canvas.drawPath(path,ribbon);
                ribbon.setStyle(Paint.Style.STROKE);
                ribbon.setStrokeWidth(j==0?2:3+j*2);
                ribbon.setAlpha(j==0?222:60-11*j);
                canvas.drawPath(path,ribbon);
            }
            canvas.restore();
        }
    }

    private void silk(Canvas canvas) {
        canvas.translate(240,240);
        ribbon.setStyle(Paint.Style.STROKE);
        for(int band=0;band<3;band++){
            double bias=band*Math.PI*2/3+phase*.84;
            ribbon.setShader(waves[band]);
            for(int j=-8;j<=8;j++){
                path.rewind();
                path.moveTo(-216,0);
                double v=j*.125;
                for(int n=1;n<=64;n++){
                    double u=n/32.0-1,falloff=1-u*u,twist=3.8*u+bias;
                    double y=falloff*(66*Math.sin(4.1*u+bias)+22*Math.sin(7*u-phase)+v*51*Math.cos(twist));
                    double z=falloff*(58*Math.cos(3*u+bias)+v*48*Math.sin(twist));
                    double k=630/(630-z);
                    path.lineTo((float)(216*u*k),(float)(y*k));
                }
                ribbon.setAlpha(Math.abs(j)==8?210:55);
                ribbon.setStrokeWidth(Math.abs(j)==8?1.8f:3.6f);
                canvas.drawPath(path,ribbon);
            }
        }
    }

    private void orbit(Canvas canvas) {
        double spin=.76+.33*Math.sin(phase*.83),tilt=.48*Math.cos(phase*.59);
        double cs=Math.cos(spin),ss=Math.sin(spin),ct=Math.cos(tilt),st=Math.sin(tilt);
        for (int i=0;i<24;i++) {
            double a=i*Math.PI/24, wave=Math.sin(2*a+phase);
            double ca=Math.cos(a),sa=Math.sin(a);
            path.rewind();
            for (int j=0;j<64;j++) {
                double b=j*Math.PI/32;
                double r=151+18*wave+14*Math.sin(3*b+2*a-phase)+9*Math.cos(2*b-2*a+phase);
                double u=r*Math.cos(b),y=r*Math.sin(b),x=u*ca,z=u*sa+30*Math.sin(2*b+phase);
                double depth=cs*z-ss*x,k=570/(570-st*y-ct*depth);
                float px=(float)(240+k*(cs*x+ss*z)),py=(float)(240+k*(ct*y-st*depth));
                if(j==0)path.moveTo(px,py);else path.lineTo(px,py);
            }
            path.close();
            line.setStrokeWidth((float)(1.6+.55*wave));
            line.setAlpha((int)(154+50*wave));
            canvas.drawPath(path,line);
        }
    }

    @Override public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        previous=0;
        if(focused)invalidate();
    }
}
