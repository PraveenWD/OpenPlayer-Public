package org.openplayer.app;

import static org.junit.Assert.*;

import android.content.Context;
import android.content.ContextWrapper;
import android.content.SharedPreferences;
import android.opengl.EGL14;
import android.opengl.EGLContext;
import android.opengl.EGLDisplay;
import android.opengl.EGLSurface;
import android.opengl.GLES20;
import androidx.media3.common.C;
import androidx.media3.common.Metadata;
import androidx.media3.common.text.Cue;
import androidx.media3.extractor.metadata.vorbis.VorbisComment;
import androidx.media3.extractor.metadata.id3.TextInformationFrame;
import java.util.Arrays;
import java.util.Collections;
import androidx.media3.common.audio.AudioProcessor;
import androidx.media3.common.util.GlUtil;
import androidx.media3.common.util.Size;
import androidx.media3.effect.BaseGlShaderProgram;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;

/** Synthetic textures and PCM only. Keep the user's playback preferences untouched. */
@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
@RunWith(AndroidJUnit4.class)
public final class MediaControlsTest {
    private static final String STORE="media-controls-instrumentation";
    private Context context;
    private PreferencesModel model;

    @Before public void isolate(){
        context=new ContextWrapper(InstrumentationRegistry.getInstrumentation().getTargetContext()){
            @Override public SharedPreferences getSharedPreferences(String name,int mode){
                return super.getSharedPreferences(STORE,MODE_PRIVATE);
            }
        };
        Options.store(context).edit().clear().apply();
        model=new PreferencesModel(false);
    }

    @After public void clean(){context.deleteSharedPreferences(STORE);}

    @Test public void controlsTimeoutPreservesLegacyIndicesAndSupportsEverySecond(){
        int[] oldSeconds={2,3,5,10,0};
        for(boolean tv:new boolean[]{false,true}){
            model=new PreferencesModel(tv);
            SharedPreferences saved=Options.store(context);
            saved.edit().clear().apply();
            assertEquals(3000,Options.hideDelayMs(context));
            for(int raw=0;raw<oldSeconds.length;raw++){
                saved.edit().putInt("hide",raw).apply();
                assertEquals(oldSeconds[raw]*1000L,Options.hideDelayMs(context));
                int choice=Options.index(context,"hide",Options.DEFAULT_HIDE,Options.HIDE_TIMES.length);
                assertTrue(model.save(context,"hide",choice));
                assertEquals(raw,saved.getInt("hide",-1));
            }
            for(int seconds=1;seconds<=10;seconds++){
                assertTrue(model.save(context,"hide",seconds-1));
                assertEquals(seconds*1000L,Options.hideDelayMs(context));
                assertEquals(seconds+(seconds==1?" second":" seconds"),Options.HIDE_TIMES[seconds-1]);
            }
            assertTrue(model.save(context,"hide",10));
            assertEquals("Never",Options.HIDE_TIMES[10]);
            assertEquals(0,Options.hideDelayMs(context));
            assertFalse(model.save(context,"hide",11));
            assertFalse(model.save(context,"hide",-1));
            assertEquals(0,Options.hideDelayMs(context));
            saved.edit().putInt("hide",1000).apply();
            assertEquals(3000,Options.hideDelayMs(context));
        }
    }

    @Test public void neutralDefaultsAndBoundedControlsOnPhoneAndTv(){
        for(boolean tv:new boolean[]{false,true}){
            model=new PreferencesModel(tv);
            Options.store(context).edit().clear().apply();
            assertNull(PictureFilter.selected(context));
            assertNull(GraphicEqualizer.selected(context));
            assertNull(RestoreProcessor.selected(context));
            assertTrue(model.save(context,"restore",4));
            assertNotNull(RestoreProcessor.selected(context));
            assertFalse(model.save(context,"restore",5));
            assertTrue(model.save(context,"restore",0));
            assertNull(RestoreProcessor.selected(context));
            assertFalse(model.save(context,"rotation",4));
            assertFalse(model.save(context,"brightness",-1));
            assertFalse(model.save(context,"eq31",9));
            assertFalse(model.save(context,"eqUnknown",1));
            assertEquals(0,GraphicEqualizer.preset(context));
            assertNull(PictureFilter.selected(context));
            for(String key:new String[]{"rotation","flip","crop","brightness","contrast","saturation","hue","gamma","enhance","denoise"}){
                assertTrue(model.save(context,key,1));
                assertNotNull(key,PictureFilter.selected(context));
                assertTrue(model.save(context,key,0));
                assertNull(key,PictureFilter.selected(context));
            }
            assertTrue(model.save(context,"eq",GraphicEqualizer.CUSTOM));
            assertNull(GraphicEqualizer.selected(context));
            assertTrue(model.save(context,"eq",1));
            assertTrue(model.save(context,"eq1000",6));
            assertEquals(GraphicEqualizer.CUSTOM,GraphicEqualizer.preset(context));
            assertNotNull(GraphicEqualizer.selected(context));
            assertTrue(model.save(context,"eq",2));
            assertNull(GraphicEqualizer.selected(context));
            assertTrue(model.save(context,"eq",GraphicEqualizer.CUSTOM));
            assertNotNull(GraphicEqualizer.selected(context));
        }
    }

    @Test public void eachBandProducesSixDbAtItsCentreWithoutChannelLeakage() throws Exception {
        int rate=48000;
        for(int hz:GraphicEqualizer.FREQUENCIES){
            assertTrue(model.save(context,"eq"+hz,6));
            GraphicEqualizer eq=GraphicEqualizer.selected(context);
            AudioProcessor.AudioFormat stereo=new AudioProcessor.AudioFormat(rate,2,C.ENCODING_PCM_16BIT);
            assertEquals(stereo,eq.configure(stereo));
            eq.flush(AudioProcessor.StreamMetadata.DEFAULT);
            ByteBuffer pcm=buffer(rate*4);
            double reference=0,rendered=0;
            for(int i=0;i<rate;i++){
                short sample=(short)Math.round(3000*Math.sin(2*Math.PI*i*hz/rate));
                pcm.putShort(sample).putShort((short)0);
                if(i>=rate/2)reference+=sample*sample;
            }
            pcm.flip();
            eq.queueInput(pcm);
            assertTrue(eq.processing());
            assertFalse(pcm.hasRemaining());
            ByteBuffer out=eq.getOutput().order(ByteOrder.nativeOrder());
            assertEquals(rate*4,out.remaining());
            int leak=0;
            for(int i=0;i<rate;i++){
                int left=out.getShort();
                leak|=out.getShort();
                if(i>=rate/2)rendered+=left*left;
            }
            assertEquals(0,leak);
            assertEquals(hz+" Hz",6,10*Math.log10(rendered/reference),.03);
            eq.flush(AudioProcessor.StreamMetadata.DEFAULT);
            eq.queueInput(buffer(32));
            out=eq.getOutput();
            while(out.hasRemaining())assertEquals(0,out.getShort());
            eq.reset();
            assertFalse(eq.processing());
            assertTrue(model.save(context,"eq"+hz,0));
        }
    }

    @Test public void preampPreservesSurroundFramesAndSkipsUnsupportedInputs() throws Exception {
        assertTrue(model.save(context,"eq16000",3));
        GraphicEqualizer high=GraphicEqualizer.selected(context);
        assertEquals(AudioProcessor.AudioFormat.NOT_SET,high.configure(
                new AudioProcessor.AudioFormat(32000,2,C.ENCODING_PCM_16BIT)));
        assertEquals(AudioProcessor.AudioFormat.NOT_SET,high.configure(
                new AudioProcessor.AudioFormat(48000,2,C.ENCODING_AC3)));
        assertTrue(model.save(context,"eq16000",0));
        assertTrue(model.save(context,"eqPreamp",8));
        GraphicEqualizer eq=GraphicEqualizer.selected(context);
        AudioProcessor.AudioFormat surround=new AudioProcessor.AudioFormat(48000,8,C.ENCODING_PCM_16BIT);
        assertEquals(surround,eq.configure(surround));
        eq.flush(AudioProcessor.StreamMetadata.DEFAULT);
        ByteBuffer frame=buffer(16);
        for(int i:new int[]{0,10,-10,1000,-1000,30000,-30000,0})frame.putShort((short)i);
        frame.flip();
        eq.queueInput(frame);
        ByteBuffer out=eq.getOutput().order(ByteOrder.nativeOrder());
        assertEquals(16,out.remaining());
        for(int expected:new int[]{0,40,-40,3981,-3981,32767,-32768,0})assertEquals(expected,out.getShort());
        eq.reset();
    }

    private static ByteBuffer buffer(int bytes){
        return ByteBuffer.allocateDirect(bytes).order(ByteOrder.nativeOrder());
    }

    @Test public void everyPhoneAndTvSettingRoundTrips() {
        for(boolean television:new boolean[]{false,true}){
            model=new PreferencesModel(television);
            Options.store(context).edit().clear().apply();
            java.util.HashSet<String> keys=new java.util.HashSet<>();
            int values=0;
            for(String section:new String[]{"Home","Stream","Playback","Appearance","Controls","Auto pause",
                    "Video","Picture","Audio","Graphic equalizer","Subtitles","Files"}){
                for(PreferencesModel.Field field:model.controls(section)){
                    String key=field.id;
                    assertTrue(key,keys.add(key));
                    assertFalse(key,model.save(context,key,-1));
                    assertFalse(key,model.save(context,key,key.equals("accent")?0x1000001:field.labels.length));
                    for(int i=0;i<field.labels.length;i++){
                        assertTrue(key,model.save(context,key,i));
                        int actual=field.toggle()?(Options.enabled(context,key,i==0)?1:0):
                                Options.index(context,key,-1,field.labels.length);
                        assertEquals(key,i,actual);
                        values++;
                    }
                    assertTrue(key,model.save(context,key,field.initial));
                }
            }
            for(String key:new String[]{"aspect","zoom","deinterlace","gain","compressor","normalize",
                    "subtitleFont","subtitlePosition","subtitleAlignment","subtitleOutline","styling"})
                assertTrue(key,keys.contains(key));
            assertEquals(television,keys.contains("pauseControls"));
            assertEquals(!television,keys.contains("pausePhoneControls"));
            assertFalse(model.save(context,"shortcuts",1));
            assertFalse(model.save(context,"unknown",0));
            android.util.Log.i("OPChecks",(television?"TV":"Mobile")+" preferences "+keys.size()+" options "+values);
        }
    }

    private ByteBuffer process(int channels,int count,short... samples) throws Exception {
        DynamicsProcessor effect=DynamicsProcessor.selected(context);
        assertNotNull(effect);
        AudioProcessor.AudioFormat format=new AudioProcessor.AudioFormat(48000,channels,C.ENCODING_PCM_16BIT);
        assertEquals(format,effect.configure(format));
        effect.metadata(new Metadata(new VorbisComment("REPLAYGAIN_TRACK_GAIN","-6.02 dB")));
        effect.flush(AudioProcessor.StreamMetadata.DEFAULT);
        ByteBuffer data=buffer(count*channels*2);
        for(int i=0;i<count*channels;i++)data.putShort(samples[i%samples.length]);
        data.flip();
        effect.queueInput(data);
        assertFalse(data.hasRemaining());
        ByteBuffer out=effect.getOutput().order(ByteOrder.nativeOrder());
        assertEquals(count*channels*2,out.remaining());
        return out;
    }

    @Test public void trackAndAlbumTagsAreIndependentAndMissingTagsPreserveSamples() throws Exception {
        assertNull(DynamicsProcessor.selected(context));
        Metadata tags=new Metadata(new VorbisComment("ReplayGain_Track_Gain"," -6.02 dB "),
                new TextInformationFrame("TXXX","REPLAYGAIN_ALBUM_GAIN",Collections.singletonList("+3.0 dB")));
        assertEquals(.5f,DynamicsProcessor.taggedGain(tags,1),.001f);
        assertEquals(1.4125f,DynamicsProcessor.taggedGain(tags,2),.001f);
        for(String malformed:new String[]{"NaN","+1000 dB","garbage","Infinity"})
            assertEquals(0,DynamicsProcessor.taggedGain(new Metadata(new VorbisComment(
                    "REPLAYGAIN_TRACK_GAIN",malformed)),1),0);
        assertTrue(model.save(context,"gain",1));
        ByteBuffer out=process(8,2,(short)16000,(short)-14000);
        while(out.hasRemaining()){assertEquals(8000,out.getShort(),1);assertEquals(-7000,out.getShort(),1);}
        assertTrue(model.save(context,"gain",2));
        out=process(6,10,(short)-32768,(short)32767);
        while(out.hasRemaining()){assertEquals(-32768,out.getShort());assertEquals(32767,out.getShort());}
    }

    @Test public void dynamicsActOnAllChannelsWithoutAddingPlaybackTime() throws Exception {
        int last=30000;
        for(int i=1;i<4;i++){
            assertTrue(model.save(context,"compressor",i));
            ByteBuffer out=process(6,24000,(short)30000,(short)-15000,(short)0);
            int value=out.getShort(out.limit()-6);
            assertTrue(value>0&&value<last);
            assertEquals(-value/2f,out.getShort(out.limit()-4),1f);
            assertEquals(0,out.getShort(out.limit()-2));
            last=value;
        }
        assertTrue(model.save(context,"compressor",0));
        last=1400;
        for(int i=1;i<4;i++){
            assertTrue(model.save(context,"normalize",i));
            ByteBuffer out=process(2,96000,(short)1400);
            int value=out.getShort(out.limit()-2);
            assertTrue("quiet "+value,value>last);
            last=value;
            out=process(2,96000,(short)25000);
            assertTrue(out.getShort(out.limit()-2)<25000);
        }
        assertEquals(AudioProcessor.AudioFormat.NOT_SET,DynamicsProcessor.selected(context).configure(
                new AudioProcessor.AudioFormat(48000,2,C.ENCODING_AC3)));
    }

    @Test public void localChannelModesAndLegacySettings() throws Exception {
        boolean tv=Options.television(context);
        model=new PreferencesModel(tv);
        int[][] expected={{350,350},{500,500},{200,200},{200,500}};
        for(int i=0;i<expected.length;i++){
            assertTrue(model.save(context,tv?"tvSound":"channels",(tv?5:4)+i));
            assertEquals(2,Options.channelLimit(context));
            ByteBuffer result=process(2,1,(short)500,(short)200);
            assertEquals(expected[i][0],result.getShort());
            assertEquals(expected[i][1],result.getShort());
        }
        Options.store(context).edit().putBoolean("subtitleStyle",false).apply();
        assertEquals(1,Options.styling(context));
        assertTrue(model.save(context,"styling",2));
        assertEquals(2,Options.styling(context));
    }

    @Test public void captionAnchorsRespectSimultaneousLinesAndOriginalPlacement(){
        Cue one=new Cue.Builder().setText("first").setLine(.42f,Cue.LINE_TYPE_FRACTION).build();
        Cue two=new Cue.Builder().setText("second").build();
        Cue vertical=one.buildUpon().setVerticalType(Cue.VERTICAL_TYPE_RL).build();
        assertSame(one,CaptionLayer.layout(Collections.singletonList(one),0,0,0).get(0));
        Cue top=CaptionLayer.layout(Arrays.asList(one,two),1,2,1).get(0);
        assertEquals("first\nsecond",top.text.toString());
        assertEquals(.06f,top.line,0);
        assertEquals(Cue.ANCHOR_TYPE_START,top.positionAnchor);
        assertEquals(android.text.Layout.Alignment.ALIGN_NORMAL,top.textAlignment);
        Cue middle=CaptionLayer.layout(Collections.singletonList(one),0,1,2).get(0);
        assertEquals(.5f,middle.line,0);
        assertEquals(Cue.ANCHOR_TYPE_END,middle.positionAnchor);
        assertEquals(android.text.Layout.Alignment.ALIGN_OPPOSITE,middle.textAlignment);
        assertEquals(Cue.DIMEN_UNSET,CaptionLayer.layout(Collections.singletonList(one),2,0,0).get(0).line,0);
        assertSame(vertical,CaptionLayer.layout(Collections.singletonList(vertical),2,1,2).get(0));
    }

    @Test public void localReactionsOnlyLoadBundledAnimations(){
        for(String id:new String[]{"love","laugh","cheer"})assertNotNull(ReactionIcon.load(context,id,48));
        assertNull(ReactionIcon.load(context,"other",48));
        assertNull(ReactionIcon.load(context,null,48));
    }

    @Test public void gpuRendersRotationFlipsCropAndToneOnRealPixels() throws Exception {
        EGLDisplay display=GlUtil.getDefaultEglDisplay();
        EGLContext gl=GlUtil.createEglContext(display);
        EGLSurface surface=GlUtil.createFocusedPlaceholderEglSurface(gl,display);
        try {
            assertTrue(model.save(context,"deinterlace",1));
            assertPixels(render(4,2,false),10,20,30,40,30,40,50,60);
            assertTrue(model.save(context,"deinterlace",2));
            assertNull(PictureFilter.selected(context));
            assertTrue(model.save(context,"rotation",1));
            // Input rows from the bottom up: 10 20 30 40 and 50 60 70 80.
            assertPixels(render(2,4,false),40,80,30,70,20,60,10,50);
            assertTrue(model.save(context,"flip",2));
            assertPixels(render(2,4,false),10,50,20,60,30,70,40,80);
            assertTrue(model.save(context,"flip",1));
            assertTrue(model.save(context,"crop",5));
            assertPixels(render(2,2,false),70,30,60,20);
            Options.store(context).edit().clear().apply();
            for(String key:new String[]{"brightness","contrast","gamma","hue","saturation","denoise","enhance"})
                assertTrue(model.save(context,key,key.equals("gamma")?6:key.equals("brightness")?5:key.equals("contrast")?4:1));
            int expected=(int)Math.round(255*Math.pow((64/255.0-.5)*1.05+.5+.15,1/1.3));
            ByteBuffer out=render(4,2,true);
            for(int i=0;i<8;i++){
                for(int channel=0;channel<3;channel++)assertEquals(expected,out.get()&255,2);
                assertEquals(192,out.get()&255,1);
            }
        } finally {
            if(surface!=EGL14.EGL_NO_SURFACE)GlUtil.destroyEglSurface(display,surface);
            GlUtil.destroyEglContext(display,gl);
            GlUtil.terminate(display);
        }
    }

    private static void assertPixels(ByteBuffer data,int... values){
        for(int value:values){
            for(int channel=0;channel<3;channel++)assertEquals(value,data.get()&255,1);
            assertEquals(192,data.get()&255,1);
        }
    }

    private ByteBuffer render(int w,int h,boolean flat) throws Exception {
        BaseGlShaderProgram pass=(BaseGlShaderProgram)PictureFilter.selected(context).toGlShaderProgram(context,false);
        int source=GlUtil.createTexture(4,2,false);
        int target=GlUtil.createTexture(w,h,false);
        int fbo=GlUtil.createFboForTexture(target);
        try {
            ByteBuffer pixels=buffer(4*2*4);
            for(int i=1;i<=8;i++){
                byte value=(byte)(flat?64:i*10);
                pixels.put(value).put(value).put(value).put((byte)192);
            }
            pixels.flip();
            GLES20.glBindTexture(GLES20.GL_TEXTURE_2D,source);
            GLES20.glTexSubImage2D(GLES20.GL_TEXTURE_2D,0,0,0,4,2,GLES20.GL_RGBA,GLES20.GL_UNSIGNED_BYTE,pixels);
            Size size=pass.configure(4,2);
            assertEquals(w,size.getWidth());
            assertEquals(h,size.getHeight());
            GlUtil.focusFramebufferUsingCurrentContext(fbo,w,h);
            pass.drawFrame(source,0);
            ByteBuffer result=buffer(w*h*4);
            GLES20.glReadPixels(0,0,w,h,GLES20.GL_RGBA,GLES20.GL_UNSIGNED_BYTE,result);
            GlUtil.checkGlError();
            return result;
        } finally {
            pass.release();
            GlUtil.deleteFbo(fbo);
            GlUtil.deleteTexture(target);
            GlUtil.deleteTexture(source);
        }
    }
}
