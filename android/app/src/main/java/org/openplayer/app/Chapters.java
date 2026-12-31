package org.openplayer.app;

import android.content.Context;
import android.content.res.AssetFileDescriptor;
import android.net.Uri;
import android.os.Build;
import android.os.CancellationSignal;
import android.os.SystemClock;
import android.system.ErrnoException;
import android.system.Os;
import android.system.OsConstants;
import android.system.StructStat;
import org.json.JSONArray;
import java.io.FileDescriptor;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;

/** A bounded metadata walk on a separate, read-only local descriptor. Never decode media here. */
final class Chapters {
    private static final int MAX_CHAPTERS=256, MAX_NODES=4096, MAX_PAGES=256;
    private static final int SEGMENT=0x18538067, CLUSTER=0x1f43b675, CHAPTERS=0x1043a770;
    private final FileDescriptor fd;
    private final long offset,length,duration;
    private final CancellationSignal cancel;
    private final long deadline=SystemClock.elapsedRealtime()+1500;
    private final TreeMap<Long,String> markers=new TreeMap<>();
    private final byte[] page=new byte[4096];
    private long base=-1;
    private int used,reads,nodes;
    private boolean matroska;

    /** A content URI can represent cloud storage. Only open local store and document sources. */
    static boolean local(Uri uri) {
        if(uri==null || !uri.isHierarchical())return false;
        String authority=uri.getAuthority();
        if("file".equals(uri.getScheme()))
            return (authority==null||authority.isEmpty()) && uri.getPath()!=null
                    && uri.getPath().startsWith("/") && !uri.getPath().startsWith("//");
        if(!"content".equals(uri.getScheme()))return false;
        List<String> parts=uri.getPathSegments();
        if("media".equals(authority)){
            if(parts.size()<3 || "picker".equals(parts.get(0)) || "picker_transcoded".equals(parts.get(0)))return false;
            return (parts.size()==4 && "video".equals(parts.get(1)) && "media".equals(parts.get(2))
                    || parts.size()==3 && "file".equals(parts.get(1))) && parts.get(parts.size()-1).matches("[0-9]+");
        }
        if(!"com.android.externalstorage.documents".equals(authority)
                && !"com.android.providers.media.documents".equals(authority)
                && !"com.android.providers.downloads.documents".equals(authority))return false;
        return parts.size()==2 && "document".equals(parts.get(0))
                || parts.size()==4 && "tree".equals(parts.get(0)) && "document".equals(parts.get(2));
    }

    static JSONArray read(Context context,Uri uri,long duration,CancellationSignal cancel) {
        try {
            if(duration<=0 || cancel.isCanceled() || !local(uri))return new JSONArray();
            if("file".equals(uri.getScheme())){
                // The NDK defines O_CLOEXEC on all our ABIs. Java exposes it only from API 27.
                int closeOnExec=Build.VERSION.SDK_INT>=27 ? OsConstants.O_CLOEXEC : 02000000;
                FileDescriptor fd=Os.open(uri.getPath(),OsConstants.O_RDONLY|OsConstants.O_NONBLOCK|closeOnExec,0);
                try{return new Chapters(fd,0,-1,duration,cancel).read();}
                finally{Os.close(fd);}
            }
            try(AssetFileDescriptor asset=context.getContentResolver().openAssetFileDescriptor(uri,"r",cancel)){
                if(asset!=null)return new Chapters(asset.getFileDescriptor(),asset.getStartOffset(),
                        asset.getDeclaredLength(),duration,cancel).read();
            }
        } catch(IOException|ErrnoException|RuntimeException ignored){
            // An unsupported, cancelled or malformed chapter table must never interrupt playback.
        }
        return new JSONArray();
    }

    private Chapters(FileDescriptor fd,long offset,long declared,long duration,CancellationSignal cancel)
            throws IOException,ErrnoException {
        StructStat stat=Os.fstat(fd);
        if(!OsConstants.S_ISREG(stat.st_mode) || offset<0 || offset>stat.st_size
                || declared>stat.st_size-offset)throw new IOException();
        this.fd=fd;
        this.offset=offset;
        this.length=declared<0?stat.st_size-offset:declared;
        this.duration=duration;
        this.cancel=cancel;
    }

    private JSONArray read() throws IOException,ErrnoException {
        Box file=new Box(0,0,length);
        matroska=number(0,4,length)==0x1a45dfa3;
        if(matroska)readMatroska(find(file,SEGMENT));
        else readMovie(find(file,0x6d6f6f76)); // moov
        JSONArray result=new JSONArray();
        for(Map.Entry<Long,String> marker:markers.entrySet()){
            String title=marker.getValue();
            if(title.isEmpty())title="Chapter "+(result.length()+1);
            result.put(new JSONArray().put(marker.getKey()).put(title));
        }
        return result;
    }

    private int octet(long at) throws IOException,ErrnoException {
        if(at<0||at>=length)throw new IOException();
        if(base<0||at<base||at-base>=used){
            if(++reads>MAX_PAGES||cancel.isCanceled()||SystemClock.elapsedRealtime()>deadline)throw new IOException();
            base=at;
            used=Os.pread(fd,page,0,(int)Math.min(page.length,length-at),offset+at);
            if(used<=0)throw new IOException();
        }
        return page[(int)(at-base)]&255;
    }

    private long number(long at,int bytes,long end) throws IOException,ErrnoException {
        if(bytes<1||bytes>8||at<0||at>end-bytes)throw new IOException();
        long value=0;
        for(int i=0;i<bytes;i++)value=(value<<8)|octet(at+i);
        if(value<0)throw new IOException();
        return value;
    }

    private long number(Box box) throws IOException,ErrnoException {
        if(box.end-box.data>8)throw new IOException();
        return number(box.data,(int)(box.end-box.data),box.end);
    }

    private String title(long at,long size,long end) throws IOException,ErrnoException {
        if(size<0||at>end-size)throw new IOException();
        byte[] bytes=new byte[(int)Math.min(size,640)];
        for(int i=0;i<bytes.length;i++)bytes[i]=(byte)octet(at+i);
        boolean utf16=bytes.length>=2&&((bytes[0]==-2&&bytes[1]==-1)||(bytes[0]==-1&&bytes[1]==-2));
        String name=new String(bytes,utf16?StandardCharsets.UTF_16:StandardCharsets.UTF_8);
        StringBuilder cleaned=new StringBuilder();
        for(int i=0,count=0;i<name.length()&&count<160;){
            int c=name.codePointAt(i);
            i+=Character.charCount(c);
            if(Character.isISOControl(c)||c==0x2028||c==0x2029||c==0xfeff
                    ||(c>=0x202a&&c<=0x202e)||(c>=0x2066&&c<=0x2069))continue;
            cleaned.appendCodePoint(c);
            count++;
        }
        return cleaned.toString().trim();
    }

    private void add(long ms,String label) {
        if(ms>=0 && ms<duration && markers.size()<MAX_CHAPTERS)markers.putIfAbsent(ms,label);
    }

    private static final class Box {
        final int id;
        final long data,end;
        Box(int id,long data,long end){this.id=id;this.data=data;this.end=end;}
    }

    private Box find(Box parent,int id) throws IOException,ErrnoException {
        if(parent==null)return null;
        for(long p=parent.data;p<parent.end;){
            Box box=next(p,parent.end);
            if(box.id==id)return box;
            p=box.end;
        }
        return null;
    }

    private Box next(long at,long end) throws IOException,ErrnoException {
        if(++nodes>MAX_NODES||cancel.isCanceled())throw new IOException();
        long start,size;
        int id;
        if(matroska){
            int width=Integer.numberOfLeadingZeros(octet(at))-23;
            if(width>4)throw new IOException();
            id=(int)number(at,width,end);
            at+=width;
            width=Integer.numberOfLeadingZeros(octet(at))-23;
            if(width>8)throw new IOException();
            long mask=(1L<<(7*width))-1;
            size=number(at,width,end)&mask;
            start=at+width;
            if(size==mask){
                if(id!=SEGMENT&&id!=CLUSTER)throw new IOException();
                size=end-start;
            }
        }else{
            size=number(at,4,end);
            id=(int)number(at+4,4,end);
            int header=8;
            if(size==1){size=number(at+8,8,end);header=16;}
            else if(size==0)size=end-at;
            start=at+header;
            size-=header;
        }
        if(size<0||size>end-start)throw new IOException();
        return new Box(id,start,start+size);
    }

    private void readMovie(Box movie) throws IOException,ErrnoException {
        if(movie==null)return;
        Box list=find(find(movie,0x75647461),0x6368706c); // udta / chpl
        if(list!=null)readChapterList(list);
        if(markers.isEmpty())readChapterTracks(movie);
    }

    private void readChapterList(Box list) throws IOException,ErrnoException {
        int version=(int)number(list.data,1,list.end);
        if(version>1)return;
        long p=list.data+(version==0?4:8);
        int count=(int)number(p++,1,list.end);
        for(int i=0;i<count;i++){
            long ms=number(p,8,list.end)/10000;
            p+=8;
            int bytes=(int)number(p++,1,list.end);
            add(ms,title(p,bytes,list.end));
            p+=bytes;
        }
    }

    /** A QuickTime chapter list is a referenced timed-text track, never an arbitrary subtitle. */
    private void readChapterTracks(Box movie) throws IOException,ErrnoException {
        Set<Long> ids=new HashSet<>();
        for(long p=movie.data;p<movie.end;){
            Box track=next(p,movie.end);
            p=track.end;
            if(track.id!=0x7472616b)continue; // trak
            Box refs=find(find(track,0x74726566),0x63686170); // tref / chap
            if(refs==null)continue;
            if(refs.end-refs.data>256)throw new IOException();
            for(long i=refs.data;i<refs.end;i+=4){
                ids.add(number(i,4,refs.end));
                if(ids.size()>64)throw new IOException();
            }
        }
        if(ids.isEmpty())return;
        for(long p=movie.data;p<movie.end;){
            Box track=next(p,movie.end);
            p=track.end;
            if(track.id!=0x7472616b)continue;
            Box header=find(track,0x746b6864); // tkhd
            if(header==null||!ids.contains(afterDates(header)))continue;
            Box media=find(track,0x6d646961); // mdia
            Box table=find(find(media,0x6d696e66),0x7374626c); // minf / stbl
            Box description=find(table,0x73747364); // stsd
            if(description==null||number(description.data+4,4,description.end)!=1)continue;
            Box codec=next(description.data+8,description.end);
            if(codec.id!=0x74657874 && codec.id!=0x74783367)continue; // text or tx3g
            Box edits=find(find(track,0x65647473),0x656c7374); // edts / elst
            if(edits!=null){
                // Do not infer skip points on an edited or shifted timeline.
                if(number(edits.data+4,4,edits.end)!=1)continue;
                int field=number(edits.data,1,edits.end)==0?4:8;
                if(number(edits.data+8+field,field,edits.end)!=0)continue;
            }
            Box clock=find(media,0x6d646864); // mdhd
            if(clock==null)continue;
            long scale=afterDates(clock);
            if(scale>0)readTextSamples(table,scale);
            if(!markers.isEmpty())return;
        }
    }

    private long afterDates(Box header) throws IOException,ErrnoException {
        long version=number(header.data,1,header.end);
        if(version>1)throw new IOException();
        return number(header.data+(version==0?12:20),4,header.end);
    }

    private int count(Box box,int offset) throws IOException,ErrnoException {
        long value=number(box.data+offset,4,box.end);
        if(value<1||value>MAX_CHAPTERS)throw new IOException();
        return (int)value;
    }

    private void readTextSamples(Box table,long scale) throws IOException,ErrnoException {
        Box times=find(table,0x73747473),sizes=find(table,0x7374737a); // stts / stsz
        Box mapping=find(table,0x73747363),offsets=find(table,0x7374636f); // stsc / stco
        int width=4;
        if(offsets==null){offsets=find(table,0x636f3634);width=8;} // co64
        Box data=find(new Box(0,0,length),0x6d646174); // mdat
        if(times==null||sizes==null||mapping==null||offsets==null||data==null)return;
        int count=count(sizes,8),runs=count(times,4),changes=count(mapping,4),chunks=count(offsets,4);
        long fixed=number(sizes.data+4,4,sizes.end);
        long[] starts=new long[count];
        long stamp=0;
        int sample=0;
        for(int i=0;i<runs;i++){
            int repeat=count(times,8+i*8);
            long delta=number(times.data+12+i*8,4,times.end);
            if(repeat>count-sample)throw new IOException();
            for(int j=0;j<repeat;j++){
                starts[sample++]=stamp*1000/scale;
                stamp+=delta;
            }
        }
        if(sample!=count)throw new IOException();
        sample=0;
        int row=0,change=count(mapping,8),perChunk=0;
        for(int i=1;i<=chunks;i++){
            if(i==change){
                perChunk=count(mapping,12+row*12);
                if(number(mapping.data+16+row*12,4,mapping.end)!=1)throw new IOException();
                change=++row<changes?count(mapping,8+row*12):chunks+1;
                if(change<=i)throw new IOException();
            }
            if(perChunk==0||perChunk>count-sample)throw new IOException();
            long at=number(offsets.data+8+(i-1)*width,width,offsets.end);
            for(int j=0;j<perChunk;j++){
                long size=fixed==0?number(sizes.data+12+sample*4,4,sizes.end):fixed;
                if(size<2||at<data.data||at>data.end-size)throw new IOException();
                long bytes=number(at,2,at+size);
                add(starts[sample++],title(at+2,bytes,at+size));
                at+=size;
            }
        }
        if(sample!=count||row!=changes)throw new IOException();
    }

    private void readMatroska(Box segment) throws IOException,ErrnoException {
        if(segment==null)return;
        // Follow a direct chapter index for files with metadata after their clusters.
        // Without an index, stop at the first cluster rather than walking through a film.
        for(long p=segment.data;p<segment.end;){
            Box box=next(p,segment.end);
            if(box.id==CLUSTER)return;
            if(box.id==CHAPTERS){editions(box);return;}
            if(box.id==0x114d9b74){
                for(long pos=box.data;pos<box.end;){
                    Box entry=next(pos,box.end);
                    pos=entry.end;
                    if(entry.id!=0x4dbb)continue;
                    Box target=find(entry,0x53ab),location=find(entry,0x53ac);
                    if(target==null||location==null||number(target)!=CHAPTERS)continue;
                    long relative=number(location);
                    if(relative>=segment.end-segment.data)continue;
                    Box chapters=next(segment.data+relative,segment.end);
                    if(chapters.id==CHAPTERS){editions(chapters);return;}
                }
            }
            p=box.end;
        }
    }

    private boolean flag(Box parent,int id,boolean fallback) throws IOException,ErrnoException {
        Box value=find(parent,id);
        return value==null?fallback:number(value)!=0;
    }

    private void editions(Box chapters) throws IOException,ErrnoException {
        Box edition=null;
        for(long pos=chapters.data;pos<chapters.end;){
            Box entry=next(pos,chapters.end);
            pos=entry.end;
            if(entry.id!=0x45b9||flag(entry,0x45bd,false)||flag(entry,0x45dd,false))continue;
            if(edition==null)edition=entry;
            if(flag(entry,0x45db,false)){edition=entry;break;}
        }
        if(edition!=null)atoms(edition,0);
    }

    private void atoms(Box parent,int depth) throws IOException,ErrnoException {
        if(depth>=4)return;
        for(long pos=parent.data;pos<parent.end&&markers.size()<MAX_CHAPTERS;){
            Box atom=next(pos,parent.end);
            pos=atom.end;
            if(atom.id!=0xb6)continue;
            long ms=-1;
            String label="";
            boolean skip=false,nested=false;
            for(long p=atom.data;p<atom.end;){
                Box part=next(p,atom.end);
                p=part.end;
                switch(part.id){
                    case 0x91: ms=number(part)/1000000;break; // ChapterTimeStart is always nanoseconds.
                    case 0x98: skip|=number(part)!=0;break;
                    case 0x4598: skip|=number(part)==0;break;
                    case 0x6e67: skip=true;break; // linked segment
                    case 0xb6: nested=true;break;
                    case 0x80:
                        Box name=find(part,0x85);
                        if(label.isEmpty()&&name!=null)label=title(name.data,name.end-name.data,name.end);
                        break;
                    default: break;
                }
            }
            if(skip)continue;
            add(ms,label);
            if(nested)atoms(atom,depth+1);
        }
    }
}
