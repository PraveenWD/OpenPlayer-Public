package org.openplayer.app;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Movie;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.drawable.Drawable;
import android.os.SystemClock;
import java.io.IOException;
import java.io.InputStream;

/** For Android 7 and other devices without a compatible WebView. */
@SuppressWarnings("deprecation")
final class ReactionIcon extends Drawable {
    private final Movie movie;
    private final boolean animate;
    private final Paint paint=new Paint(Paint.FILTER_BITMAP_FLAG);
    private final long started=SystemClock.uptimeMillis();
    private final Runnable next=this::invalidateSelf;

    static ReactionIcon load(Context context,String id,int size){
        if(!"love".equals(id)&&!"laugh".equals(id)&&!"cheer".equals(id))return null;
        try(InputStream source=context.getAssets().open("reactions/"+id+".gif")){
            Movie asset=Movie.decodeStream(source);
            if(asset==null||asset.width()<=0||asset.height()<=0)return null;
            return new ReactionIcon(asset,size,Options.index(context,"motion",0,3)==0
                    &&Options.enabled(context,"smoothMotion",true)&&!Options.enabled(context,"low",false));
        }catch(IOException|RuntimeException unavailable){return null;}
    }

    private ReactionIcon(Movie asset,int size,boolean animate) {
        movie=asset;
        this.animate=animate;
        setBounds(0,0,size,size);
    }

    @Override public void draw(Canvas canvas){
        long now=SystemClock.uptimeMillis();
        int duration=movie.duration();
        int saved=canvas.save();
        canvas.translate(getBounds().left,getBounds().top);
        canvas.scale((float)getBounds().width()/movie.width(),(float)getBounds().height()/movie.height());
        movie.setTime(animate&&duration>0?(int)((now-started)%duration):0);
        movie.draw(canvas,0,0,paint);
        canvas.restoreToCount(saved);
        if(animate&&duration>0&&isVisible()){
            unscheduleSelf(next);
            scheduleSelf(next,now+75);
        }
    }

    @Override public void setAlpha(int value){paint.setAlpha(value);}
    @Override public void setColorFilter(ColorFilter value){paint.setColorFilter(value);}
    @Override public int getOpacity(){return PixelFormat.TRANSLUCENT;}
}
