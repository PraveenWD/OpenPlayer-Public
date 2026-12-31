package org.openplayer.app;

import static org.junit.Assert.*;
import androidx.media3.common.C;
import androidx.media3.common.audio.AudioProcessor;
import androidx.media3.common.audio.BaseAudioProcessor;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import org.junit.Test;
import org.junit.runner.RunWith;

@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
@RunWith(AndroidJUnit4.class)
public final class AudioTest {
    private static final int RATE=48_000;

    @Test public void boostSoundPreservesUnityAndScalesQuietPcmWithoutWrapping(){
        for (int format:new int[]{C.ENCODING_PCM_16BIT,C.ENCODING_PCM_24BIT,C.ENCODING_PCM_32BIT,C.ENCODING_PCM_FLOAT}){
            ByteBuffer original=ByteBuffer.allocate(12).order(ByteOrder.LITTLE_ENDIAN);
            ByteBuffer output=ByteBuffer.allocate(12).order(ByteOrder.LITTLE_ENDIAN);
            for(int i=0;i<12;i++) original.put((byte)(i*17));
            original.flip();
            GainSink.multiply(original,output,format,100);
            assertArrayEquals(original.array(),output.array());
            original.clear();output.clear();
            if(format==C.ENCODING_PCM_16BIT) original.putShort((short)4500).putShort((short)-21000).putShort((short)21000);
            if(format==C.ENCODING_PCM_24BIT) original.put(new byte[]{0x05,0,0,-1,-1,-1});
            if(format==C.ENCODING_PCM_32BIT) original.putInt(238402).putInt(Integer.MIN_VALUE);
            if(format==C.ENCODING_PCM_FLOAT) original.putFloat(-.17f).putFloat(.09f);
            original.flip();
            int bytes=original.remaining();
            GainSink.multiply(original,output,format,200);
            assertEquals(bytes,output.position());output.flip();
            if(format==C.ENCODING_PCM_16BIT){
                assertEquals(9000,output.getShort());assertEquals(Short.MIN_VALUE,output.getShort());assertEquals(Short.MAX_VALUE,output.getShort());
            }
            if(format==C.ENCODING_PCM_24BIT){
                byte[] actual=new byte[6];output.get(actual);assertArrayEquals(new byte[]{10,0,0,-2,-1,-1},actual);
            }
            if(format==C.ENCODING_PCM_32BIT){assertEquals(476804,output.getInt());assertEquals(Integer.MIN_VALUE,output.getInt());}
            if(format==C.ENCODING_PCM_FLOAT){assertEquals(-.34f,output.getFloat(),.00001f);assertEquals(.18f,output.getFloat(),.00001f);}
        }
    }

    private static void prepare(BaseAudioProcessor processor,int channels,int target) throws Exception {
        AudioProcessor.AudioFormat output=processor.configure(
                new AudioProcessor.AudioFormat(RATE,channels,C.ENCODING_PCM_16BIT));
        assertEquals(target,output.channelCount);
        assertEquals(RATE,output.sampleRate);
        processor.flush(AudioProcessor.StreamMetadata.DEFAULT);
    }
    private static ByteBuffer block(BaseAudioProcessor p,int channels,int selected,int frames) {
        ByteBuffer input=ByteBuffer.allocateDirect(frames*channels*2).order(ByteOrder.nativeOrder());
        for(int j=0;j<frames;j++)for(int c=0;c<channels;c++)
            input.putShort((short)(c==selected?14000:0));
        input.flip();
        p.queueInput(input);
        assertFalse(input.hasRemaining());
        return p.getOutput().order(ByteOrder.nativeOrder());
    }

    @Test public void fixedRendersEachSpeakerAndClearsHistoryAfterSeek() throws Exception {
        for(int count:new int[]{1,2,3,4,5,6,7,8}) {
            HeadphoneAudio processor=new HeadphoneAudio(null);
            prepare(processor,count,2);
            for(int ch=0;ch<count;ch++) {
                ByteBuffer output=block(processor,count,ch,96);
                assertEquals(96*4,output.remaining());
                assertTrue(output.getShort(380)>0);
                assertTrue(output.getShort(382)>0);
                processor.flush(AudioProcessor.StreamMetadata.DEFAULT);
                ByteBuffer silence=block(processor,count,-1,48);
                while(silence.hasRemaining())assertEquals(0,silence.getShort());
            }
            processor.reset();
        }
    }

    @Test public void turningTowardTheRightPlacesTheCentreSpeakerToTheLeft() throws Exception {
        HeadphoneAudio processor=new HeadphoneAudio(null);
        prepare(processor,6,2);
        for(int yaw:new int[]{0,60,-60}) {
            processor.setDirection(yaw);
            ByteBuffer output=block(processor,6,2,RATE/10);
            int left=output.getShort(output.limit()-4);
            int right=output.getShort(output.limit()-2);
            if(yaw==0)assertEquals(left,right);
            if(yaw>0)assertTrue(left>right*1.5);
            if(yaw<0)assertTrue(right>left*1.5);
        }
        assertEquals(-90,HeadPose.heading(0,0,(float)Math.PI/2),.001);
        assertEquals(0,HeadPose.heading(0,0,0),.001);
        ByteBuffer packet=ByteBuffer.allocate(49).order(ByteOrder.LITTLE_ENDIAN);
        packet.putDouble(24,37.5);
        assertEquals(37.5,HeadPose.decode(packet,48),.001);
        assertTrue(Float.isNaN(HeadPose.decode(packet,49)));
        packet.putDouble(24,Double.NaN);
        assertTrue(Float.isNaN(HeadPose.decode(packet,48)));
    }

    @Test public void tvRoutingKeepsDialogueAndBothRearPairs() throws Exception {
        for(int target:new int[]{2,6}){
            SpeakerMix processor=new SpeakerMix(target);
            prepare(processor,8,target);
            for(int ch=0;ch<8;ch++){
                ByteBuffer out=block(processor,8,ch,12);
                assertEquals(12*target*2,out.remaining());
                if(target==6){
                    int to=ch<6?ch:ch-2;
                    for(int i=0;i<6;i++)assertEquals(i==to,out.getShort(i*2)!=0);
                }else if(ch==2||ch==3) {
                    assertTrue(out.getShort(0)>0);
                    assertEquals(out.getShort(0),out.getShort(2));
                }else {
                    assertTrue(out.getShort((ch%2)*2)>0);
                    assertEquals(0,out.getShort((1-ch%2)*2));
                }
            }
        }
        SpeakerMix limited=new SpeakerMix(6);
        assertEquals(AudioProcessor.AudioFormat.NOT_SET,limited.configure(
                new AudioProcessor.AudioFormat(RATE,2,C.ENCODING_PCM_16BIT)));
    }

    @Test public void tvAndHandheldShowDifferentSoundChoices() throws Exception {
        android.content.Context app=InstrumentationRegistry.getInstrumentation().getTargetContext();
        android.content.SharedPreferences prefs=Options.store(app);
        assertArrayEquals(new String[]{"Device","Fixed","Head tracking","Off"},Options.SPATIAL);
        assertArrayEquals(new String[]{"Auto","Stereo","Up to 5.1","Up to 7.1","HDMI passthrough",
                "Mono","Left only","Right only","Swap left and right"},Options.TV_SOUND);
        assertArrayEquals(new String[]{"Auto","Stereo","Up to 5.1","Up to 7.1",
                "Mono","Left only","Right only","Swap left and right"},Options.PHONE_SOUND);
        assertTrue(Options.TV_SOUND[2].contains("5.1"));
        assertTrue(Options.TV_SOUND[3].contains("7.1"));
        int old=prefs.getInt("spatialMode",-1);
        try{
            prefs.edit().putInt("spatialMode",2).apply();
            if(Options.television(app))assertNotEquals(2,Options.spatial(app));
            else assertEquals(2,Options.spatial(app));
        }finally{
            if(old>=0)prefs.edit().putInt("spatialMode",old).apply();
            else prefs.edit().remove("spatialMode").apply();
        }
    }
}
