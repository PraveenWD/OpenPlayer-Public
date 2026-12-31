package org.openplayer.app;

import androidx.media3.common.C;
import androidx.media3.common.MimeTypes;
import androidx.media3.exoplayer.audio.AudioSink;
import androidx.media3.exoplayer.audio.ForwardingAudioSink;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;

/** Optional per-device gain for already decoded samples. No codec,
 * resampler, compressor or system volume adjustment. Unity and encoded
 * passthrough go straight to the existing sink without allocating. */
@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
final class GainSink extends ForwardingAudioSink {
    private volatile int percent=100;
    private volatile int encoding=C.ENCODING_INVALID;
    private ByteBuffer pending,scaled,buffer;

    GainSink(AudioSink delegate){super(delegate);}

    boolean available(){return width(encoding)>0;}
    void level(int volume){percent=Math.max(100,Math.min(200,volume));}

    @Override public void configure(AudioSinkConfig config) throws AudioSink.ConfigurationException {
        super.configure(config);
        encoding=MimeTypes.AUDIO_RAW.equals(config.format.sampleMimeType)?
                config.format.pcmEncoding:C.ENCODING_INVALID;
    }
    private static int width(int format){
        switch(format){
            case C.ENCODING_PCM_16BIT:return 2;
            case C.ENCODING_PCM_24BIT:return 3;
            case C.ENCODING_PCM_32BIT:
            case C.ENCODING_PCM_FLOAT:return 4;
            default:return 0;
        }
    }

    static void multiply(ByteBuffer in,ByteBuffer out,int format,int level){
        if(level==100){out.put(in);return;}
        float scale=level*.01f;
        switch(format){
            case C.ENCODING_PCM_16BIT:
                while(in.remaining()>=2)
                    out.putShort((short)Math.max(-32768,Math.min(32767,Math.round(in.getShort()*scale))));
                break;
            case C.ENCODING_PCM_24BIT:
                while(in.remaining()>=3){
                    int s=(in.get()&255)|((in.get()&255)<<8)|(in.get()<<16);
                    int v=(int)Math.max(-8388608L,Math.min(8388607L,Math.round(s*(level/100.0))));
                    out.put((byte)v).put((byte)(v>>8)).put((byte)(v>>16));
                }
                break;
            case C.ENCODING_PCM_32BIT:
                while(in.remaining()>=4){
                    long sample=Math.round(in.getInt()*(level/100.0));
                    out.putInt((int)Math.max(Integer.MIN_VALUE,Math.min(Integer.MAX_VALUE,sample)));
                }
                break;
            case C.ENCODING_PCM_FLOAT:
                while(in.remaining()>=4)out.putFloat(Math.max(-1f,Math.min(1f,in.getFloat()*scale)));
                break;
            default:out.put(in);
        }
    }

    @Override public boolean handleBuffer(ByteBuffer input,long timeUs,int count)
            throws InitializationException,WriteException {
        // Retain the exact buffer across a partial AudioTrack write.
        // Switching the slider must never apply gain twice to the remainder.
        if(pending==null){
            int bytes=input.remaining(),level=percent,format=encoding;
            int width=width(format);
            if(level>100&&width!=0&&bytes>0&&bytes%width==0){
                if(buffer==null||buffer.capacity()<bytes)
                    buffer=ByteBuffer.allocateDirect(bytes).order(ByteOrder.LITTLE_ENDIAN);
                buffer.clear();
                multiply(input.duplicate().order(ByteOrder.LITTLE_ENDIAN),buffer,format,level);
                buffer.flip();
                scaled=buffer;
            }
            pending=input;
        }
        if(pending!=input)throw new IllegalStateException("Audio buffer changed during a partial write");
        ByteBuffer target=scaled==null?input:scaled;
        boolean done=super.handleBuffer(target,timeUs,count);
        if(scaled!=null)input.position(done?input.limit():input.limit()-target.remaining());
        if(done){pending=null;scaled=null;}
        return done;
    }

    @Override public void flush(){pending=null;scaled=null;super.flush();}
    @Override public void reset(){pending=null;scaled=null;buffer=null;encoding=C.ENCODING_INVALID;super.reset();}
    @Override public void release(){pending=null;scaled=null;buffer=null;super.release();}
}
