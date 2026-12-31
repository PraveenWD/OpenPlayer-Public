package org.openplayer.app;

import android.content.Context;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.os.CancellationSignal;
import android.os.ParcelFileDescriptor;
import android.os.SystemClock;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.util.LruCache;

import java.util.HashMap;
import java.util.Locale;
import java.util.Map;

/** Read named artwork only within a local folder the user has already granted.
 * Keep the directory index in memory and decode at card size. */
final class LocalArtwork {
    private static final String[] SUFFIXES={"-poster",".poster","-cover",".cover",""};
    private static final String[] EXTENSIONS={".jpg",".png",".jpeg",".webp"};
    private static final String[] COLUMNS={Document.COLUMN_DOCUMENT_ID,Document.COLUMN_DISPLAY_NAME};
    private static final class Folder {
        final long time=SystemClock.elapsedRealtime();
        final Map<String,Uri> images=new HashMap<>();
    }
    private final LruCache<Uri,Folder> folders=new LruCache<>(4);

    void clear(){folders.evictAll();}

    static Uri match(Map<String,Uri> images,String filename) {
        int dot=filename.lastIndexOf('.');
        if(dot<=0)return null;
        String stem=filename.substring(0,dot).toLowerCase(Locale.ROOT);
        for(String suffix:SUFFIXES)for(String extension:EXTENSIONS){
            Uri found=images.get(stem+suffix+extension);
            if(found!=null)return found;
        }
        return null;
    }

    private Uri adjacent(Context context,Catalog.Video video,CancellationSignal token) {
        Uri file=video.uri;
        if(!"content".equals(file.getScheme())||!"com.android.externalstorage.documents".equals(file.getAuthority())
                ||!DocumentsContract.isTreeUri(file))return null;
        String tree=DocumentsContract.getTreeDocumentId(file);
        String parent=LibraryRefresh.parentId(tree,DocumentsContract.getDocumentId(file));
        if(parent==null)return null;
        Uri children=DocumentsContract.buildChildDocumentsUriUsingTree(file,parent);
        Folder folder=folders.get(children);
        if(folder==null||SystemClock.elapsedRealtime()-folder.time>60_000){
            folder=new Folder();
            try(Cursor rows=context.getContentResolver().query(children,COLUMNS,null,null,null,token)){
                if(!LibraryRefresh.complete(rows))return null;
                while(rows.moveToNext()&&folder.images.size()<1024){
                    if(token.isCanceled())return null;
                    if(rows.isNull(0)||rows.isNull(1))continue;
                    String name=rows.getString(1).toLowerCase(Locale.ROOT);
                    for(String ext:EXTENSIONS)if(name.endsWith(ext)){
                        String candidate=rows.getString(0);
                        if(parent.equals(LibraryRefresh.parentId(tree,candidate)))
                            folder.images.put(name,DocumentsContract.buildDocumentUriUsingTree(file,candidate));
                        break;
                    }
                }
            }
            folders.put(children,folder);
        }
        return match(folder.images,video.name);
    }

    private static boolean sample(BitmapFactory.Options options,int max) {
        int width=options.outWidth,height=options.outHeight;
        if(width<=0||height<=0||width>4096||height>4096||width*height>8388608
                ||!("image/jpeg".equals(options.outMimeType)||"image/png".equals(options.outMimeType)
                    ||"image/webp".equals(options.outMimeType)))return false;
        options.inSampleSize=1;
        while(Math.max(width,height)/options.inSampleSize>max)options.inSampleSize*=2;
        options.inPreferredConfig=Bitmap.Config.RGB_565;
        options.inJustDecodeBounds=false;
        return true;
    }

    static Bitmap embedded(byte[] bytes,int max) {
        if(bytes==null||bytes.length==0||bytes.length>8*1024*1024||max<=0)return null;
        BitmapFactory.Options opts=new BitmapFactory.Options();
        opts.inJustDecodeBounds=true;
        BitmapFactory.decodeByteArray(bytes,0,bytes.length,opts);
        return sample(opts,max)?BitmapFactory.decodeByteArray(bytes,0,bytes.length,opts):null;
    }

    Bitmap poster(Context context,Catalog.Video item,CancellationSignal token,int max) {
        try{
            Uri location=adjacent(context,item,token);
            if(location==null||token.isCanceled())return null;
            try(ParcelFileDescriptor input=context.getContentResolver().openFileDescriptor(location,"r",token)){
                if(input==null||input.getStatSize()<=0||input.getStatSize()>8*1024*1024)return null;
                BitmapFactory.Options opts=new BitmapFactory.Options();
                opts.inJustDecodeBounds=true;
                BitmapFactory.decodeFileDescriptor(input.getFileDescriptor(),null,opts);
                return !token.isCanceled()&&sample(opts,max)
                        ?BitmapFactory.decodeFileDescriptor(input.getFileDescriptor(),null,opts):null;
            }
        }catch(Exception unavailable){return null;}
    }
}
