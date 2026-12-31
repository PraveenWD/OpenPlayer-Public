package org.openplayer.app;

import android.content.Intent;
import android.graphics.Bitmap;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.view.PixelCopy;
import android.view.SurfaceView;

import java.io.OutputStream;

/** One paused video frame in memory until the system picker returns. */
final class FrameExport {
    static final int SAVE = 14;
    private final MainActivity activity;
    private Bitmap pending;
    FrameExport(MainActivity activity) { this.activity=activity; }

    static Intent picker(){
        return new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                .setType("image/png").addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
    }

    static void copy(SurfaceView source, int width, int height, int limit, java.util.function.Consumer<Bitmap> receive) {
        if(width<=0||height<=0||!source.getHolder().getSurface().isValid()){
            receive.accept(null);
            return;
        }
        double scale=Math.min(1.0,limit/(double)Math.max(width,height));
        Bitmap dest;
        try {
            dest=Bitmap.createBitmap(Math.max(1,(int)Math.round(width*scale)),
                    Math.max(1,(int)Math.round(height*scale)),Bitmap.Config.ARGB_8888);
        }catch(IllegalArgumentException|OutOfMemoryError memory){receive.accept(null);return;}
        try {
            PixelCopy.request(source,dest,status->{
                if(status==PixelCopy.SUCCESS)receive.accept(dest);
                else {dest.recycle();receive.accept(null);}
            },new Handler(Looper.getMainLooper()));
        }catch(IllegalArgumentException unavailable){dest.recycle();receive.accept(null);}
    }

    void save(PlayerScreen owner){
        if(pending!=null)return;
        owner.copyFrame(frame->{
            if(frame==null){activity.toast("No frame available");return;}
            if(activity.isDestroyed()||activity.isFinishing()||owner!=activity.player){
                frame.recycle();
                return;
            }
            pending=frame;
            try {
                activity.startActivityForResult(picker().putExtra(Intent.EXTRA_TITLE,
                        "OpenPlayer-"+System.currentTimeMillis()+".png"),SAVE);
            }catch(android.content.ActivityNotFoundException|SecurityException ex){
                finish(null);
                activity.toast("A document picker is required");
            }
        });
    }

    void finish(Uri selected){
        Bitmap frame=pending;
        pending=null;
        if(frame==null)return;
        if(selected==null||!"content".equals(selected.getScheme())){frame.recycle();return;}
        activity.thumbnail(()->{
            boolean ok;
            try(OutputStream out=activity.getContentResolver().openOutputStream(selected,"wt")){
                ok=out!=null && frame.compress(Bitmap.CompressFormat.PNG,100,out);
            }catch(Exception failure){ok=false;}
            finally{frame.recycle();}
            final String message=ok?"Frame saved":"Could not save the frame";
            activity.runOnUiThread(()->{if(!activity.isDestroyed())activity.toast(message);});
        });
    }
}
