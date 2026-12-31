package org.openplayer.app;

import android.graphics.Bitmap;
import android.media.MediaMetadataRetriever;
import android.os.Build;
import android.os.ParcelFileDescriptor;
import java.io.ByteArrayOutputStream;

/** One small host-only still. No permanent URI, catalog entry or disk cache. */
final class ReviewImage {
    private ReviewImage() { }

    static byte[] from(ParcelFileDescriptor copy) throws Exception {
        MediaMetadataRetriever reader = new MediaMetadataRetriever();
        Bitmap frame=null;
        try {
            reader.setDataSource(copy.getFileDescriptor());
            int width=Integer.parseInt(reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH));
            int height=Integer.parseInt(reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT));
            long ms=Long.parseLong(reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION));
            if(width<=0 || height<=0 || ms<=0) return null;
            long time=Math.min(ms/5,90_000L)*1000L;
            double scale=Math.min(1.0,Math.min(384.0/width,256.0/height));
            int w=Math.max(1,(int)Math.round(scale*width)), h=Math.max(1,(int)Math.round(scale*height));
            if(Build.VERSION.SDK_INT>=27){
                frame=reader.getScaledFrameAtTime(time, MediaMetadataRetriever.OPTION_CLOSEST_SYNC,w,h);
            }else{
                // An older platform has to allocate a full frame before scaling.
                if((long)width*height>2_100_000L)return null;
                frame=reader.getFrameAtTime(time,MediaMetadataRetriever.OPTION_CLOSEST_SYNC);
                if(frame!=null){
                    Bitmap small=Bitmap.createScaledBitmap(frame,w,h,true);
                    if(small!=frame)frame.recycle();
                    frame=small;
                }
            }
            if(frame==null)return null;
            ByteArrayOutputStream bytes=new ByteArrayOutputStream();
            if(!frame.compress(Bitmap.CompressFormat.JPEG,82,bytes))return null;
            return bytes.toByteArray();
        }finally{
            if(frame!=null)frame.recycle();
            reader.release();
        }
    }
}
