package org.openplayer.app;

import android.content.Context;
import android.os.ParcelFileDescriptor;
import android.system.Os;
import android.system.OsConstants;
import android.system.StructStat;
import android.util.AtomicFile;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.Arrays;
import java.util.Comparator;

/** Bounded app-private JPEG cache. Call only from artwork or disk workers. */
final class PosterStore {
    static final long MAX_ART = 1024 * 1024;
    private final Context context;
    private final File root;
    private final long limit;

    PosterStore(Context context, boolean small) {
        this(context,new File(context.getCacheDir(),"posters-v1"),(small?8L:24L)*1024*1024);
    }

    PosterStore(Context context, File root, long limit) {
        this.context=context.getApplicationContext();
        this.root=root;
        this.limit=limit;
    }

    File resolve(Catalog.Video item, boolean hero, boolean low) {
        return resolve(item,hero,low,false);
    }

    File resolve(Catalog.Video item, boolean hero, boolean low, boolean portrait) {
        String authority=item.uri.getAuthority();
        if (!"content".equals(item.uri.getScheme()) ||
                !("media".equals(authority) || "com.android.externalstorage.documents".equals(authority)
                    || "com.android.providers.media.documents".equals(authority))) return null;
        // Recheck access on every lookup. A stale permission or deleted video
        // must not turn the cache into a second library. Do not cache streams.
        try (ParcelFileDescriptor file=context.getContentResolver().openFileDescriptor(item.uri,"r")) {
            if (file==null) return null;
            StructStat meta=Os.fstat(file.getFileDescriptor());
            if(!OsConstants.S_ISREG(meta.st_mode) || meta.st_size<=0 || meta.st_mtime<=0) return null;
            String identity=item.uri+"|"+meta.st_dev+"|"+meta.st_ino+"|"+meta.st_mtime+"|"+meta.st_size;
            byte[] digest=MessageDigest.getInstance("SHA-256").digest(identity.getBytes(StandardCharsets.UTF_8));
            String hex="0123456789abcdef";
            // Older generated covers may be blank opening slates. Expire
            // them through the usual storage limits without scanning here.
            StringBuilder key=new StringBuilder().append(item.id).append(portrait?"-p3":hero?"-h4":"-c4").append(low?"s-":"n-");
            for(int i=0;i<16;i++)key.append(hex.charAt((digest[i]>>>4)&15)).append(hex.charAt(digest[i]&15));
            return new File(root,key+".jpg");
        }catch(Exception unavailable){return null;}
    }

    synchronized byte[] get(File key) {
        if (key==null || !root.equals(key.getParentFile()) || key.length()<4 || key.length()>MAX_ART) return null;
        try {
            byte[] bytes=new AtomicFile(key).readFully();
            if(bytes.length>=4 && bytes[0]==(byte)0xff && bytes[1]==(byte)0xd8 &&
                    bytes[bytes.length-2]==(byte)0xff && bytes[bytes.length-1]==(byte)0xd9) {
                key.setLastModified(System.currentTimeMillis());
                return bytes;
            }
        }catch(IOException ignored){ }
        key.delete();
        return null;
    }

    synchronized void put(File key, byte[] bytes) {
        if(key==null || !root.equals(key.getParentFile()) || bytes.length>Math.min(limit,MAX_ART)
                || (!root.isDirectory()&&!root.mkdirs()))return;
        AtomicFile dest=new AtomicFile(key);
        FileOutputStream out=null;
        try {
            out=dest.startWrite();
            out.write(bytes);
            dest.finishWrite(out);
        }catch(IOException failure){
            dest.failWrite(out);
            return;
        }
        File[] files=root.listFiles();
        if(files==null)return;
        long used=0;
        for(File f:files)used+=f.length();
        if (used<=limit && files.length<=160) return;
        Arrays.sort(files,Comparator.comparingLong(File::lastModified));
        int count=files.length;
        for(File f:files) {
            if(used<=limit && count<=160)break;
            if(f.equals(key))continue;
            long size=f.length();
            if(f.delete()){used-=size;count--;}
        }
    }

    synchronized void remove(long id) {
        File[] files=root.listFiles();
        if(files==null)return;
        String prefix=id+"-";
        for(File f:files)if(id==0 || f.getName().startsWith(prefix))f.delete();
    }
}
