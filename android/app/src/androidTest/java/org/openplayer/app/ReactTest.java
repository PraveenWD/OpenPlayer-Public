package org.openplayer.app;

import android.app.Instrumentation;
import android.content.Intent;
import android.os.SystemClock;
import android.view.KeyEvent;
import androidx.test.platform.app.InstrumentationRegistry;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;
import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

/** Drive the actual packaged UI in its native host, including the player surface. */
@RunWith(AndroidJUnit4.class)
@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
public final class ReactTest {
    @Test public void unifiedDecoderMatchesAndroidVersion() {
        assertTrue(androidx.media3.decoder.ffmpeg.FfmpegLibrary.isAvailable());
        String version=androidx.media3.decoder.ffmpeg.FfmpegLibrary.getVersion();
        assertNotNull(version);
        assertTrue(version,version.startsWith(android.os.Build.VERSION.SDK_INT>=26?"Lavc61.":"Lavc60."));
        assertTrue(androidx.media3.decoder.ffmpeg.FfmpegLibrary.supportsFormat("audio/ac3"));
        if(android.os.Build.VERSION.SDK_INT>=26)
            assertTrue(androidx.media3.decoder.ffmpeg.FfmpegLibrary.supportsFormat("audio/true-hd"));
    }

    private Instrumentation harness;
    private MainActivity host;

    @Before public void launch() throws Exception {
        harness=InstrumentationRegistry.getInstrumentation();
        MainActivity.testNativeControls=false;
        Options.store(harness.getTargetContext()).edit().putBoolean("asked",true).putInt("layout",1).apply();
        Intent intent=new Intent(harness.getTargetContext(),MainActivity.class);
        intent.setFlags(Intent.FLAG_ACTIVITY_NEW_TASK|Intent.FLAG_ACTIVITY_CLEAR_TASK);
        host=(MainActivity)harness.startActivitySync(intent);
        waitFor("app navigation","!!document.querySelector('.app:not([inert]) .navbar')");
    }
    @After public void stop(){
        if(host!=null)harness.runOnMainSync(host::finish);
    }
    private String js(String expression) throws Exception {
        CountDownLatch latch=new CountDownLatch(1);
        AtomicReference<String> result=new AtomicReference<>();
        harness.runOnMainSync(()->{
            if(host.frontend==null){latch.countDown();return;}
            host.frontend.view.evaluateJavascript(expression,value->{result.set(value);latch.countDown();});
        });
        assertTrue("No answer from app interface",latch.await(6,TimeUnit.SECONDS));
        return result.get();
    }
    private void waitFor(String name,String predicate) throws Exception {
        long deadline=SystemClock.elapsedRealtime()+24000;
        while(SystemClock.elapsedRealtime()<deadline){
            if("true".equals(js("Boolean("+predicate+")")))return;
            SystemClock.sleep(150);
        }
        fail("Missing "+name+" in "+js("document.body.innerText.slice(0,140).replace(/[0-9]{4} [0-9]{4}/g,'[hidden]')"));
    }
    private void click(String selector) throws Exception {
        waitFor(selector,"document.querySelector('"+selector+"')");
        js("document.querySelector('"+selector+"').click()");
    }
    @Test public void embeddedSettings() throws Exception {
        assertEquals("\"https://appassets.androidplatform.net\"",js("location.origin"));
        assertEquals("false",js("document.body.textContent.toLowerCase().includes('profile')"));
        click("[aria-label=\"Settings\"]");
        click(".settings-group[aria-label=\"Controls\"]");
        waitFor("controls","document.querySelector('[data-setting=hide]')");
        assertEquals("false",js("!!document.querySelector('[data-setting=layout]') || /Player style|Glass/.test(document.body.innerText)"));
        assertEquals("false",js("document.body.innerText.includes('Start orientation')"));
        click(".settings-group[aria-label=\"Video\"]");
        waitFor("refresh option","(document.querySelector('[data-setting=refresh]')||{innerText:''}).innerText.includes('Refresh rate')");
        waitFor("frame preference","(document.querySelector('[data-setting=frameTiming]')||{innerText:''}).innerText.includes('Keep every frame')");
        click(".settings-group[aria-label=\"Audio\"]");
        waitFor("audio options","(document.querySelector('[data-setting=eq]')||{innerText:''}).innerText.includes('Equalizer')");
        assertEquals("true",js("document.querySelectorAll('.settings-group').length>=8 && document.querySelectorAll('.settings-group[aria-expanded=true]').length===1"));
        harness.waitForIdleSync();
        assertTrue("The Android test window must have focus",host.hasWindowFocus());
        harness.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK);
        harness.waitForIdleSync();
        waitFor("back from settings","document.querySelector('.app:not([inert]) .navbar') && !document.querySelector('.settings-group')");
        assertFalse(host.isFinishing());
        assertEquals("false",js("!!document.querySelector('[aria-label=\"Library\"]')"));
        waitFor("import action","document.querySelector('.navbar [aria-label^=\"Add \"]')");
    }
    // Exercise actual controls and their native bridge only on an explicitly
    // isolated test install. No online lookup or storage permission requests.
    private void saved(String key,int value,boolean toggle) throws Exception {
        long deadline=SystemClock.elapsedRealtime()+4000;
        int last=-1;
        do{
            last=toggle?(Options.enabled(host,key,value==0)?1:0):Options.index(host,key,0,0x1000001);
            if(last==value)return;
            SystemClock.sleep(35);
        }while(SystemClock.elapsedRealtime()<deadline);
        assertEquals(key,value,last);
    }

    private void selectOption(String key,String name) throws Exception {
        click("[data-setting="+key+"]");
        String query="Array.from(document.querySelectorAll('.panel .choice,.panel .theme-sample')).find(b=>b.textContent.trim()==="+
                org.json.JSONObject.quote(name)+")";
        waitFor("option "+key+" / "+name,query);
        js(query+".click()");
    }

    @Test public void streamTabReviewsMagnetWithoutLeavingBrowse() throws Exception {
        String tab="button.stream-destination,button[aria-label=\"Stream\"]";
        waitFor("Stream destination","Array.from(document.querySelectorAll('"+tab+"')).some(b=>b.offsetWidth>0)");
        js("Array.from(document.querySelectorAll('"+tab+"')).find(b=>b.offsetWidth>0).click()");
        waitFor("dedicated Stream page","document.querySelector('main.stream-page #stream-link')");
        assertEquals("false",js("!!document.querySelector('[role=dialog]')"));
        assertEquals("true",js("document.querySelector('.stream-page').innerText.includes('Choose .torrent file')"));
        assertEquals("false",js("/Proxy only|Set up HTTPS/.test(document.querySelector('.stream-page').innerText)"));
        proofStage("stream-entry");
        js("(()=>{const input=document.getElementById('stream-link');"+
           "Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(input,'magnet:?xt=urn:btih:'+'ab'.repeat(20));"+
           "input.dispatchEvent(new Event('input',{bubbles:true}))})()");
        waitFor("valid magnet","document.querySelector('.stream-actions button:not(:disabled).light')");
        click(".stream-actions .light");
        waitFor("consent","document.body.innerText.includes('Use this torrent without a proxy?')");
        proofStage("stream-consent");
        js("Array.from(document.querySelectorAll('.stream-page button')).find(b=>b.innerText.trim()==='Cancel').click()");
        waitFor("cancel","document.querySelector('#stream-link')&&!document.body.innerText.includes('Allow once')");
        click("[aria-label=\"Close Stream\"]");
        waitFor("Home","!document.querySelector('.stream-page')");
    }

    @Test public void sharingHasOneEntryPoint() throws Exception {
        String share=".browse-page [aria-label=\"Share\"]";
        waitFor("Share button","document.querySelector('"+share+"') && document.querySelector('"+share+"').offsetWidth>0");
        assertEquals("1",js("document.querySelectorAll('"+share+" svg path').length"));
        click(".navbar [aria-label=\"Add video\"],.navbar [aria-label=\"Add local video\"]");
        waitFor("Add panel","document.querySelector('.panel[aria-label=\"Add to library\"]')");
        assertEquals("false",js("/Local Server|Local Share|Watch Party|Cast/.test(document.querySelector('.panel').textContent)"));
        click("[aria-label=\"Close Add to library\"]");
        click("[aria-label=\"Settings\"]");
        waitFor("Settings","document.querySelector('.settings-group')");
        assertEquals("false",js("/Local Server|Local Share|Watch Party/.test(document.querySelector('.panel').textContent)"));
        click("[aria-label=\"Close Settings\"],.phone-settings [aria-label=Back]");
        click(share);
        waitFor("Local Share, Find a server and Watch Party","document.querySelectorAll('.share-menu button').length===3");
        click(".share-menu [aria-label=\"Local Share\"]");
        waitFor("Local Share panel","document.querySelector('.panel[aria-label=\"Local Server\"]')");
        assertEquals("false",js("document.querySelector('.server').innerText.includes('Find a server')"));
        assertFalse(host.server.engaged());
        assertFalse(host.session.busy());
    }
    @Test public void emptyHomeAndBuiltInCast() throws Exception {
        assumeTrue("1".equals(InstrumentationRegistry.getArguments().getString("isolated")));
        assumeTrue(Catalog.read().videos.isEmpty());
        waitFor("empty Home","document.querySelector('.empty-home svg.empty-frames')");
        assertEquals("\"rgb(0, 0, 0)\"",js("getComputedStyle(document.querySelector('.empty-home')).backgroundColor"));
        assertEquals("true",js("document.querySelector('.empty-frames').getBoundingClientRect().height>32"+
                "&&document.querySelector('.empty-home h1').textContent==='No video'"+
                "&&!document.querySelector('.empty-home img,.empty-home .hero')"));
        assertEquals("\"Find videos|Search videos|Stream\"",js("Array.from(document.querySelectorAll('.empty-actions button')).map(b=>b.textContent).join('|')"));
        proofStage("empty-home");
        click(".navbar [aria-label=Cast]");
        waitFor("Built-in Cast","document.querySelector('.cast-menu')&&document.querySelector('.cast-menu').innerText.includes('Built-in Cast')");
        assertEquals("true",js("document.querySelector('[aria-label=\"Cast a title\"]').disabled&&!!document.querySelector('[aria-label=\"Device Cast\"]')"));
        assertFalse(host.server.engaged());
        proofStage("cast-menu");
        click(".cast-menu [aria-label=\"Receive Cast\"]");
        waitFor("nearby server controls","document.querySelector('.nearby-header')&&!document.querySelector('[aria-label=\"Receive Cast as\"]')");
        assertEquals("false",js("!!document.querySelector('[aria-label=\"Device Cast\"]')"));
        click("[aria-label=\"Close Receive Cast\"]");
        waitFor("receiver closed","!document.querySelector('.panel')");
        harness.runOnMainSync(()->assertFalse(host.server.engaged()));
    }

    private void awaitServerState(java.util.function.BooleanSupplier check,String message) {
        boolean[] ready={false};
        long timeout=SystemClock.elapsedRealtime()+15000;
        while(SystemClock.elapsedRealtime()<timeout){
            harness.runOnMainSync(()->ready[0]=check.getAsBoolean());
            if(ready[0])return;
            SystemClock.sleep(100);
        }
        fail(message);
    }

    @Test public void backgroundCastAndShareRetainOnlyTheApprovedTitle() throws Exception {
        assumeTrue("1".equals(InstrumentationRegistry.getArguments().getString("isolated")));
        String spec=InstrumentationRegistry.getArguments().getString("nativePlayback");
        assumeTrue(spec!=null&&spec.matches("content://media/external/video/media/[0-9]+"));
        Catalog.Video video=new Catalog.Video(LocalInterface.object("id",900001,"title","Night Drive",
                "name","Night Drive.mp4","location",spec,"position",0,"duration",120000,"finished",false));
        harness.runOnMainSync(()->host.library.videos.add(video));
        for(boolean cast:new boolean[]{false,true}){
            if(cast)harness.runOnMainSync(()->host.server.cast(video.id,true,false));
            else{
                harness.runOnMainSync(()->host.server.shareTitle(video));
                awaitServerState(()->host.server.status().optJSONArray("items")!=null,"Missing movie review");
                harness.runOnMainSync(()->{
                    org.json.JSONArray rows=host.server.status().optJSONArray("items");
                    assertEquals(1,rows.length());
                    long review=rows.optJSONObject(0).optLong("reviewId");
                    assertTrue(review>0);
                    host.server.startTitle(review+1);
                    assertFalse(host.server.status().optBoolean("connecting"));
                    assertFalse(host.server.connectedInBackground());
                    host.server.startTitle(review);
                });
            }
            awaitServerState(()->host.server.connectedInBackground()&&host.server.hasPeerOrCode(),"No active LAN service");
            harness.runOnMainSync(()->host.moveTaskToBack(true));
            try{
                awaitServerState(()->!host.onScreen(),"App did not enter the background");
                SystemClock.sleep(7500);
                harness.runOnMainSync(()->{
                    assertFalse(host.onScreen());
                    assertTrue(host.server.connectedInBackground());
                    assertEquals(cast,host.server.casting());
                    assertEquals("host",host.server.status().optString("role"));
                    assertEquals(1,host.server.status().optJSONArray("items").length());
                });
            }finally{
                harness.runOnMainSync(()->host.startActivity(new Intent(host,MainActivity.class)
                        .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP|Intent.FLAG_ACTIVITY_REORDER_TO_FRONT)));
            }
            awaitServerState(host::onScreen,"App did not resume");
            harness.runOnMainSync(()->{
                assertTrue(host.server.connectedInBackground());
                host.server.leave();
                assertFalse(SharingService.owns(host.server));
                assertFalse(host.server.engaged());
            });
        }
    }

    @Test public void shareOneMovieAndClearOnlyTheCatalog() throws Exception {
        assumeTrue("1".equals(InstrumentationRegistry.getArguments().getString("isolated")));
        String spec=InstrumentationRegistry.getArguments().getString("nativePlayback");
        assumeTrue(spec!=null&&spec.matches("content://media/external/video/media/[0-9]+"));
        assumeTrue(Catalog.read().videos.isEmpty()&&!Options.enabled(host,"online",false));
        android.net.Uri uri=android.net.Uri.parse(spec);
        long bytes;
        try(android.os.ParcelFileDescriptor fd=host.getContentResolver().openFileDescriptor(uri,"r")){
            assertNotNull(fd);
            bytes=fd.getStatSize();
            assertTrue(bytes>0);
            String target=android.system.Os.readlink("/proc/self/fd/"+fd.getFd());
            String primary=android.os.Environment.getExternalStorageDirectory().getAbsolutePath();
            assertTrue("Fixture descriptor is outside approved local storage",ServerFolder.matchesTarget(
                    ServerFolder.localKey(target,primary),target,primary));
        }
        waitFor("empty library","document.querySelector('.empty-library')");
        // Keep this a catalog test. Home and detail must not start a preview
        // of the file while it is being shared or removed from the catalog.
        Boolean previous=Options.store(host).contains("previews")?Options.enabled(host,"previews",true):null;
        harness.runOnMainSync(()->{
            Options.store(host).edit().putBoolean("previews",false).apply();
            host.frontend.settingsChanged();
        });
        try {
            checkShareAndClear(spec,uri,bytes);
        } finally {
            harness.runOnMainSync(()->{
                android.content.SharedPreferences.Editor edit=Options.store(host).edit();
                if(previous==null)edit.remove("previews");else edit.putBoolean("previews",previous);
                edit.apply();
                host.frontend.settingsChanged();
            });
        }
    }

    private void checkShareAndClear(String spec,android.net.Uri uri,long bytes) throws Exception {
        long id=Catalog.add(new org.json.JSONArray().put(LocalInterface.object("location",spec,"name","Night Drive.mp4"))).getLong(0);
        Catalog.progress(id,12500,120000,false);
        Catalog.Library snapshot=Catalog.read();
        assertEquals(1,snapshot.videos.size());
        harness.runOnMainSync(()->{host.library=snapshot;host.frontend.library();});
        try(ServerFolder source=ServerFolder.readFile(host.getContentResolver(),uri,5,
                java.util.Collections.emptyList(),new android.os.CancellationSignal())){
            assertEquals(1,ServerFolder.count(java.util.Collections.singletonList(source)));
            assertEquals(bytes,ServerFolder.review(java.util.Collections.singletonList(source)).getJSONObject(0).getLong("bytes"));
        }
        click(".navbar [aria-label=Cast]");
        waitFor("enabled, aligned Cast actions","(function(){var rows=document.querySelectorAll('.cast-menu .server-entry');"+
                "if(rows.length!==3||rows[0].disabled)return false;var first=rows[0].getBoundingClientRect();"+
                "for(var i=0;i<rows.length;i++){var row=rows[i].getBoundingClientRect();"+
                "if(Math.abs(first.height-row.height)>1||row.bottom>innerHeight||row.top<0)return false;"+
                "for(var k=0;k<3;k++){var a=rows[0].children[k].getBoundingClientRect(),b=rows[i].children[k].getBoundingClientRect();"+
                "if(Math.abs(a.left+a.width/2-b.left-b.width/2)>1||Math.abs(b.top+b.height/2-row.top-row.height/2)>1)return false;}}return true})()");
        proofStage("cast-ready");
        click("[aria-label=\"Close Cast\"]");
        waitFor("Cast dismissed","!document.querySelector('.cast-menu')");
        if(!Options.television(host)&&host.getResources().getConfiguration().smallestScreenWidthDp>=600){
            waitFor("tablet Share action","document.querySelector('.navbar [aria-label=Share]') && !document.querySelector('.hero [aria-label=Share]')");
            proofStage("home-tablet");
        }else if(!Options.television(host)){
            waitFor("mobile hero","document.querySelector('.app.phone.classic .navbar [aria-label=Share]')");
            proofStage("home-classic");
            harness.runOnMainSync(()->{
                Options.store(host).edit().putInt("home",1).apply();
                host.frontend.settingsChanged();
            });
            try {
                waitFor("one Share in mobile header","!document.querySelector('.hero [aria-label=Share]') && "+
                        "document.querySelectorAll('.browse-page [aria-label=Share]').length===1 && "+
                        "document.querySelector('.hero .round-play').offsetWidth>0");
                String aligned="(function(){var share=document.querySelector('.navbar [aria-label=Share]').getBoundingClientRect(),"+
                        "cast=document.querySelector('.navbar [aria-label=Cast]').getBoundingClientRect(),"+
                        "brand=document.querySelector('.full-title').getBoundingClientRect();"+
                        "return share.width>=44 && share.height>=44 && share.right<=cast.left && "+
                        "Math.abs(share.top-cast.top)<1 && brand.right<=document.querySelector('.navbar .trailing').getBoundingClientRect().left})()";
                waitFor("Share centred with Cast",aligned);
                proofStage("home-share");
                click(".navbar [aria-label=Share]");
                waitFor("only two Home sharing choices","document.querySelectorAll('.share-menu .title-options button').length===2");
                waitFor("Home Share below its icon","(function(){var panel=document.querySelector('.panel[aria-label=Share]'),"+
                        "anchor=document.querySelector('.navbar [aria-label=Share]');if(!panel||!anchor)return false;"+
                        "var a=anchor.getBoundingClientRect(),b=panel.getBoundingClientRect();"+
                        "return Math.abs(b.top-a.bottom-8)<1.5 && b.left>=6 && b.right<=innerWidth-6})()");
                proofStage("home-share-menu");
                click("[aria-label=\"Close Share\"]");
                waitFor("Share closed","!document.querySelector('.share-menu')");
            }finally{
                harness.runOnMainSync(()->{
                    Options.store(host).edit().remove("home").apply();
                    host.frontend.settingsChanged();
                });
            }
        }
        click("[data-rail=\"Continue Watching\"] [data-poster=\""+id+"\"] .poster-face");
        waitFor("Cast next to More","document.querySelector('.detail-head [aria-label=Cast]')&&document.querySelector('.detail-head [aria-label=\"More options\"]')");
        click(".detail [aria-label=Share]");
        waitFor("Share movie","document.querySelector('.share-context')&&document.querySelector('.share-context').textContent.includes('Share movie')");
        waitFor("loaded and aligned movie thumbnail","(function(){"+
                "var box=document.querySelector('.share-context-art'),img=box&&box.querySelector('img.art.loaded:not([hidden])'),"+
                "rows=document.querySelectorAll('.share-menu .title-options button'),content=document.querySelector('.panel-content');"+
                "if(!img||!img.naturalWidth||rows.length!==2||content.scrollHeight>content.clientHeight+1)return false;"+
                "var a=rows[0].getBoundingClientRect(),b=rows[1].getBoundingClientRect(),art=box.getBoundingClientRect();"+
                "return Math.abs(a.width-b.width)<1&&Math.abs(a.top-b.top)<1&&a.right<b.left&&art.bottom<a.top&&"+
                "Math.abs(a.left-art.left)<1&&Math.abs(b.right-art.right)<1})()");
        proofStage("share-movie");
        assertEquals("false",js("document.querySelector('.share-menu').innerText.includes('Local Share')"));
        click(".share-menu [aria-label=\"Watch Party\"]");
        waitFor("title watch party","document.querySelector('.room-options')");
        proofStage("movie-local");
        click("[aria-label=\"Close Watch Party\"]");
        waitFor("close title choices","!document.querySelector('.panel')");
        click(".detail [aria-label=Share]");
        click(".share-context");
        waitFor("single reviewed file","document.querySelector('.server-folder')&&document.querySelector('.server').innerText.includes('Start sharing')");
        waitFor("review photo","(function(){var img=document.querySelector('.share-preview .art.loaded:not([hidden]),.share-preview .review-frame img[data-loaded]');"+
                "return img&&img.naturalWidth&&img.getBoundingClientRect().width>30;})()");
        harness.runOnMainSync(()->{
            org.json.JSONObject state=host.server.status();
            assertEquals("off",state.optString("role"));
            assertEquals(1,state.optJSONArray("items").length());
            assertFalse(state.has("code"));
        });
        proofStage("review");
        click("[aria-label=\"Close Local Server\"]");
        waitFor("review dismissed","!document.querySelector('.panel')");
        harness.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK);
        waitFor("back to library","!document.querySelector('.detail-head')");
        click(".navbar [aria-label=Settings],.bottom-bar [aria-label=Settings]");
        String clear="Array.from(document.querySelectorAll('.panel button')).find(b=>b.textContent.trim()==='Clear library')";
        waitFor("Clear library",clear);
        js(clear+".click()");
        waitFor("clear confirmation","document.querySelector('#remove-title')&&document.querySelector('#remove-title').textContent==='Clear library?'");
        proofStage("confirm-clear");
        click(".prompt-actions button:first-child");
        waitFor("empty again","document.querySelector('.empty-library')&&!document.querySelector('.panel,.hero,[data-poster]')");
        assertTrue(Catalog.read().videos.isEmpty());
        assertFalse(Options.enabled(host,"autoscan",true));
        try(android.os.ParcelFileDescriptor fd=host.getContentResolver().openFileDescriptor(uri,"r")){
            assertNotNull(fd);
            assertEquals(bytes,fd.getStatSize());
        }
        proofStage("after-clear");
    }

    @Test public void settingsThroughTheBundledInterface() throws Exception {
        assumeTrue("1".equals(InstrumentationRegistry.getArguments().getString("isolated")));
        PreferencesModel model=new PreferencesModel(Options.television(host));
        org.json.JSONArray groups=model.get(host);
        if(host.library.rows.isEmpty()){
            waitFor("empty Home","document.querySelector('.empty-library h1') && document.querySelector('.empty-library h1').innerText==='No video'");
            assertEquals("true",js("Array.prototype.every.call(document.querySelectorAll('.empty-actions button'),function(b){"
                    +"var r=b.getBoundingClientRect();return r.width>0&&r.top>=0&&r.bottom<=innerHeight})"));
            assertEquals("true",js("!!document.querySelector('.empty-actions [data-start]') && !document.querySelector('.hero')"));
        }
        click("[aria-label=\"Settings\"]");
        waitFor("settings panel","document.querySelector('.settings-group')");
        assertEquals("false",js("document.body.textContent.toLowerCase().includes('keyboard shortcut')"));
        // Exercise the installed WebView. Chromium 52 can ignore a multi-value
        // inset, letting the whole app scroll instead of the settings list.
        js("document.querySelector('.about').scrollIntoView(false)");
        waitFor("Settings footer with header and navigation visible","(function(){"
                +"var rect=function(q){return document.querySelector(q).getBoundingClientRect()},"
                +"panel=rect('.panel'),header=rect('.panel-header'),search=rect('.setting-search'),footer=rect('.about');"
                +"if(header.top<0 || Math.abs(search.top-header.bottom)>(CSS.supports('position','sticky')?12:1) || footer.top>=panel.bottom"
                +" || document.querySelector('.app').scrollTop!==0)return false;"
                +"if(!document.querySelector('.phone-settings'))return panel.bottom<=innerHeight+1;"
                +"var nav=rect('.bottom-bar');return Math.abs(nav.bottom-innerHeight)<=1"
                +" && Math.abs(panel.bottom-nav.top)<=1 && Math.abs(panel.top)<=1;})()");
        js("document.querySelector('.panel-content').scrollTop=0");
        int tested=0;
        for(int i=0;i<groups.length();i++){
            org.json.JSONObject group=groups.getJSONObject(i);
            String name=group.getString("name");
            if("1".equals(InstrumentationRegistry.getArguments().getString("inventory"))){
                org.json.JSONArray inventory=group.getJSONArray("settings");
                for(int j=0;j<inventory.length();j++){
                    org.json.JSONObject entry=inventory.getJSONObject(j);
                    android.util.Log.i("OPInventory",new org.json.JSONArray().put(name).put(entry.getString("key"))
                            .put(entry.getString("label")).put(entry.getJSONArray("values")).toString());
                }
            }
            if(name.equals("Graphic equalizer"))continue;
            String groupButton=".settings-group[aria-label=\""+name+"\"]";
            if(!"true".equals(js("document.querySelector('"+groupButton+"').getAttribute('aria-expanded')==='true'")))click(groupButton);
            org.json.JSONArray rows=group.getJSONArray("settings");
            boolean restoreLight=false;
            for(int n=0;n<rows.length();n++){
                org.json.JSONObject row=rows.getJSONObject(n);
                String key=row.getString("key"),selector="[data-setting="+key+"]";
                waitFor("row "+key,"document.querySelector('"+selector+"')");
                org.json.JSONArray choices=row.getJSONArray("values");
                int original=row.getInt("index"),next=original==0?1:0;
                if(key.equals("online")||key.equals("autoscan")){
                    android.util.Log.i("OPChecks","visible "+key);
                    continue;
                }
                if(key.equals("eq")){
                    click(selector);
                    click(".eq-presets button:nth-child(2)");
                    saved(key,1,false);
                    assertEquals("11",js("document.querySelectorAll('.eq-editor input').length"));
                    String[] keys={"eqPreamp","eq31","eq62","eq125","eq250","eq500","eq1000","eq2000","eq4000","eq8000","eq16000"};
                    for(int band=0;band<keys.length;band++){
                        js("(function(){var f=document.querySelectorAll('.eq-editor input')["+band+"];"+
                           "Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(f,'3');"+
                           "f.dispatchEvent(new Event('input',{bubbles:true}))})()");
                        saved(keys[band],5,false);
                        android.util.Log.i("OPChecks","changed "+keys[band]);
                        tested++;
                    }
                    click(".eq-actions button:first-child");
                    for(String k:keys)saved(k,0,false);
                    saved(key,0,false);
                    click(".eq-actions button:last-child");
                }else if(key.equals("accent")){
                    click(selector);
                    click(".colour-grid button:nth-child(2)");
                    click(".colour-buttons button:last-child");
                    waitFor("custom accent","document.querySelector('[data-setting=accent]')&&document.querySelector('[data-setting=accent]').textContent.includes('#')");
                    assertTrue(Options.index(host,key,0,0x1000001)>0);
                    click(selector);
                    click(".colour-buttons button:first-child");
                    saved(key,0,false);
                }else if(choices.length()==2&&"Off".equals(choices.getString(0))&&"On".equals(choices.getString(1))){
                    click(selector);
                    saved(key,next,true);
                    waitFor("switch "+key,"document.querySelector('"+selector+"').getAttribute('aria-checked')==='"+(next==1)+"'");
                    if(key.equals("advancedBrightness"))restoreLight=true;
                    else{click(selector);saved(key,original,true);}
                }else{
                    selectOption(key,choices.getString(next));
                    saved(key,next,false);
                    selectOption(key,choices.getString(original));
                    saved(key,original,false);
                }
                android.util.Log.i("OPChecks","changed "+key);
                tested++;
            }
            if(restoreLight){click("[data-setting=advancedBrightness]");saved("advancedBrightness",0,true);}
        }
        assertTrue(tested>=95);
        android.util.Log.i("OPChecks","bridge total "+tested);
    }

    private long queueRequest=1000;

    private long saveQueue(String name,long list,long... order) throws Exception {
        org.json.JSONArray ids=new org.json.JSONArray();
        for(long id:order)ids.put(id);
        org.json.JSONObject change=LocalInterface.object("op","save","title",name,"looping",false,"ids",ids);
        if(list>0)change.put("id",list);
        long request=++queueRequest;
        js("window.OpenPlayer.postMessage(JSON.stringify({action:'editPlaylist',value:"+request+",change:"+change+"}))");
        waitFor("playlist result","window.queueTest.result?.request==="+request);
        assertEquals("true",js("!window.queueTest.result.error"));
        long selected=Long.parseLong(js("window.queueTest.result.selected"));
        assertTrue(selected>0);
        if(list>0)assertEquals(list,selected);
        org.json.JSONObject persisted=Catalog.read().playlist(selected,order[0]);
        assertNotNull(persisted);
        assertEquals(name,persisted.getString("title"));
        assertEquals(ids.toString(),persisted.getJSONArray("ids").toString());
        return selected;
    }

    private long sleepDeadline(){
        long[] deadline={-1};
        harness.runOnMainSync(()->deadline[0]=host.sleepDeadline);
        return deadline[0];
    }

    private void mediaKey(int key){
        harness.runOnMainSync(()->{
            assertTrue(host.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN,key)));
            assertTrue(host.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_UP,key)));
        });
    }

    // Run on a clean test installation with an offline synthetic clip in the
    // target's cache. Exercise the real decoder, library refresh and WebView.
    @Test public void missingPosterReplacedAfterRefresh() throws Exception {
        assumeTrue("1".equals(InstrumentationRegistry.getArguments().getString("isolated")));
        java.io.File fixture=new java.io.File(host.getCacheDir(),"op-poster-fixture.mp4");
        assumeTrue(fixture.isFile()&&fixture.length()>0&&host.library.rows.isEmpty());
        assumeTrue(!Options.enabled(host,"online",false));
        waitFor("empty Home","document.querySelector('.empty-library')");
        java.io.File source=java.io.File.createTempFile("PosterSample",".mp4",host.getCacheDir());
        android.net.Uri uri=android.net.Uri.fromFile(source);
        long id=0;
        try {
            id=Catalog.add(new org.json.JSONArray().put(LocalInterface.object("location",uri.toString(),
                    "name","Studio Sample 2026.mp4"))).getLong(0);
            Catalog.progress(id,0,3000,false);
            Catalog.Library snapshot=Catalog.read();
            harness.runOnMainSync(()->{host.cancelPreview();host.library=snapshot;host.frontend.library();});
            js("Array.prototype.find.call(document.querySelectorAll('.top-tabs button'),function(b){return b.textContent==='Movies'}).click()");
            String card=".grid [data-poster=\""+id+"\"]";
            waitFor("missing artwork","document.querySelector('"+card+" .art[hidden]')");
            waitFor("visible fallback logo","document.querySelector('"+card+" .poster-fallback svg.cover-mark').getBoundingClientRect().width>10"
                    +"&&document.querySelector('"+card+" .poster-fallback').offsetWidth>0");
            js("window.proofCard=document.querySelector('"+card+"')");
            assertEquals("true",js("window.proofCard.offsetHeight>100 && window.proofCard.querySelector('.cover-mark').getBoundingClientRect().height>10"));
            proofStage("missing");
            try(java.io.InputStream in=new java.io.FileInputStream(fixture);
                java.io.OutputStream out=new java.io.FileOutputStream(source)){
                byte[] bytes=new byte[16384];int n;
                while((n=in.read(bytes))!=-1)out.write(bytes,0,n);
            }
            harness.runOnMainSync(host::refreshLibrary);
            waitFor("new cover","document.querySelector('"+card+" .art.loaded:not([hidden])')");
            assertEquals("true",js("window.proofCard===document.querySelector('"+card+"')"));
            assertEquals("0",js("document.querySelector('"+card+" .poster-fallback').offsetWidth"));
            proofStage("loaded");
            assertFalse(Options.enabled(host,"online",false));
        } finally {
            Catalog.Video test=id>0?Catalog.read().find(id):null;
            if(test!=null&&test.uri.equals(uri))Catalog.remove(test);
            assertTrue(source.delete());
        }
    }
    @Test public void missingArtworkShowsOtherTitles() throws Exception {
        assumeTrue("1".equals(InstrumentationRegistry.getArguments().getString("isolated")));
        assumeTrue(Catalog.read().videos.isEmpty() && !Options.enabled(host,"online",false));
        Catalog.Library sample=OtherTitles.library();
        android.content.SharedPreferences prefs=Options.store(host);
        Boolean previous=prefs.contains("previews")?prefs.getBoolean("previews",false):null;
        try {
            harness.runOnMainSync(()->{
                prefs.edit().putBoolean("previews",false).apply();
                host.frontend.settingsChanged();
                host.library=sample;
                host.frontend.library();
            });
            click(".hero-name[aria-label=\"Details for Detour\"], [data-poster=\"8101\"] .poster-face");
            waitFor("other library titles","document.querySelectorAll('.detail-library .poster-face').length===3");
            assertEquals("\"Movies|Series\"",js("Array.from(document.querySelectorAll('.detail-library h2')).map(function(x){return x.textContent}).join('|')"));
            assertEquals("\"The Rain|Night Train|Last Tide\"",js("Array.from(document.querySelectorAll('.detail-library .poster-face')).map(function(x){return x.getAttribute('aria-label')}).join('|')"));
            waitFor("Recommend follows the control row","(function(){var h=document.querySelector('.detail-library h2').getBoundingClientRect(),"+
                    "r=document.querySelector('.recommend-auto>h2').getBoundingClientRect(),"+
                    "f=document.querySelector('.detail-library .poster-face').getBoundingClientRect(),"+
                    "p=document.querySelector('.detail .inline-languages').getBoundingClientRect(),s=document.querySelector('.detail');"+
                    "return !s.scrollTop&&r.top>=p.bottom-1&&r.top-p.bottom<48&&r.top<innerHeight&&Math.abs(h.left-f.left)<2&&"+
                    "h.top>=r.bottom&&f.top>=h.bottom&&f.width>120&&document.querySelectorAll('.detail-library .poster-actions button').length===6})()");
            proofStage("title-first");
            if (!Options.television(host)&&host.getResources().getConfiguration().smallestScreenWidthDp>=600) {
                waitFor("tablet Play aligned with Audio","(function(){var rect=function(s){return document.querySelector('.detail '+s).getBoundingClientRect()},"+
                        "play=rect('[data-detail-play]'),audio=rect('.inline-languages button:first-child'),subs=rect('.inline-languages button:last-child');"+
                        "return Math.abs(play.left-audio.left)<1.1&&play.bottom<audio.top&&audio.right<subs.left&&"+
                        "Math.abs(audio.top-subs.top)<1.1&&Math.abs(audio.height-subs.height)<1.1&&subs.right<=innerWidth})()");
            }else if ("1".equals(InstrumentationRegistry.getArguments().getString("rotatePhone"))) {
                waitFor("Compact Play aligned with Audio","(function(){var box=function(s){return document.querySelector('.detail '+s).getBoundingClientRect()},"+
                        "play=box('[data-detail-play]'),audio=box('.inline-languages button:first-child'),subs=box('.inline-languages button:last-child'),"+
                        "like=box('.reaction-like'),unlike=box('.reaction-dislike'),share=box('.title-share');return Math.abs(play.left-audio.left)<1.1&&"+
                        "play.width>=96&&play.width<=118&&like.left>play.right&&unlike.left>like.right&&share.left>unlike.right&&"+
                        "Math.abs(share.right-subs.right)<1.1&&play.height>=44&&audio.height<=68})()");
                checkLandscapeShare();
            }
            js("var sheet=document.querySelector('.detail');sheet.scrollTop=sheet.clientHeight/4");
            waitFor("Movies after short scroll","document.querySelector('.detail-library .poster-face').getBoundingClientRect().top<innerHeight-24");
            proofStage("title-scroll");
            js("var sheet=document.querySelector('.detail');sheet.scrollTop=sheet.scrollHeight");
            waitFor("series visible after scroll","document.querySelector('.detail-library [data-rail=Series] .poster-face').getBoundingClientRect().bottom<=innerHeight+1");
            waitFor("toolbar clears Play after scroll","innerWidth>innerHeight||document.querySelector('.detail-actions').getBoundingClientRect().top>="+
                    "document.querySelector('.detail-head').getBoundingClientRect().bottom+4");
            proofStage("other-titles");
            click(".detail-library [data-poster=\"8103\"] .poster-actions button:first-child");
            waitFor("series replaces film","document.querySelectorAll('.detail .episode').length===2&&"+
                    "!document.querySelector('.detail-library [data-rail=Series]')&&document.querySelector('.detail').scrollTop===0");
            harness.runOnMainSync(()->assertNull(host.player));
        } finally {
            harness.runOnMainSync(()->{
                android.content.SharedPreferences.Editor edit=prefs.edit();
                if(previous==null)edit.remove("previews");else edit.putBoolean("previews",previous);
                edit.apply();
            });
        }
    }

    // Opt in on a rotation-capable phone so a TV or fixed-orientation test lab
    // can still exercise the rest of the offline title checks.
    private void checkLandscapeShare() throws Exception {
        assertFalse(Options.television(host));
        int original=host.getRequestedOrientation();
        try {
            for(boolean reverse:new boolean[]{false,true}) {
                int orientation=reverse ? android.content.pm.ActivityInfo.SCREEN_ORIENTATION_REVERSE_LANDSCAPE
                        : android.content.pm.ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE;
                harness.runOnMainSync(()->host.setRequestedOrientation(orientation));
                waitFor("landscape toolbar","innerWidth>innerHeight && document.querySelector('.detail-nav [aria-label=Share]')");
                if(!reverse)click(".detail-nav [aria-label=Share]");
                waitFor("phone rotation","Math.abs(window.orientation)==90 && (window.orientation<0)=="+reverse);
                int[] safe=new int[2];
                harness.runOnMainSync(()->{
                    if(android.os.Build.VERSION.SDK_INT>=28){
                        android.view.WindowInsets insets=host.frontend.view.getRootWindowInsets();
                        android.view.DisplayCutout cutout=insets==null?null:insets.getDisplayCutout();
                        if(cutout!=null){
                            safe[0]=cutout.getSafeInsetLeft();
                            safe[1]=cutout.getSafeInsetRight();
                        }
                    }
                });
                String bounds="(function(){var p=document.querySelector('.panel[aria-label=Share]');if(!p)return false;"+
                        "var icon=document.querySelector('.detail-nav [aria-label=Share]').getBoundingClientRect(),r=p.getBoundingClientRect();"+
                        "return [icon.left,icon.right,r.left,r.right,innerWidth,devicePixelRatio]})()";
                waitFor("open Share on the safe side of the toolbar (cutout "+safe[0]+","+safe[1]+", initial "+js(bounds)+")", "(function(b){return b && "+
                        "b[0]*b[5]>="+safe[0]+"-1 && (b[4]-b[3])*b[5]>="+safe[1]+"-1 && "+
                        "Math.abs(b[2]-b[1]-Math.max(8,(b[1]-b[0])*.28))<2 && "+
                        "document.querySelectorAll('.share-menu .title-options button').length===2})("+bounds+")");
                android.util.Log.i("OPChecks","rotation safe="+safe[0]+","+safe[1]+" bounds="+js(bounds));
                proofStage(reverse?"turn-right":"turn-left");
            }
            click("[aria-label=\"Close Share\"]");
        } finally {
            harness.runOnMainSync(()->host.setRequestedOrientation(original));
        }
        waitFor("portrait title restored","innerHeight>innerWidth && !document.querySelector('.share-menu')");
    }

    private void proofStage(String stage){
        if(!"1".equals(InstrumentationRegistry.getArguments().getString("capture")))return;
        SystemClock.sleep(900);
        android.util.Log.i("OPChecks","poster "+stage);
        SystemClock.sleep(2500);
    }

    @Test public void nativeSurfaceUsesAspectAndZoomWhilePlaying() throws Exception {
        assumeTrue("1".equals(InstrumentationRegistry.getArguments().getString("isolated")));
        java.io.File fixture=new java.io.File(host.getCacheDir(),"op-playback-fixture.mp4");
        assumeTrue(fixture.isFile()&&fixture.length()>0&&host.library.rows.isEmpty());
        assumeTrue(!Options.enabled(host,"online",false));
        android.content.SharedPreferences prefs=Options.store(host);
        android.content.SharedPreferences.Editor restore=prefs.edit();
        for(String key:new String[]{"aspect","zoom","fit"}){
            if(prefs.contains(key))restore.putInt(key,prefs.getInt(key,0));
            else restore.remove(key);
        }
        android.net.Uri uri=android.net.Uri.fromFile(fixture);
        long id=0;
        try {
            prefs.edit().putInt("aspect",2).putInt("zoom",2).putInt("fit",0).apply();
            id=Catalog.add(new org.json.JSONArray().put(LocalInterface.object("location",uri.toString(),
                    "name","Studio Sample 2026.mp4"))).getLong(0);
            Catalog.Library snapshot=Catalog.read();
            harness.runOnMainSync(()->{host.cancelPreview();host.library=snapshot;host.frontend.library();});
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'restart',id:"+id+"}))");
            waitFor("playing fixture","document.querySelector('[aria-label=Seek]') && Number(document.querySelector('[aria-label=Seek]').value)>300");
            waitFor("landscape playback", "innerWidth>innerHeight && document.querySelector('.transport-end')");
            String bounds=js("['.transport header','.transport-end'].map(function(selector){"
                    +"var e=document.querySelector(selector),r=e.getBoundingClientRect();"
                    +"return [innerWidth,r.left,r.width,innerWidth-r.right]})");
            android.util.Log.i("OPChecks","control bounds "+bounds);
            org.json.JSONArray bars=new org.json.JSONArray(bounds);
            for(int n=0;n<bars.length();n++){
                org.json.JSONArray bar=bars.getJSONArray(n);
                assertTrue("Control width "+bounds,bar.getDouble(2)>=bar.getDouble(0)*.80-1);
                assertEquals("Control side margins "+bounds,bar.getDouble(1),bar.getDouble(3),1);
            }
            AtomicReference<String> measurement=new AtomicReference<>();
            harness.runOnMainSync(()->{
                assertNotNull(host.player);
                android.view.View content=host.player.findViewById(androidx.media3.ui.R.id.exo_content_frame);
                assertNotNull(content);
                assertTrue(content.getHeight()>0);
                assertEquals(4f/3f,(float)content.getWidth()/content.getHeight(),.025f);
                android.view.ViewParent parent=content.getParent();
                while(parent!=null&&!(parent instanceof VideoSurface))parent=parent.getParent();
                assertTrue(parent instanceof VideoSurface);
                VideoSurface surface=(VideoSurface)parent;
                assertEquals(1.25f,surface.getVideoSurfaceView().getScaleX(),.001f);
                assertEquals(1.25f,surface.getVideoSurfaceView().getScaleY(),.001f);
                androidx.media3.exoplayer.ExoPlayer player=(androidx.media3.exoplayer.ExoPlayer)surface.getPlayer();
                assertNotNull(player);
                assertTrue(player.isPlaying());
                assertTrue(player.getVideoDecoderCounters().renderedOutputBufferCount>0);
                measurement.set(content.getWidth()+"x"+content.getHeight()+" zoom 1.25 frames "+player.getVideoDecoderCounters().renderedOutputBufferCount);
            });
            android.util.Log.i("OPChecks","native playback "+measurement.get());
        } finally {
            harness.runOnMainSync(()->{if(host.player!=null)host.closePlayer();});
            restore.apply();
            Catalog.Video test=id>0?Catalog.read().find(id):null;
            if(test!=null&&test.uri.equals(uri))Catalog.remove(test);
        }
    }

    @Test public void removeExplicitMatchWithoutOnlineConsent() throws Exception {
        // Only a disposable catalogue entry. Never enable external requests
        // on a device just to exercise the title correction interface.
        assumeTrue(!Options.enabled(host,"online",false));
        java.io.File source=java.io.File.createTempFile("TitleFixture",".mp4",host.getCacheDir());
        android.net.Uri uri=android.net.Uri.fromFile(source);
        long id=0;
        try {
            id=Catalog.add(new org.json.JSONArray().put(LocalInterface.object("location",uri.toString(),
                    "name","Title Fixture 2024.mp4"))).getLong(0);
            Catalog.progress(id,14500,300000,false);
            Catalog.setMetadataId(id,"tt1234567");
            Catalog.Library snapshot=Catalog.read();
            assertEquals("tt1234567",snapshot.find(id).metadataId);
            harness.runOnMainSync(()->{host.cancelPreview();host.library=snapshot;host.frontend.library();});
            click("[data-poster=\""+id+"\"] .poster-face");
            click("[aria-label=\"More options\"]");
            waitFor("correction action","[...document.querySelectorAll('.choice')].some(b=>b.innerText==='Fix title match')");
            js("[...document.querySelectorAll('.choice')].find(b=>b.innerText==='Fix title match').click()");
            waitFor("only reset is available","document.querySelector('.match-title .choice') && !document.querySelector('#match-id')");
            click(".match-title .choice");
            CountDownLatch idle=new CountDownLatch(1);
            host.work(idle::countDown);
            assertTrue(idle.await(8,TimeUnit.SECONDS));
            waitFor("close correction","!document.querySelector('.match-title')");
            click("[aria-label=\"More options\"]");
            // The correction entry remains available offline to explain opt-in.
            // Only the reset action should disappear after removing an explicit ID.
            waitFor("refreshed menu","[...document.querySelectorAll('.choice')].some(b=>b.innerText==='Fix title match')");
            js("[...document.querySelectorAll('.choice')].find(b=>b.innerText==='Fix title match').click()");
            waitFor("offline match without override","document.querySelector('.match-title') && !document.querySelector('.match-title .choice,#match-id')");
            Catalog.Video item=Catalog.read().find(id);
            assertNull(item.metadataId);
            assertEquals(14500,item.position);
            assertEquals("Title Fixture 2024",item.title);
            assertFalse(Options.enabled(host,"online",false));
            harness.runOnMainSync(()->assertNull(host.player));
        } finally {
            Catalog.Video test=id>0?Catalog.read().find(id):null;
            if(test!=null&&test.uri.equals(uri))Catalog.remove(test);
            assertTrue(source.delete());
        }
    }

    @Test public void nativePosterAndGenreSurviveCatalogReadsAndRespectCorrections() throws Exception {
        java.io.File source=java.io.File.createTempFile("Shelf",".mp4",host.getCacheDir());
        android.net.Uri uri=android.net.Uri.fromFile(source);
        long id=0;
        try {
            id=Catalog.add(new org.json.JSONArray().put(LocalInterface.object("location",uri.toString(),
                    "name","Shelf Fixture 2025.mp4"))).getLong(0);
            Catalog.setMetadataId(id,"tt1012345");
            Catalog.saveShelf(id,"tt1012345","Drama, Adventure","2025","2025-06-11",true);
            java.io.ByteArrayOutputStream bytes=new java.io.ByteArrayOutputStream();
            android.graphics.Bitmap image=android.graphics.Bitmap.createBitmap(2,2,android.graphics.Bitmap.Config.ARGB_8888);
            image.eraseColor(android.graphics.Color.BLUE);
            assertTrue(image.compress(android.graphics.Bitmap.CompressFormat.PNG,100,bytes));
            image.recycle();
            Catalog.saveShelfImage(id,"tt1012345","poster",bytes.toByteArray());
            Catalog.saveShelf(id,"tt1012345","","","",false);
            org.json.JSONArray list=new org.json.JSONObject(Catalog.read().publicJson).getJSONArray("matches");
            org.json.JSONObject saved=null;
            for(int i=0;i<list.length();i++)if(list.getJSONObject(i).getLong("id")==id)saved=list.getJSONObject(i);
            assertNotNull(saved);
            assertTrue(saved.getBoolean("poster"));
            assertEquals("Drama, Adventure",saved.getString("genres"));
            assertArrayEquals(bytes.toByteArray(),Catalog.shelfImage(id,"poster"));
            assertNull(Catalog.shelfImage(id,"face-0"));
            Catalog.setMetadataId(id,"tt1012346");
            assertNull(Catalog.shelfImage(id,"poster"));
            Catalog.saveShelf(id,"tt1012345","Stale","","",false);
            assertNull(Catalog.shelfImage(id,"poster"));
        } finally {
            Catalog.Video test=id>0?Catalog.read().find(id):null;
            if(test!=null&&test.uri.equals(uri))Catalog.remove(test);
            assertTrue(source.delete());
        }
    }

    @Test public void localAudioUsesTheMusicShelfAndSoundDecoder() throws Exception {
        java.io.File source=java.io.File.createTempFile("Spoken",".wav",host.getCacheDir());
        android.net.Uri uri=android.net.Uri.fromFile(source);
        Catalog.Video audio=null;
        try {
            // 30 seconds of silence, 8 kHz, mono. No device files or permissions required.
            int size=30*8000*2;
            java.nio.ByteBuffer pcm=java.nio.ByteBuffer.allocate(44+size).order(java.nio.ByteOrder.LITTLE_ENDIAN);
            pcm.putInt(0x46464952).putInt(36+size).putInt(0x45564157).putInt(0x20746d66)
                    .putInt(16).putShort((short)1).putShort((short)1).putInt(8000).putInt(16000)
                    .putShort((short)2).putShort((short)16).putInt(0x61746164).putInt(size);
            try(java.io.FileOutputStream out=new java.io.FileOutputStream(source)){out.write(pcm.array());}
            long id=Catalog.add(new org.json.JSONArray().put(LocalInterface.object("location",uri.toString(),
                    "name","Spoken Word.wav"))).getLong(0);
            Catalog.Library snapshot=Catalog.read();
            audio=snapshot.find(id);
            assertNotNull(audio);
            assertTrue(audio.audioOnly);
            harness.runOnMainSync(()->{host.cancelPreview();host.library=snapshot;host.frontend.library();});
            waitFor("audio shelf","document.querySelector('[data-rail=Audio] [data-poster=\""+id+"\"]')");
            click("[data-rail=Audio] [data-poster=\""+id+"\"] .poster-face");
            click("[data-detail-play]");
            waitFor("listening","document.querySelector('.listening h1')&&document.querySelector('.listening h1').textContent==='Spoken Word'"+
                    "&&document.querySelector('[aria-label=\"Pause\"]')&&document.querySelector('[aria-label=\"Close audio\"]')");
            assertEquals("false",js("!!document.querySelector('.player [aria-label=\"Picture-in-picture\"],.player [aria-label=\"Subtitles\"]')"));
            waitFor("audio clock","Number(document.querySelector('.player [aria-label=\"Seek\"]').value)>250");
            harness.runOnMainSync(()->{
                assertNotNull(host.player);
                assertEquals(id,host.player.item.id);
                assertFalse(host.hasPlaybackForPip());
                androidx.media3.ui.PlayerView surface=(androidx.media3.ui.PlayerView)host.player.getChildAt(0);
                androidx.media3.exoplayer.ExoPlayer decoder=(androidx.media3.exoplayer.ExoPlayer)surface.getPlayer();
                assertNotNull(decoder);
                assertTrue(decoder.isPlaying());
                assertNull(decoder.getVideoFormat());
                assertNotNull(decoder.getAudioFormat());
                assertEquals(8000,decoder.getAudioFormat().sampleRate);
                assertEquals(30000,decoder.getDuration(),5);
            });
            click(".quality-toggle");
            waitFor("visual choices","document.querySelectorAll('.visual-picker [data-look]').length===4");
            waitFor("four balanced visual buttons in one row",
                    "(function(){var b=document.querySelectorAll('.visual-picker button'),a=b[0].getBoundingClientRect();"+
                    "for(var i=1;i<4;i++){var r=b[i].getBoundingClientRect();"+
                    "if(Math.abs(r.top-a.top)>1||Math.abs(r.width-a.width)>2||r.left<b[i-1].getBoundingClientRect().right||r.right>innerWidth+1)return false}"+
                    "return a.width>30 && a.left>=0})()");
            for(String mode:new String[]{"Silk","Orbit","Still","Bloom"}){
                click(".visual-picker [data-look="+mode+"]");
                waitFor("audio visual "+mode,"document.querySelector('.listening[data-visual="+mode+"] canvas')"+
                        "&&document.querySelector('.visual-picker [data-look="+mode+"][aria-pressed=true]')");
            }
            click("[aria-label=\"Close Audio quality\"]");
            waitFor("dismiss audio preferences","!document.querySelector('.audio-quality')");
            click("[aria-label=\"Close audio\"]");
            waitFor("audio closed","!document.querySelector('.listening')&&document.querySelector('.app:not([inert]) .detail')");
        } finally {
            harness.runOnMainSync(host::closePlayer);
            CountDownLatch flushed=new CountDownLatch(1);
            host.work(flushed::countDown);
            assertTrue(flushed.await(12,TimeUnit.SECONDS));
            if(audio!=null&&audio.uri.equals(uri))Catalog.remove(audio);
            assertTrue(source.delete());
        }
    }

    @Test public void customPlaylistAndSleepDeadlineFollowTheRealPlayer() throws Exception {
        assumeTrue("OPTests".equals(InstrumentationRegistry.getArguments().getString("fixture")));
        waitFor("test library","document.body.textContent.includes('Coast')");
        Catalog.Video coast=null;
        for(Catalog.Video v:host.library.videos)
            if(v.name.equals("Coast.S01E01.mp4")&&v.uri.toString().contains("OPTests"))coast=v;
        assertNotNull(coast);
        // Three short app-private copies work even where Android denies hard links.
        // Keep the imported series and its real watch history intact.
        String name="Queue"+java.util.UUID.randomUUID().toString().replace("-","");
        java.io.File directory=new java.io.File(host.getCacheDir(),name);
        java.io.File[] files=new java.io.File[3];
        org.json.JSONArray imported=null;
        android.content.SharedPreferences prefs=Options.store(host);
        android.content.SharedPreferences.Editor restore=prefs.edit();
        java.util.Map<String,?> before=prefs.getAll();
        for(String key:new String[]{"autonext","resume","previews","online","sleep","repeat","rate"}){
            Object value=before.get(key);
            if(value instanceof Boolean)restore.putBoolean(key,(Boolean)value);
            else if(value instanceof Integer)restore.putInt(key,(Integer)value);
            else restore.remove(key);
        }
        assertTrue(directory.mkdir());
        try {
            prefs.edit().putBoolean("autonext",true).putBoolean("resume",true).putBoolean("previews",false)
                    .putBoolean("online",false).putInt("sleep",0).putInt("repeat",0).putInt("rate",2).apply();
            org.json.JSONArray sources=new org.json.JSONArray();
            for(int i=0;i<3;i++){
                files[i]=new java.io.File(directory,name+".S01E0"+(i+1)+".mp4");
                try(java.io.InputStream in=host.getContentResolver().openInputStream(coast.uri);
                    java.io.OutputStream out=new java.io.FileOutputStream(files[i])){
                    assertNotNull(in);
                    byte[] buffer=new byte[65536];
                    for(int n;(n=in.read(buffer))!=-1;)out.write(buffer,0,n);
                }
                sources.put(LocalInterface.object("location",android.net.Uri.fromFile(files[i]).toString(),"name",files[i].getName()));
            }
            imported=Catalog.add(sources);
            long first=imported.getLong(0),second=imported.getLong(1),third=imported.getLong(2);
            Catalog.progress(third,18000,70000,false);
            Catalog.Library snapshot=Catalog.read();
            assertEquals(18000,snapshot.find(third).position);
            assertEquals(second,snapshot.next(first).id);
            assertEquals(third,snapshot.next(second).id);
            harness.runOnMainSync(()->{host.cancelPreview();host.library=snapshot;host.frontend.library();});
            // Observe the real bridge responses while passing every event through to React.
            js("(()=>{const prior=window.playerEvent,q=window.queueTest={started:{}};"+
                    "q.restore=()=>{window.playerEvent=prior;delete window.queueTest};"+
                    "window.playerEvent=e=>{if(e.listResult)q.result=e.listResult;"+
                    "if('video'in e){const v=q.video=e.video;if(v?.state==='playing'&&v.time>0&&!(v.id in q.started))q.started[v.id]=v.time}"+
                    "prior(e)}})()");
            String v="window.queueTest.video",playing=v+"?.state==='playing'&&"+v+".id===";
            long list=saveQueue(name,-1,first,second);
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'playList',origin:0,id:"+first+",list:"+list+"}))");
            waitFor("custom list playback",playing+first+"&&"+v+".listId==="+list+"&&"+v+".duration>20000");
            saveQueue(name,list,first,second,third);
            saveQueue(name,list,first,third,second);
            saveQueue(name,list,first,third);
            saveQueue(name,list,first,third,second);
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'sleep',id:"+first+",value:3}))");
            waitFor("active sleep timer",v+".sleepSeconds>0&&"+v+".sleepSeconds<=180");
            long deadline=sleepDeadline();
            assertTrue(deadline>SystemClock.elapsedRealtime()+120000);
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'seek',value:"+v+".duration-2400}))");
            waitFor("automatic advance to third episode",playing+third+"&&"+v+".listId==="+list+
                    "&&window.queueTest.started["+third+"]>0");
            assertEquals("true",js("window.queueTest.started["+third+"]<4500"));
            assertTrue(Catalog.read().find(first).finished);
            assertEquals(deadline,sleepDeadline());
            android.os.Bundle saved=new android.os.Bundle();
            harness.runOnMainSync(()->{
                assertTrue(host.hasPlaybackForPip());
                harness.callActivityOnSaveInstanceState(host,saved);
            });
            assertEquals(third,saved.getLong("watch"));
            assertEquals(list,saved.getLong("watchList",-1));

            // The list edit acknowledgement also fences asynchronous commands from the old episode.
            js("[{action:'nextEpisode',id:"+first+"},{action:'stopList',id:"+first+"},"+
                    "{action:'sleep',id:"+first+",value:0},{action:'playList',origin:"+first+",id:"+second+",list:"+list+"}]"+
                    ".forEach(m=>window.OpenPlayer.postMessage(JSON.stringify(m)))");
            saveQueue(name,list,first,third,second);
            assertEquals("true",js(v+".id==="+third+"&&"+v+".listId==="+list));
            assertEquals(deadline,sleepDeadline());
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'sleep',id:"+third+",value:0}))");
            waitFor("cancelled sleep timer",v+".sleepSeconds===0");
            assertEquals(0,sleepDeadline());
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'sleep',id:"+third+",value:1}))");
            waitFor("rearmed sleep timer",v+".sleepSeconds>0");
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'stop'}))");
            waitFor("closed queue",v+"===null&&document.querySelector('.app:not([inert]) .navbar')");
            assertEquals(0,sleepDeadline());
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'play',id:"+first+"}))");
            waitFor("ordinary playback",playing+first+"&&"+v+".listId==null");
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'nextEpisode',id:"+first+"}))");
            waitFor("regular series order",playing+second+"&&"+v+".listId==null");
            assertEquals(0,sleepDeadline());
            // On the first item Previous restarts even after the decoder has reached EOF.
            prefs.edit().putBoolean("autonext",false).apply();
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'playList',origin:"+second+",id:"+first+",list:"+list+"}))");
            waitFor("manual playlist",playing+first+"&&"+v+".listId==="+list+"&&"+v+".duration>20000");
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'seek',value:"+v+".duration-1200}))");
            // This queue skips E2. Only a consecutive episode gets the Next Episode button.
            waitFor("manual advance screen",v+".state==='ended'&&document.querySelector('.postplay-actions')&&"+
                    "document.querySelector('.postplay-actions').innerText.includes('Replay episode')&&!document.querySelector('.postplay [data-next]')");
            mediaKey(KeyEvent.KEYCODE_MEDIA_PREVIOUS);
            waitFor("first list item replay",playing+first+"&&"+v+".listId==="+list+"&&"+v+".time<4500");
            // Hold the catalog read until the old decoder reaches EOF. The requested
            // second episode must win over automatic advance to the third episode.
            prefs.edit().putBoolean("autonext",true).apply();
            CountDownLatch allowOpen=new CountDownLatch(1);
            host.work(()->allowOpen.await(30,TimeUnit.SECONDS));
            try {
                js("[{action:'playList',origin:"+first+",id:"+second+",list:"+list+"},"+
                        "{action:'seek',value:"+v+".duration-2000}]"+
                        ".forEach(m=>window.OpenPlayer.postMessage(JSON.stringify(m)))");
                waitFor("old episode completed during handoff",v+".state==='ended'&&"+v+".id==="+first);
                harness.runOnMainSync(()->assertTrue(host.changingVideo()));
            } finally {allowOpen.countDown();}
            waitFor("explicit selection after handoff",playing+second+"&&"+v+".listId==="+list);
            mediaKey(KeyEvent.KEYCODE_MEDIA_PREVIOUS);
            waitFor("previous in list order",playing+third+"&&"+v+".listId==="+list);
            mediaKey(KeyEvent.KEYCODE_MEDIA_NEXT);
            waitFor("next in list order",playing+second+"&&"+v+".listId==="+list);
            js("window.queueTest.restore()");
        } finally {
            try {
                harness.runOnMainSync(host::closePlayer);
                CountDownLatch flushed=new CountDownLatch(1);
                host.work(flushed::countDown);
                assertTrue("pending playback writes",flushed.await(12,TimeUnit.SECONDS));
                Catalog.Library db=Catalog.read();
                for(int i=0;i<db.playlists.length();i++){
                    org.json.JSONObject list=db.playlists.getJSONObject(i);
                    if(name.equals(list.optString("title")))
                        Catalog.editPlaylist(LocalInterface.object("op","delete","id",list.getLong("id")));
                }
                if(imported!=null)for(int i=0;i<imported.length();i++){
                    Catalog.Video row=db.find(imported.getLong(i));
                    if(row!=null&&row.uri.equals(android.net.Uri.fromFile(files[i])))Catalog.remove(row);
                }
            } finally {
                restore.apply();
                for(java.io.File file:files)if(file!=null&&file.exists())assertTrue(file.delete());
                assertTrue(directory.delete());
            }
        }
    }

    @Test public void nativePlaybackCommands() throws Exception {
        assumeTrue("OPTests".equals(InstrumentationRegistry.getArguments().getString("fixture")));
        waitFor("fixture","document.body.textContent.includes('Coast')");
        long id=0;
        for(Catalog.Video item:host.library.videos)if(item.name.equals("Coast.S01E01.mp4")&&item.uri.toString().contains("OPTests"))id=item.id;
        assertTrue("Test fixture missing",id>0);
        js("window.OpenPlayer.postMessage(JSON.stringify({action:'restart',id:"+id+"}))");
        waitFor("playing","document.querySelector('.center-play[aria-label=\"Pause\"]')");
        click(".center-play");
        waitFor("paused","document.querySelector('.center-play[aria-label=\"Play\"]')");
        click("[aria-label=\"Forward 10 seconds\"]");
        waitFor("seek","Number(document.querySelector('[aria-label=\"Seek\"]').value)>=9900");
        CountDownLatch copied=new CountDownLatch(1);
        AtomicReference<android.graphics.Bitmap> snapshot=new AtomicReference<>();
        harness.runOnMainSync(()->host.player.copyFrame(frame->{snapshot.set(frame);copied.countDown();}));
        assertTrue("Frame copy timed out",copied.await(5,TimeUnit.SECONDS));
        assertNotNull("No pixels returned from SurfaceView",snapshot.get());
        assertTrue(snapshot.get().getWidth()>=320 &&snapshot.get().getHeight()>100);
        snapshot.get().recycle();
        click("[aria-label=\"Mute\"]");
        waitFor("muted","document.querySelector('[aria-label=\"Unmute\"]')");
        click("[aria-label=\"Unmute\"]");
        click("[aria-label=\"Audio & Subtitles\"]");
        waitFor("both track columns","['audio','subtitles'].every(k=>document.querySelector('[data-kind='+k+']')?.offsetWidth>0)");
        click("[data-kind=audio] .track-settings");
        click(".sync button:last-child");
        waitFor("audio correction","document.querySelector('.sync b').textContent.includes('+50 ms')");
        click(".sync button:nth-child(2)");
        waitFor("audio reset","!document.querySelector('.sync b').textContent.includes('+50 ms')");
        click("[aria-label=\"Close Audio\"]");
        click("[aria-label=\"Audio & Subtitles\"]");
        waitFor("subtitle languages","['Tamil','Sinhala','Hindi'].every(t=>document.querySelector('.language-popup').textContent.includes(t))");
        waitFor("subtitle tracks","document.querySelectorAll('[data-kind=subtitles] .language-choice').length>=3");
        click("[data-kind=subtitles] .track-settings");
        click(".sync button:first-child");
        waitFor("caption correction","document.querySelector('.sync b').textContent.includes('-50 ms')");
        click("[aria-label=\"Close Subtitles\"]");
        final PlayerScreen beforeMoments=host.player;
        click("[aria-label=\"Moments\"]");
        waitFor("room sharing","document.querySelector('.share-moment button')");
        assertEquals("true",js("document.querySelectorAll('.panel-content button').length===1"
                +"&&document.querySelector('.share-moment button').textContent.trim()==='Share with room'"));
        click("[aria-label=\"Close Moments\"]");
        waitFor("dismiss moments","!document.querySelector('.share-moment')");
        harness.runOnMainSync(()->{
            assertSame(beforeMoments,host.player);
            assertFalse(host.session.busy());
        });
        click("[aria-label=\"Close video\"]");
        waitFor("back to library","document.querySelector('.app:not([inert]) .navbar')");
    }
    @Test public void landscapePlaybackRestoresTheLibrary() throws Exception {
        assumeTrue(!Options.television(host));
        assumeTrue("OPTests".equals(InstrumentationRegistry.getArguments().getString("fixture")));
        waitFor("library","document.querySelector('.app:not([inert]) .navbar')");
        long id=0;
        for(Catalog.Video item:host.library.videos)
            if(item.name.equals("Coast.S01E01.mp4")&&item.uri.toString().contains("OPTests"))id=item.id;
        assertTrue("Test fixture missing",id>0);
        int prior=host.getRequestedOrientation();
        boolean tall="true".equals(js("innerHeight>innerWidth"));
        android.content.SharedPreferences prefs=Options.store(host);
        boolean saved=prefs.contains("orientation");
        int initial=prefs.getInt("orientation",0);
        boolean hadStatistics=prefs.contains("statistics");
        boolean statistics=prefs.getBoolean("statistics",false);
        try {
            // Old installations could persist portrait playback and a stats badge.
            prefs.edit().putInt("orientation",2).putBoolean("statistics",true).apply();
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'restart',id:"+id+"}))");
            waitFor("wide player","innerWidth>innerHeight && document.querySelector('.center-play[aria-label=\"Pause\"]')");
            assertEquals("false",js("!!document.querySelector('[aria-label=\"Rotate video\"],.live-stat')"));
            assertEquals("false",js("document.querySelector('.player').innerText.includes(' dropped')"));
            harness.runOnMainSync(()->{
                assertEquals(android.content.pm.ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE,host.getRequestedOrientation());
                assertTrue(host.player.getWidth()>host.player.getHeight());
                assertEquals(host.player.getWidth(),host.frontend.view.getWidth());
                assertEquals(host.player.getHeight(),host.frontend.view.getHeight());
            });
            // Reopening from inside the player must keep the original state.
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'play',id:"+id+"}))");
            waitFor("reopened player","innerWidth>innerHeight && document.querySelector('.center-play[aria-label=\"Pause\"]')");
            click("[aria-label=\"Close video\"]");
            waitFor("restored library","document.querySelector('.app:not([inert]) .navbar') && (innerHeight>innerWidth)==="+tall);
            assertEquals(prior,host.getRequestedOrientation());
            assertEquals(405,MainActivity.playbackHeight(720,1600));
            assertEquals(-1,MainActivity.playbackHeight(1600,720));
        } finally {
            android.content.SharedPreferences.Editor restore=prefs.edit();
            if(saved)restore.putInt("orientation",initial);
            else restore.remove("orientation");
            if(hadStatistics)restore.putBoolean("statistics",statistics);
            else restore.remove("statistics");
            restore.apply();
        }
    }
    @Test public void nextEpisodeStartsAtZeroAndResumeStillWorks() throws Exception {
        assumeTrue("OPTests".equals(InstrumentationRegistry.getArguments().getString("fixture")));
        waitFor("test library","document.body.textContent.includes('Coast')");
        Catalog.Video first=null;
        for(Catalog.Video video:host.library.videos)
            if(video.name.equals("Coast.S01E01.mp4")&&video.uri.toString().contains("OPTests"))first=video;
        assertNotNull(first);
        Catalog.Video next=host.library.next(first.id);
        assertNotNull(next);
        assertTrue(next.uri.toString().contains("OPTests"));
        android.content.SharedPreferences prefs=Options.store(host);
        boolean automatic=prefs.getBoolean("autonext",true),resume=prefs.getBoolean("resume",true);
        int repeat=prefs.getInt("repeat",0);
        String ready="document.querySelector('.center-play[aria-label=\"Pause\"]')";
        String seek="document.querySelector('input[aria-label=Seek]')";
        String label="document.querySelector('.cinema-title')?.textContent.includes('S"+next.season+" E"+next.episode+"')";
        try {
            prefs.edit().putBoolean("autonext",true).putBoolean("resume",true).putInt("repeat",0).apply();
            for(int mode=0;mode<3;mode++){
                Catalog.progress(next.id,18000,70000,false);
                host.library=Catalog.read();
                assertEquals(18000,host.library.find(next.id).position);
                if(mode==0){
                    js("window.OpenPlayer.postMessage(JSON.stringify({action:'play',id:"+next.id+"}))");
                    waitFor("explicit resume",ready+"&&"+label+"&&Number("+seek+".value)>=17500");
                }else{
                    js("window.OpenPlayer.postMessage(JSON.stringify({action:'restart',id:"+first.id+"}))");
                    waitFor("initial playback",ready+"&&Number("+seek+".max)>20000");
                    if(mode==1){
                        click("[aria-label=\"Next episode\"]");
                    }else{
                        js("window.OpenPlayer.postMessage(JSON.stringify({action:'seek',value:Number("+seek+".max)-4200}))");
                        waitFor("countdown","document.querySelector('.episode-seconds')");
                    }
                    waitFor("next playing",ready+"&&"+label+"&&Number("+seek+".value)>100");
                    assertEquals("true",js("Number("+seek+".value)<4500"));
                    js("window.OpenPlayer.postMessage(JSON.stringify({action:'nextEpisode',id:"+first.id+"}))");
                    SystemClock.sleep(220);
                    assertEquals("true",js(label));
                }
                click("[aria-label=\"Close video\"]");
                waitFor("back to library","document.querySelector('.app:not([inert]) .navbar')");
            }
        }finally{
            prefs.edit().putBoolean("autonext",automatic).putBoolean("resume",resume).putInt("repeat",repeat).apply();
            Catalog.progress(next.id,next.position,next.duration,next.finished);
        }
    }

    @Test public void mobileAppearanceAndPicturePlayback() throws Exception {
        assumeTrue("OPTests".equals(InstrumentationRegistry.getArguments().getString("fixture")));
        waitFor("test library","document.body.textContent.includes('Coast')");
        Catalog.Video source=null;
        for(Catalog.Video video:host.library.videos)
            if(video.name.equals("Coast.S01E01.mp4") && video.uri.toString().contains("OPTests"))source=video;
        assertNotNull(source);
        android.content.SharedPreferences prefs=Options.store(host);
        String[] fields={"theme","accent","denoise","enhance"};
        android.content.SharedPreferences.Editor reset=prefs.edit();
        for(String key:fields){
            if(prefs.contains(key))reset.putInt(key,prefs.getInt(key,0));else reset.remove(key);
        }
        try {
            click("[aria-label=Settings]");
            click(".settings-group[aria-label=Appearance]");
            click("[data-setting=theme]");
            click("[data-look=Light]");
            waitFor("Light theme","document.documentElement.dataset.theme==='light'");
            click("[data-setting=accent]");
            click("[aria-label=Mint]");
            click(".colour-buttons button:last-child");
            waitFor("accent applied","document.documentElement.style.getPropertyValue('--red')==='#42D9AB'");
            assertEquals(1,prefs.getInt("theme",-1));
            assertEquals(0x42D9AC,prefs.getInt("accent",-1));
            click(".settings-group[aria-label=Picture]");
            selectOption("denoise","Medium");
            saved("denoise",2,false);
            selectOption("enhance","Balanced");
            saved("enhance",2,false);
            click("[aria-label=\"Close Settings\"],.phone-settings [aria-label=Back]");
            long beginning=SystemClock.elapsedRealtime();
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'restart',id:"+source.id+"}))");
            waitFor("filtered playback","document.querySelector('.center-play[aria-label=Pause]') && Number(document.querySelector('[aria-label=Seek]').value)>100");
            android.util.Log.i("OpenPlayerTest","Mobile filter playback observed after "+(SystemClock.elapsedRealtime()-beginning)+" ms");
            click("[aria-label=\"Playback info\"]");
            click(".details-toggle");
            waitFor("active picture filter","[...document.querySelectorAll('p.stat')].some(r=>r.textContent==='Picture filterGPU')");
            click(".panel-header button");
            click("[aria-label=\"Close video\"]");
            waitFor("return to home","document.querySelector('.app:not([inert]) .navbar')");
        } finally {
            reset.apply();
            Catalog.progress(source.id,source.position,source.duration,source.finished);
        }
    }

    @Test public void seriesFinaleCanRestoreCreditsAndReplay() throws Exception {
        assumeTrue("OPTests".equals(InstrumentationRegistry.getArguments().getString("fixture")));
        waitFor("test library","document.body.textContent.includes('Coast')");
        Catalog.Video last=null;
        for(Catalog.Video v:host.library.videos)
            if(v.name.startsWith("Coast.S") && v.uri.toString().contains("OPTests") && host.library.next(v.id)==null)last=v;
        assertNotNull(last);
        android.content.SharedPreferences prefs=Options.store(host);
        int repeat=prefs.getInt("repeat",0);
        try {
            prefs.edit().putInt("repeat",0).apply();
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'restart',id:"+last.id+"}))");
            String bar="document.querySelector('input[aria-label=Seek]')";
            String playing="document.querySelector('.center-play[aria-label=Pause]')";
            waitFor("last episode",playing+"&&Number("+bar+".max)>20000");
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'seek',value:Number("+bar+".max)-8900}))");
            click(".end-invite .light");
            waitFor("mini credits","document.querySelector('.credits-window')");
            final PlayerScreen current=host.player;
            waitFor("suggested local titles","document.querySelectorAll('.ending-choices button').length>0");
            click(".credits-window");
            waitFor("credits restored",playing);
            harness.runOnMainSync(()->assertSame(current,host.player));
            waitFor("replay","document.querySelector('.ending.ended [data-replay]')");
            click("[data-replay]");
            waitFor("started over",playing+"&&Number("+bar+".value)>100&&Number("+bar+".value)<5000");
            click("[aria-label=\"Close video\"]");
            waitFor("home","document.querySelector('.app:not([inert]) .navbar')");
        } finally{
            prefs.edit().putInt("repeat",repeat).apply();
            Catalog.progress(last.id,last.position,last.duration,last.finished);
        }
    }

    @Test public void compactSelectorAndPreview() throws Exception {
        assumeTrue("Language".equals(InstrumentationRegistry.getArguments().getString("tracks")));
        waitFor("language sample","document.querySelector('.app:not([inert]) .navbar')");
        Catalog.Video sample=null;
        for(Catalog.Video v:Catalog.read().videos)if(v.name.equals("Language.S01E01.mkv"))sample=v;
        assertNotNull("Import the language fixture",sample);
        long id=sample.id;
        org.json.JSONObject original=Catalog.choices(id,null);
        try {
            Catalog.choices(id,new org.json.JSONObject().put("audio",0).put("subtitles",0));
            click("[data-poster=\""+id+"\"] .poster-face");
            waitFor("one pair of track cards","document.querySelectorAll('.detail [data-track-card]').length===2 && !document.querySelector('.detail [aria-label=\"Audio & Subtitles\"]')");
            assertEquals("false",js("[...document.querySelectorAll('button')].some(b=>b.innerText.trim()==='Preview')"));
            click("[data-track-card=audio]");
            waitFor("clean names","['Tamil 5.1 (640kbps)','Telugu 5.1 (640kbps)','Hindi 5.1 (640kbps)','English 5.1 (192kbps)'].every(t=>document.querySelector('.language-popup').textContent.includes(t))");
            assertEquals("false",js("/www\\.|https?:/i.test(document.querySelector('.language-popup').textContent)"));
            assertEquals("true",js("document.querySelector('.language-popup').offsetHeight<=innerHeight*.6"));
            click("[data-kind=audio] [data-track=\"4\"]");
            assertEquals("false",js("!!document.querySelector('[data-kind=subtitles]')"));
            click(".track-close");
            click("[data-track-card=subtitles]");
            waitFor("subtitle only","!document.querySelector('[data-kind=audio]') && document.querySelector('[data-kind=subtitles]')?.textContent.includes('English [CC]')");
            click("[data-kind=subtitles] [data-track=\"1\"]");
            click(".track-close");
            SystemClock.sleep(3500);
            harness.runOnMainSync(()->assertNull("Selection must not start video or a sample",host.player));
            assertEquals(4,Catalog.choices(id,null).getInt("audio"));
            assertEquals(1,Catalog.choices(id,null).getInt("subtitles"));
            assertEquals(sample.position,Catalog.read().find(id).position);
            waitFor("full size artwork","Array.from(document.querySelectorAll('.title-stage .art')).some(i=>i.naturalWidth>=720)");
            click("[aria-label=\"Close details\"]");
            click("[data-poster=\""+id+"\"] .poster-face");
            waitFor("automatic sample","document.body.classList.contains('previewing') && !document.querySelector('.player')");
            harness.runOnMainSync(()->assertTrue(host.player!=null&&host.player.isPreview()));
            click("[aria-label=\"Mute preview\"]");
            click("[aria-label=\"Unmute preview\"]");
            click("[data-track-card=audio]");
            waitFor("restored selection","document.querySelector('[data-kind=audio] [data-track=\"4\"][aria-pressed=true]')");
            harness.runOnMainSync(()->assertNull("Popup must stop the preview",host.player));
            assertEquals(sample.position,Catalog.read().find(id).position);
            click(".track-close");
            waitFor("resume previously active preview","document.body.classList.contains('previewing') && !document.querySelector('.player')");
            harness.runOnMainSync(()->assertTrue(host.player!=null&&host.player.isPreview()));
            assertEquals(sample.position,Catalog.read().find(id).position);
            click("[data-detail-play]");
            waitFor("requested playback","document.querySelector('.center-play[aria-label=\"Pause\"]')");
            click("[aria-label=\"Audio & Subtitles\"]");
            waitFor("applied audio preference","document.querySelector('[data-kind=audio] [aria-pressed=true]')?.textContent.includes('English 5.1 (192kbps)')");
            waitFor("applied subtitle preference","document.querySelector('[data-kind=subtitles] [aria-pressed=true]')?.textContent.includes('English [CC]')");
            click(".track-close");
            click("[aria-label=\"Close video\"]");
        } finally {
            Catalog.choices(id,original);
            Options.store(host).edit().putBoolean("previewSound",true).apply();
        }
    }
    @Test public void intervalReplayAndLocalBookmarks() throws Exception {
        assumeTrue("OPTests".equals(InstrumentationRegistry.getArguments().getString("fixture")));
        waitFor("fixture","document.body.textContent.includes('Coast')");
        long id=0;
        for(Catalog.Video video:host.library.videos)
            if(video.name.equals("Coast.S01E01.mp4")&&video.uri.toString().contains("OPTests"))id=video.id;
        assertTrue(id>0);
        org.json.JSONArray saved=Catalog.marks(id,null,null);
        int position=3210;
        for(int i=0;i<saved.length();i++)if(saved.getLong(i)==position)position++;
        assertTrue("fixture bookmark capacity",saved.length()<256);
        android.content.SharedPreferences prefs=Options.store(host);
        android.content.SharedPreferences.Editor restore=prefs.edit();
        if(prefs.contains("resume"))restore.putBoolean("resume",prefs.getBoolean("resume",true));
        else restore.remove("resume");
        try {
            prefs.edit().putBoolean("resume",false).apply();
            js("(()=>{const prior=window.playerEvent,q=window.loopTest={};"+
                    "q.send=m=>window.OpenPlayer.postMessage(JSON.stringify({id:"+id+",...m}));"+
                    "window.playerEvent=e=>{if('video'in e)q.video=e.video;if(e.marks)q.marks=e.marks;prior(e)};"+
                    "q.send({action:'restart'})})()");
            String v="window.loopTest.video",send="window.loopTest.send";
            waitFor("real video",v+"?.state==='playing'&&"+v+".seekable&&"+v+".duration>10000");
            js(send+"({action:'pause'})");
            waitFor("paused",v+".state==='paused'");
            js(send+"({action:'marks',position:"+position+",keep:true})");
            waitFor("saved bookmark","window.loopTest.marks?.id==="+id+"&&window.loopTest.marks.times.includes("+position+")");
            assertEquals(saved.length()+1,Catalog.marks(id,null,null).length());
            js(send+"({action:'repeatRange',start:3000,end:4500})");
            waitFor("paused A–B",v+".state==='paused'&&"+v+".time===3000&&"+v+".repeatRange?.join()==='3000,4500'");
            js("window.loopTest.marks=null;[{action:'repeatRange',id:0},{action:'repeatRange',start:0,end:499},"+
                    "{action:'repeatRange',start:0.5,end:999},{action:'repeatRange',end:999},"+
                    "{action:'marks',position:"+position+",keep:'false'},{action:'marks'}].forEach("+send+")");
            waitFor("reloaded bookmark","window.loopTest.marks?.times.includes("+position+")");
            assertEquals("true",js(v+".repeatRange?.join()==='3000,4500'"));
            js("window.loopTest.video=null;"+send+"({action:'recoverAudio'})");
            waitFor("range after decoder recovery",v+"?.state==='paused'&&"+v+".seekable&&"+v+".repeatRange?.[1]===4500");

            CountDownLatch returns=new CountDownLatch(2),pastEnd=new CountDownLatch(1);
            harness.runOnMainSync(()->{
                androidx.media3.ui.PlayerView surface=(androidx.media3.ui.PlayerView)host.player.getChildAt(0);
                androidx.media3.exoplayer.ExoPlayer media=(androidx.media3.exoplayer.ExoPlayer)surface.getPlayer();
                media.addListener(new androidx.media3.common.Player.Listener(){
                    @Override public void onPositionDiscontinuity(androidx.media3.common.Player.PositionInfo from,
                            androidx.media3.common.Player.PositionInfo to,int reason){
                        if(reason==androidx.media3.common.Player.DISCONTINUITY_REASON_SEEK
                                &&from.positionMs>3800&&to.positionMs==3000)returns.countDown();
                    }
                });
                media.createMessage((type,payload)->pastEnd.countDown()).setPosition(0,5500).send();
            });
            js(send+"({action:'pause'})");
            assertTrue("two real returns to A",returns.await(15,TimeUnit.SECONDS));
            assertEquals(1,pastEnd.getCount());
            js(send+"({action:'repeatRange'})");
            waitFor("repeat cancelled",v+".repeatRange==null");
            assertTrue("normal playback beyond B",pastEnd.await(10,TimeUnit.SECONDS));
            js(send+"({action:'marks',position:"+position+",keep:false})");
            waitFor("removed bookmark","!window.loopTest.marks.times.includes("+position+")");
            assertEquals(saved.toString(),Catalog.marks(id,null,null).toString());
        } finally {
            harness.runOnMainSync(host::closePlayer);
            restore.apply();
            Catalog.marks(id,(long)position,false);
        }
    }

    @Test public void shareMomentKeepsThePlayerAndPausesAtTheChosenTime() throws Exception {
        assumeTrue("OPTests".equals(InstrumentationRegistry.getArguments().getString("fixture")));
        waitFor("fixture","document.body.textContent.includes('Coast')");
        long id=0;
        for(Catalog.Video item:host.library.videos)
            if(item.name.equals("Coast.S01E01.mp4")&&item.uri.toString().contains("OPTests"))id=item.id;
        assertTrue("Test fixture missing",id>0);
        js("window.OpenPlayer.postMessage(JSON.stringify({action:'restart',id:"+id+"}))");
        waitFor("real playback","document.querySelector('.center-play[aria-label=Pause]')&&document.querySelector('[aria-label=Moments]')");
        click(".center-play");
        waitFor("paused","document.querySelector('.center-play[aria-label=Play]')");
        final PlayerScreen original=host.player;
        js("window.OpenPlayer.postMessage(JSON.stringify({action:'seek',value:9000}))");
        waitFor("seek","Math.abs(document.querySelector('input[aria-label=Seek]').value-9000)<50");
        click("[aria-label=Moments]");
        waitFor("one room action","document.querySelector('.share-moment button')");
        assertEquals("true",js("document.querySelectorAll('.share-moment button').length===1&&document.querySelector('.moment-time time').textContent==='0:09'"));
        assertFalse(host.session.busy());
        js("window.OpenPlayer.postMessage(JSON.stringify({action:'seek',value:12000}))");
        waitFor("new playback position","Math.abs(document.querySelector('input[aria-label=Seek]').value-12000)<50");
        click(".share-moment button");
        waitFor("room ready","!!document.querySelector('.host-pin output')");
        waitFor("frozen room playback","document.querySelector('.center-play[aria-label=Play]')&&Math.abs(document.querySelector('input[aria-label=Seek]').value-9000)<50");
        harness.runOnMainSync(()->{assertSame(original,host.player);assertTrue(host.session.joined());assertFalse(host.session.guest());});
        js("window.firstRoom=document.querySelector('.room-badge').textContent");
        click("[aria-label=\"Close Watch Party\"]");
        js("window.OpenPlayer.postMessage(JSON.stringify({action:'seek',value:3000}))");
        waitFor("second timestamp","Math.abs(document.querySelector('input[aria-label=Seek]').value-3000)<50");
        click("[aria-label=Moments]");
        click(".share-moment button");
        waitFor("same room","document.querySelector('.room-badge')?.textContent===window.firstRoom");
        js("Array.from(document.querySelectorAll('.choice')).find(b=>b.innerText==='Stop sharing').click()");
        waitFor("room ended","!document.querySelector('.party-shortcut')&&!document.querySelector('.host-pin')");
        harness.runOnMainSync(()->{assertFalse(host.session.busy());assertSame(original,host.player);});
        click("[aria-label=\"Close video\"]");
    }
    @Test public void hostCodeLifecycle() throws Exception {
        assumeTrue("OPTests".equals(InstrumentationRegistry.getArguments().getString("fixture")));
        waitFor("fixture","document.body.textContent.includes('Coast')");
        long id=0;
        for(Catalog.Video item:host.library.videos)if(item.name.equals("Coast.S01E01.mp4")&&item.uri.toString().contains("OPTests"))id=item.id;
        assertTrue("Test fixture missing",id>0);
        js("window.OpenPlayer.postMessage(JSON.stringify({action:'host',id:"+id+"}))");
        waitFor("pairing code","!!document.querySelector('.host-pin output')");
        assertEquals("true",js("(()=>{const p=document.querySelector('.host-pin output').textContent;window.firstPin=p;return /^[0-9]{4} [0-9]{4}$/.test(p)&&!document.querySelector('.session-info input')})()"));
        click(".session-info .choice");
        waitFor("fresh code","document.querySelector('.host-pin output')?.textContent!==window.firstPin");
        js("delete window.firstPin");
        js("Array.from(document.querySelectorAll('.choice')).find(b=>b.innerText==='Stop sharing').click()");
        waitFor("host left","!document.querySelector('.party-shortcut')&&!document.querySelector('.host-pin')");
        assertFalse(host.session.busy());
    }

    private void enterCode(String selector,String digits) throws Exception {
        // Use Android key dispatch on TV, just like the physical digit buttons.
        if(Options.television(host)){
            waitFor("TV number pad","document.querySelectorAll('.code-pad button').length===12");
            waitFor("input and entire keypad visible","(()=>{const form=document.querySelector('.pair-form');"+
                    "const panel=form.closest('.panel-content').getBoundingClientRect();"+
                    "const bounds=form.getBoundingClientRect();return bounds.top>=panel.top-1&&bounds.bottom<=panel.bottom+1})()");
            js("document.querySelector('.code-pad button').focus()");
            for(int i=0;i<digits.length();i++){
                harness.sendKeyDownUpSync(KeyEvent.KEYCODE_0+digits.charAt(i)-'0');
            }
            waitFor("all eight digits","document.querySelector('"+selector+"').value.length===8");
            assertEquals("true",js("document.querySelector('"+selector+"').value==='"+digits+"'"));
        }else{
            js("(()=>{const el=document.querySelector('"+selector+"');"+
                    "Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(el,'"+digits+"');"+
                    "el.dispatchEvent(new Event('input',{bubbles:true}))})()");
        }
        click(".pair-form [type=submit]:enabled");
    }

    @Test public void localSessionStream() throws Exception {
        assumeTrue("1".equals(InstrumentationRegistry.getArguments().getString("session")));
        java.io.File file=new java.io.File(host.getFilesDir(),"test-invitation");
        String line;
        try(java.io.BufferedReader reader=new java.io.BufferedReader(new java.io.FileReader(file))){
            line=reader.readLine();
        }finally{file.delete();}
        assertTrue(line!=null && line.matches("10\\.0\\.2\\.2:[0-9]+/[0-9]{8}"));
        int slash=line.indexOf('/');
        try(EmulatorRoom test=new EmulatorRoom(host,Integer.parseInt(line.substring(line.indexOf(':')+1,slash)))){
            test.start();
            click(".browse-page [aria-label=\"Share\"]");
            click(".share-menu [aria-label=\"Watch Party\"]");
            waitFor("local discovery","document.querySelector('.room-options') && document.querySelector('.room-options').innerText.includes('"+EmulatorRoom.ID+"')");
            js("Array.from(document.querySelectorAll('.room-options .choice')).find(b=>b.innerText.includes('"+EmulatorRoom.ID+"')).click()");
            waitFor("pairing entry","document.querySelector('#session-pin')");
            enterCode("#session-pin",line.substring(slash+1));
            waitFor("shared video","document.querySelector('.center-play[aria-label=\"Pause\"]')");
            waitFor("remote position","Number(document.querySelector('[aria-label=\"Seek\"]').value)>3000");
            js("window.OpenPlayer.postMessage(JSON.stringify({action:'controls',value:true}))");
            waitFor("shared pause","document.querySelector('.center-play[aria-label=\"Play\"]') && Math.abs(Number(document.querySelector('[aria-label=\"Seek\"]').value)-18000)<500");
            click("[aria-label=\"Playback info\"]");
            click(".playback-summary .details-toggle[aria-expanded=false]");
            waitFor("native decode","document.body.innerText.includes('Rendered frames')");
            String frames=js("Array.from(document.querySelectorAll('.stat')).find(v=>v.textContent.startsWith('Rendered frames')).textContent");
            assertTrue("no video rendered",Integer.parseInt(frames.replaceAll("[^0-9]",""))>5);
            android.util.Log.i("OpenPlayerTest","Shared stream "+frames);
            click("[aria-label=\"Close Playback info\"]");
            click("[aria-label=\"Close video\"]");
            waitFor("local catalog restored","document.querySelector('.app:not([inert]) .navbar') && !document.body.innerText.includes('Shared fixture')");
        }
    }

    private void clickServerButton(String label) throws Exception {
        String button="Array.from(document.querySelectorAll('button:enabled')).find(b=>b.textContent.includes('"+label+"'))";
        waitFor("server button "+label,button);
        js(button+".click()");
    }

    private void assertServerPlayback(int id,String title,boolean audio,int target) throws Exception {
        assertServerPlayback(id,title,audio,target,false);
    }
    private void awaitReceiverProgress(long minimum) {
        long until=SystemClock.elapsedRealtime()+12000;
        final boolean[] reached={false};
        while(!reached[0]&&SystemClock.elapsedRealtime()<until) {
            harness.runOnMainSync(()->{
                assertNotNull(host.player);
                androidx.media3.common.Player decoder=((androidx.media3.ui.PlayerView)host.player.getChildAt(0)).getPlayer();
                assertNotNull(decoder);
                reached[0]=decoder.isPlaying() && decoder.getCurrentPosition()>=minimum;
            });
            if(!reached[0])SystemClock.sleep(100);
        }
        assertTrue("Shared decoder did not advance to "+minimum,reached[0]);
    }
    private void verifyBackgroundReceiver(int id,boolean audio) throws Exception {
        final PlayerScreen original=host.player;
        final int videoType=androidx.media3.common.C.TRACK_TYPE_VIDEO;
        final int audioType=androidx.media3.common.C.TRACK_TYPE_AUDIO;
        final long[] position={-1};
        harness.runOnMainSync(()->host.moveTaskToBack(true));
        try{
            long end=SystemClock.elapsedRealtime()+12000;
            boolean[] advancing={false};
            while(!advancing[0]&&SystemClock.elapsedRealtime()<end){
                harness.runOnMainSync(()->{
                    assertSame("Replaced the LAN player on background",original,host.player);
                    assertTrue(host.server.playbackTicket(id)>0);
                    if(host.onScreen()||!PlaybackService.owns(original))return;
                    androidx.media3.ui.PlayerView surface=(androidx.media3.ui.PlayerView)original.getChildAt(0);
                    androidx.media3.common.Player player=surface.getPlayer();
                    if(player==null||!player.isPlaying()||player.getCurrentTracks().isTypeSelected(videoType)
                            ||!player.getCurrentTracks().isTypeSelected(audioType))return;
                    if(position[0]<0)position[0]=player.getCurrentPosition();
                    advancing[0]=player.getCurrentPosition()>=position[0]+1200;
                });
                SystemClock.sleep(100);
            }
            assertTrue("LAN audio stopped or the video track stayed active in background",advancing[0]);
        }finally{
            harness.runOnMainSync(()->host.startActivity(new Intent(host,MainActivity.class)
                    .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP|Intent.FLAG_ACTIVITY_REORDER_TO_FRONT)));
        }
        // The last published seek value can advance before Android has
        // brought the task back. Wait for the native surface and track selection.
        long deadline=SystemClock.elapsedRealtime()+12000;
        boolean[] restored={false};
        while(!restored[0]&&SystemClock.elapsedRealtime()<deadline){
            harness.runOnMainSync(()->{
                assertSame(original,host.player);
                if(!host.onScreen()||PlaybackService.owns(original))return;
                androidx.media3.common.Player player=((androidx.media3.ui.PlayerView)original.getChildAt(0)).getPlayer();
                restored[0]=player!=null&&player.isPlaying()&&player.getCurrentTracks().isTypeSelected(videoType)==(!audio)
                        &&player.getCurrentTracks().isTypeSelected(audioType);
            });
            if(!restored[0])SystemClock.sleep(100);
        }
        assertTrue("The original receiver did not restore its tracks on foreground",restored[0]);
        awaitReceiverProgress(position[0]+1400);
        waitFor("same receiver after foreground","document.querySelector('.center-play[aria-label=Pause]')");
    }
    private void assertServerPlayback(int id,String title,boolean audio,int target,boolean cast) throws Exception {
        if(!cast)click("[data-server-id=\""+id+"\"]");
        String bar="document.querySelector('.player input[aria-label=Seek]:enabled')";
        String position="Number(("+bar+"||{}).value)";
        waitFor("independent player","document.querySelector('.center-play[aria-label=Pause]')&&"+position+">"+(cast?4800:700));
        harness.runOnMainSync(()->{
            assertFalse(host.session.busy());
            assertTrue(host.server.guest());
            assertNotNull(host.player);
            assertEquals(LocalSession.GUEST,host.player.item.id);
            assertEquals(id,host.player.item.serverMediaId);
            assertEquals(title,host.player.item.title);
            assertEquals(audio,host.player.item.audioOnly);
            assertEquals(cast?4200:0,host.player.item.position);
            assertTrue("PiP playback gate rejected the active received media",host.hasPlaybackForPip());
            androidx.media3.ui.PlayerView surface=(androidx.media3.ui.PlayerView)host.player.getChildAt(0);
            androidx.media3.exoplayer.ExoPlayer decoder=(androidx.media3.exoplayer.ExoPlayer)surface.getPlayer();
            assertNotNull(decoder);
            assertTrue(decoder.isPlaying());
            assertTrue(decoder.isCurrentMediaItemSeekable());
            assertTrue(decoder.getDuration()>target+2000);
            if(audio){
                assertNull(decoder.getVideoFormat());
                assertNotNull(decoder.getAudioFormat());
            }else{
                assertNotNull(decoder.getVideoFormat());
                androidx.media3.exoplayer.DecoderCounters frames=decoder.getVideoDecoderCounters();
                assertNotNull(frames);
                frames.ensureUpdated();
                assertTrue("No video frames decoded",frames.renderedOutputBufferCount>0);
            }
            android.os.Bundle state=new android.os.Bundle();
            harness.callActivityOnSaveInstanceState(host,state);
            assertFalse(state.containsKey("watch"));
        });
        if(cast && "1".equals(InstrumentationRegistry.getArguments().getString("syncCast"))){
            waitFor("pause from synced sender","document.querySelector('.center-play[aria-label=Play]')");
            long paused=Long.parseLong(js(position));
            SystemClock.sleep(400);
            assertTrue("receiver clock advanced during pause",Math.abs(Long.parseLong(js(position))-paused)<120);
            for(long targetTime:new long[]{35000,15000}) {
                waitFor("seek from synced sender to "+targetTime,"document.querySelector('.center-play[aria-label=Play]')&&Math.abs("+position+"-"+targetTime+")<120");
            }
            // Hidden controls do not publish every timeline tick. Check the
            // native clock and the visible state transition independently.
            awaitReceiverProgress(15300);
            waitFor("resume from synced sender","document.querySelector('.center-play[aria-label=Pause]')&&!document.querySelector('.pause-status')");
            android.util.Log.i("OPChecks","Synced receiver paused, sought forward, back and resumed");
        }
        if((cast||audio)&&Options.enabled(host,"backgroundAudio",true))verifyBackgroundReceiver(id,audio);
        click(".center-play[aria-label=Pause]");
        waitFor("guest pause","document.querySelector('.center-play[aria-label=Play]')");
        js("window.OpenPlayer.postMessage(JSON.stringify({action:'seek',value:"+target+"}))");
        waitFor("guest seek","Math.abs("+position+"-"+target+")<100");
        click(".center-play[aria-label=Play]");
        waitFor("playing from new position",position+">"+(target+500));
        if(cast){
            // Two separate interruptions in a paired session must both
            // recover the original media. Leave stable playback between them.
            long[] beforeRetry={0};
            for(int attempt=0;attempt<2;attempt++){
                harness.runOnMainSync(()->{
                    androidx.media3.ui.PlayerView surface=(androidx.media3.ui.PlayerView)host.player.getChildAt(0);
                    androidx.media3.common.Player decoder=surface.getPlayer();
                    assertNotNull(decoder);
                    beforeRetry[0]=decoder.getCurrentPosition();
                    decoder.stop();
                    host.player.onPlayerError(new androidx.media3.common.PlaybackException(
                            "Simulated timeout",new java.io.IOException("Timeout"),
                            androidx.media3.common.PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT));
                });
                awaitReceiverProgress(beforeRetry[0]+800);
                if(attempt==0)SystemClock.sleep(5200);
            }
            harness.runOnMainSync(()->{
                assertTrue(host.server.guest());
                assertEquals(id,host.player.item.serverMediaId);
                assertTrue(host.server.playbackTicket(id)>0);
            });
        }
        click(audio?"[aria-label=\"Close audio\"]":"[aria-label=\"Close video\"]");
        // Receive Cast starts playback immediately and closes the pairing sheet.
        // Reopen Cast from the navigation bar to check the live connection.
        if(cast){
            waitFor("receiver home","!document.querySelector('.player')");
            click(".navbar [aria-label=\"Cast\"]");
        }
        waitFor("connected server menu","!document.querySelector('.player')&&document.querySelector('[data-server-id=\""+(cast?1:2)+"\"]')"+
                "&&document.querySelector('[aria-label=Disconnect]')");
        harness.runOnMainSync(()->{
            assertNull(host.player);
            assertTrue(host.server.guest());
            assertFalse(host.session.busy());
        });
    }

    private String[] serverInvitation() throws Exception {
        java.io.File file=new java.io.File(host.getFilesDir(),"test-server-invitation");
        String line;
        try(java.io.BufferedReader reader=new java.io.BufferedReader(new java.io.FileReader(file))){
            line=reader.readLine();
        }finally{file.delete();}
        assertTrue(line!=null&&line.matches("10\\.0\\.2\\.2:[0-9]{4,5}/[0-9]{8}/[A-F0-9]{6}"));
        return line.split("/");
    }

    private EmulatorRoom serverRoom(String[] invite) throws Exception {
        return new EmulatorRoom(host,Integer.parseInt(invite[0].substring(invite[0].indexOf(':')+1)),invite[2]);
    }

    private void pairFromMenu(String[] invite,boolean cast) throws Exception {
        if(cast){
            click(".navbar [aria-label=\"Cast\"]");
            click("[aria-label=\"Receive Cast\"]");
        }else{
            click(".browse-page [aria-label=\"Share\"]");
            click(".share-menu [aria-label=\"Find a server\"]");
        }
        clickServerButton(invite[2]);
        waitFor("server code field","document.querySelector('[aria-label=\"Server code\"]')");
        enterCode("#server-code",invite[1]);
    }

    @Test public void localShareBackgroundBrowser() throws Exception {
        assumeTrue("1".equals(InstrumentationRegistry.getArguments().getString("idleBrowser")));
        String[] invite=serverInvitation();
        try(EmulatorRoom test=serverRoom(invite)){
            test.start();
            pairFromMenu(invite,false);
            waitFor("shared catalogue","document.querySelector('[data-server-id=\"2\"]')");
            harness.runOnMainSync(()->{
                assertTrue(host.server.guest());
                assertNull(host.player);
                host.moveTaskToBack(true);
            });
            try{
                awaitServerState(()->!host.onScreen(),"App did not enter the background");
                for(int i=1;i<=11;i++){
                    SystemClock.sleep(30000);
                    harness.runOnMainSync(()->{
                        assertFalse(host.onScreen());
                        assertTrue(host.server.guest()&&host.server.connectedInBackground());
                        assertNull(host.player);
                    });
                    android.util.Log.i("OPChecks","Background catalogue connected for "+(30*i)+"s");
                }
            }finally{
                harness.runOnMainSync(()->host.startActivity(new Intent(host,MainActivity.class)
                        .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP|Intent.FLAG_ACTIVITY_REORDER_TO_FRONT)));
            }
            awaitServerState(host::onScreen,"App did not resume");
            waitFor("title added after code expiry","document.querySelector('[data-server-id=\"3\"]')&&"+
                    "document.body.innerText.includes('New arrival')");
            proofStage("background-catalogue");
            click("[aria-label=Disconnect]");
            awaitServerState(()->!host.server.engaged()&&!SharingService.owns(host.server),"Guest did not leave");
            harness.runOnMainSync(()->assertNull(host.player));
        }finally{
            harness.runOnMainSync(host.server::leave);
        }
    }

    @Test public void localServerStream() throws Exception {
        assumeTrue("1".equals(InstrumentationRegistry.getArguments().getString("server")));
        boolean cast="1".equals(InstrumentationRegistry.getArguments().getString("streamCast"));
        boolean independent="1".equals(InstrumentationRegistry.getArguments().getString("independent"));
        String[] invite=serverInvitation();
        Catalog.Library before=Catalog.read();
        try(EmulatorRoom test=serverRoom(invite)){
            test.start();
            pairFromMenu(invite,cast);
            if(cast){
                assertServerPlayback(1,"Night Drive",false,65000,true);
                click("[aria-label=Disconnect]");
                waitFor("cast disconnected","!document.querySelector('[aria-label=Disconnect],[data-server-id]')");
                assertEquals(before.videos.size(),Catalog.read().videos.size());
                return;
            }
            waitFor("selected shared titles","document.querySelector('[data-server-id=\"1\"]')&&"+
                    "document.querySelector('[data-server-id=\"2\"]')&&document.body.innerText.includes('Screenings')");
            // The optional second decoder adds this file after pausing and selecting its own tracks.
            if(independent)waitFor("second guest ready","document.querySelector('[data-server-id=\"3\"]')");
            harness.runOnMainSync(()->{
                assertTrue(host.server.guest());
                assertNull(host.player);
                assertFalse(host.server.status().has("code"));
                assertEquals(independent?3:2,host.server.status().optJSONArray("items").length());
                host.session.connect(null,"invalid");
                assertFalse("Watch Party replaced a server connection",host.session.busy());
                host.server.play(independent?4:3);
                assertFalse(host.changingVideo());
                assertEquals(0,host.server.playbackTicket());
            });
            assertServerPlayback(1,"Coast · S1 E1",false,12000);
            assertServerPlayback(2,"Morning Walk",true,42000);
            click("[aria-label=Disconnect]");
            waitFor("server disconnected","!document.querySelector('[aria-label=Disconnect],[data-server-id]')");
            harness.runOnMainSync(()->{
                assertFalse(host.server.engaged());
                assertFalse(host.session.busy());
                assertNull(host.player);
            });
            CountDownLatch flushed=new CountDownLatch(1);
            host.work(flushed::countDown);
            assertTrue(flushed.await(12,TimeUnit.SECONDS));
            Catalog.Library after=Catalog.read();
            assertEquals(before.videos.size(),after.videos.size());
            for(Catalog.Video original:before.videos){
                Catalog.Video unchanged=after.find(original.id);
                assertNotNull(unchanged);
                assertEquals(original.position,unchanged.position);
                assertEquals(original.finished,unchanged.finished);
            }
        }finally{
            harness.runOnMainSync(host.server::leave);
        }
    }

    @Test public void boundedPosterCache() throws Exception {
        java.io.File root=new java.io.File(host.getCacheDir(),"test-posters-"+System.nanoTime());
        PosterStore posters=new PosterStore(host,root,8200);
        java.io.File first=new java.io.File(root,"1-h.jpg"),second=new java.io.File(root,"2-h.jpg");
        byte[] bytes=new byte[6000];
        bytes[0]=bytes[bytes.length-2]=(byte)0xff;
        bytes[1]=(byte)0xd8;bytes[bytes.length-1]=(byte)0xd9;
        posters.put(first,bytes);
        assertArrayEquals(bytes,posters.get(first));
        posters.put(second,bytes);
        assertNull(posters.get(first));
        assertArrayEquals(bytes,posters.get(second));
        posters.remove(2);
        assertFalse(second.exists());
        posters.put(first,new byte[500]);
        assertNull(posters.get(first));
        assertTrue(root.delete());
        assertNull(posters.resolve(new Catalog.Video(LocalInterface.object("id",9,"name","Test.mp4",
                "title","Test","position",0,"duration",0,"finished",false,
                "location","content://media/external/video/media/9223372036854775807")),false,false));
    }
    @Test public void letterboxedArtwork() {
        android.graphics.Bitmap image=android.graphics.Bitmap.createBitmap(200,120,android.graphics.Bitmap.Config.ARGB_8888);
        assertSame(image,Covers.trimBars(image));
        android.graphics.Paint white=new android.graphics.Paint();
        white.setColor(android.graphics.Color.WHITE);
        new android.graphics.Canvas(image).drawRect(0,12,200,108,white);
        assertEquals(96,Covers.trimBars(image).getHeight());
        image.setPixel(11,119,android.graphics.Color.WHITE);
        assertSame(image,Covers.trimBars(image));
        image.recycle();
    }
    @Test public void subtitleEncodings() throws Exception {
        String title="தமிழ் മലയാളം සිංහල नमस्ते";
        byte[] utf8=title.getBytes("UTF-8");
        assertArrayEquals(utf8,Sidecars.textBytes(utf8,1));
        assertArrayEquals(utf8,Sidecars.textBytes(title.getBytes("UTF-16"),0));
        assertEquals("Café",new String(Sidecars.textBytes(new byte[]{67,97,102,(byte)233},1),"UTF-8"));
    }
    @Test public void relativeAudioAndCaptionTiming() {
        Playback playback=new Playback(host);
        playback.audioDelay(300);
        playback.delay(50);
        assertEquals(10250L,playback.captionTimeMs(10000L));
        playback.audioDelay(-300);
        assertEquals(9650L,playback.captionTimeMs(10000L));
        playback.audioDelay(3000);
        assertEquals(2000,playback.audioDelay());
    }
    @Test public void frameRateDecisions() {
        float[] rates={60f,90f,120f,144f};
        assertEquals(2,RefreshRate.select(119.88f,0,rates));
        assertEquals(2,RefreshRate.select(60f,1,rates));
        assertEquals(0,RefreshRate.select(59.94f,0,rates));
        assertEquals(-1,RefreshRate.select(120f,0,new float[]{60f,90f}));
        assertEquals(-1,RefreshRate.select(120f,2,rates));
    }
}
