package org.openplayer.app;

import static org.junit.Assert.*;
import androidx.media3.common.C;
import androidx.media3.common.audio.AudioProcessor;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import org.junit.Test;
import org.junit.runner.RunWith;

@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
@RunWith(AndroidJUnit4.class)
public final class RestoreProcessorTest {
    private static ByteBuffer block(int frames,int channels,int peak){
        ByteBuffer input=ByteBuffer.allocateDirect(frames*channels*2).order(ByteOrder.nativeOrder());
        for(int i=0;i<frames;i++)for(int c=0;c<channels;c++)
            input.putShort((short)(peak*Math.sin(i*.17+c*.2)));
        input.flip();
        return input;
    }
    private static int consume(RestoreProcessor p,int channels,boolean silent){
        ByteBuffer audio=p.getOutput().order(ByteOrder.nativeOrder());
        int samples=audio.remaining()/2;
        assertEquals(0,samples%channels);
        int largest=0;
        while(audio.hasRemaining())largest=Math.max(largest,Math.abs((int)audio.getShort()));
        if(silent)assertEquals(0,largest);
        else assertTrue(largest<=26870);
        return samples/channels;
    }

    @Test public void seekResetsFftAndChangingChannelsPreservesExactDuration() throws Exception {
        RestoreProcessor p=new RestoreProcessor(new int[]{4,0,1,3,3,2});
        for(int channels:new int[]{1,2,6,8,2}){
            int outputs=Math.max(2,channels);
            assertEquals(outputs,p.configure(new AudioProcessor.AudioFormat(48000,channels,C.ENCODING_PCM_16BIT)).channelCount);
            p.flush(AudioProcessor.StreamMetadata.DEFAULT);
            int written=0,queued=0;
            for(int n:new int[]{13,190,511,1,4,98,700,211,7}){
                ByteBuffer input=block(n,channels,32767);
                p.queueInput(input);
                assertFalse(input.hasRemaining());
                queued+=n;
                written+=consume(p,outputs,false);
            }
            p.queueEndOfStream();
            written+=consume(p,outputs,false);
            assertEquals(queued,written);
            assertEquals("Studio surround",p.description());
            assertTrue(p.isEnded());
            p.flush(AudioProcessor.StreamMetadata.DEFAULT);
            p.queueInput(block(380,channels,32000));
            consume(p,outputs,false);
            p.flush(AudioProcessor.StreamMetadata.DEFAULT);
            p.queueInput(block(601,channels,0));
            int after=consume(p,outputs,true);
            p.queueEndOfStream();
            assertEquals(601,after+consume(p,outputs,true));
        }
        p.reset();
    }

    @Test public void bypassAndNonPcmStayUnchanged() throws Exception {
        RestoreProcessor p=new RestoreProcessor(new int[6]);
        assertFalse(RestoreProcessor.enabled(new int[]{0,1,0,0,0,0}));
        assertEquals(AudioProcessor.AudioFormat.NOT_SET,
            p.configure(new AudioProcessor.AudioFormat(48000,2,C.ENCODING_PCM_16BIT)));
        p=new RestoreProcessor(new int[]{4,0,0,0,0,0});
        assertEquals(AudioProcessor.AudioFormat.NOT_SET,
            p.configure(new AudioProcessor.AudioFormat(48000,2,C.ENCODING_PCM_FLOAT)));
        assertEquals(AudioProcessor.AudioFormat.NOT_SET,
            p.configure(new AudioProcessor.AudioFormat(48000,10,C.ENCODING_PCM_16BIT)));
    }

    @Test public void studioRaisesQuietMonoAndCreatesASideSignal(){
        MovieSound m=new MovieSound(48000,1,new int[]{4,0,0,0,0,0});
        assertEquals(2,m.outputChannels());
        ByteBuffer output=ByteBuffer.allocate(48000*4).order(ByteOrder.nativeOrder());
        m.process(block(48000,1,150),output);
        m.drain(output);
        assertEquals(0,output.remaining());
        output.flip();
        int max=0,sides=0;
        while(output.hasRemaining()){
            int l=output.getShort(),r=output.getShort();
            max=Math.max(max,Math.abs(l));
            if(Math.abs(l-r)>50)sides++;
        }
        assertTrue(max>1500);
        assertTrue(sides>1000);
    }

    @Test public void humIsSuppressedWithoutRemovingVoiceBand(){
        assertTrue(peakAt(50)<500);
        assertTrue(peakAt(1000)>7300);
        float[] clicks={0,0,.4f,0,0};
        MovieSound.repairPeaks(clicks,5,1);
        assertEquals(0f,clicks[2],.001f);
    }

    private static int peakAt(int hz){
        MovieSound m=new MovieSound(48000,1,new int[]{0,0,1,0,0,0});
        ByteBuffer input=ByteBuffer.allocate(96000).order(ByteOrder.nativeOrder());
        for(int i=0;i<48000;i++)input.putShort((short)(8000*Math.sin(2*Math.PI*i*hz/48000)));
        input.flip();
        ByteBuffer output=ByteBuffer.allocate(96000).order(ByteOrder.nativeOrder());
        m.process(input,output);
        m.drain(output);
        output.flip();
        output.position(80000);
        int max=0;
        while(output.hasRemaining())max=Math.max(max,Math.abs((int)output.getShort()));
        return max;
    }
}
