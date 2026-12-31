package org.openplayer.app;

import static org.junit.Assert.*;
import static org.junit.Assume.assumeTrue;

import android.app.Instrumentation;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.SystemClock;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;

import androidx.media3.common.C;
import androidx.media3.common.Player;
import androidx.media3.common.Tracks;
import androidx.media3.common.text.Cue;
import androidx.media3.ui.PlayerView;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;

import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;

import java.util.concurrent.atomic.AtomicReference;
import java.util.function.BooleanSupplier;
import java.util.function.Predicate;
import java.util.function.Supplier;

/** The optional media test only plays the deliberately imported fixture. */
@androidx.annotation.OptIn(markerClass = androidx.media3.common.util.UnstableApi.class)
@RunWith(AndroidJUnit4.class)
public final class DeviceTest {
    @Test public void mediaClockMeasuresProgressAndResetsOnSeek() {
        PlayerScreen.MediaClock clock=new PlayerScreen.MediaClock();
        assertEquals("",clock.sample(10,7000));
        assertEquals("",clock.sample(2000,8000));
        assertEquals("0.50×",clock.sample(2010,8000));
        assertEquals("0.00×",clock.sample(4010,8000));
        assertEquals("",clock.sample(4510,0));
        assertEquals("2.00×",clock.sample(6510,4000));
        clock.reset();
        assertEquals("",clock.sample(8710,120000));
        assertEquals("1.00×",clock.sample(10710,122000));
    }
    private Instrumentation device;
    private MainActivity activity;

    @Before public void start() {
        device = InstrumentationRegistry.getInstrumentation();
        MainActivity.testNativeControls=true;
        Options.store(device.getTargetContext()).edit().putBoolean("asked",true).apply();
        Intent intent = new Intent(device.getTargetContext(), MainActivity.class);
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK);
        activity = (MainActivity) device.startActivitySync(intent);
        waitFor("Home screen", () -> find(v -> "Home".equals(text(v))) != null);
    }

    @After public void stop() {
        if (activity != null) device.runOnMainSync(activity::finish);
        MainActivity.testNativeControls=false;
    }

    private <T> T main(Supplier<T> block) {
        AtomicReference<T> result = new AtomicReference<>();
        device.runOnMainSync(() -> result.set(block.get()));
        return result.get();
    }

    private void waitFor(String label, BooleanSupplier condition) {
        waitFor(label, 12_000, condition);
    }

    private void waitFor(String label, long timeoutMs, BooleanSupplier condition) {
        long deadline = SystemClock.elapsedRealtime() + timeoutMs;
        while (SystemClock.elapsedRealtime() < deadline) {
            if (main(condition::getAsBoolean)) return;
            SystemClock.sleep(120);
        }
        fail("Timed out waiting for " + label);
    }

    private static String text(View v) {
        return v instanceof TextView ? ((TextView) v).getText().toString() : String.valueOf(v.getContentDescription());
    }

    private View find(Predicate<View> filter) { return find(activity.findViewById(android.R.id.content), filter); }

    private View find(View v, Predicate<View> filter) {
        if (v.getVisibility() != View.VISIBLE) return null;
        if (filter.test(v)) return v;
        if (v instanceof ViewGroup) {
            ViewGroup group = (ViewGroup) v;
            for (int i = 0; i < group.getChildCount(); i++) {
                View child = find(group.getChildAt(i), filter);
                if (child != null) return child;
            }
        }
        return null;
    }

    private void press(String label) {
        boolean clicked = main(() -> {
            View target = find(v -> v.isClickable() && (label.contentEquals(String.valueOf(v.getContentDescription()))
                    || text(v).equals(label) || text(v).contains(label + " · File") || text(v).contains(label + "  ·  ")));
            return target != null && target.performClick();
        });
        assertTrue("Missing control " + label, clicked);
    }

    @Test public void libraryAndOfflinePermissions() {
        assertFalse(Options.enabled(activity,"online",false));
        assertEquals(PackageManager.PERMISSION_DENIED, activity.checkSelfPermission("android.permission.RECORD_AUDIO"));
        assertEquals("2:12:00", Catalog.formatTime(7920000));
        assertNull(main(() -> find(v -> "Library".equals(text(v)))));
        press("Search");
        waitFor("search", () -> find(v -> v instanceof android.widget.EditText) != null);
        press("Movies");
        waitFor("movie library", () -> find(v -> v instanceof android.widget.EditText) == null
                && find(v -> "Movies".equals(text(v))) != null);
        press("Home");
        press("Settings");
        assertNotNull(main(() -> find(v -> "Group by genre".equals(text(v)))));
        assertNotNull(main(() -> find(v -> "Search settings".contentEquals(String.valueOf(v.getContentDescription())))));
        press("Playback");
        assertNotNull(main(() -> find(v -> "Playback speed".equals(text(v)))));
        assertNull(main(() -> find(v -> "Group by genre".equals(text(v)))));
        assertNull(main(() -> find(v -> "Keyboard shortcuts".equals(text(v)))));
        press("Close settings");
    }

    @Test public void nativeSettingsSearchAndCancelClearPreserveLibrary() {
        int count = main(() -> activity.library.videos.size());
        press("Settings");
        android.widget.EditText search = main(() -> (android.widget.EditText)find(v -> v instanceof android.widget.EditText
                && "Search settings".contentEquals(String.valueOf(v.getContentDescription()))));
        assertNotNull(search);
        device.runOnMainSync(() -> search.setText("motion"));
        assertNotNull(main(() -> find(v -> "Smooth animations".equals(text(v)))));
        device.runOnMainSync(() -> search.setText("clear library"));
        assertNull(main(() -> find(v -> "Smooth animations".equals(text(v)))));
        press("Clear library · files stay on device");
        waitFor("confirmation", () -> activity.prompt != null &&
                find(activity.prompt,v -> "Clear library?".equals(text(v)))!=null);
        assertTrue(main(() -> find(activity.prompt,v -> "Cancel".equals(text(v))).performClick()));
        waitFor("clear cancelled", () -> activity.prompt == null);
        assertEquals(count,(int)main(() -> activity.library.videos.size()));
        press("Close settings");
    }

    @Test public void nativeTitleShareShowsOnePreviewAndCancelsOnlyThatFile() throws Exception {
        assumeTrue("1".equals(InstrumentationRegistry.getArguments().getString("isolated")));
        String spec=InstrumentationRegistry.getArguments().getString("nativePlayback");
        assumeTrue(spec!=null && spec.matches("content://media/external/video/media/[0-9]+"));
        assumeTrue(Catalog.read().videos.isEmpty() && !Options.enabled(activity,"online",false));
        long id=Catalog.add(new org.json.JSONArray().put(LocalInterface.object("location",spec,"name","Night Drive.mp4"))).getLong(0);
        Catalog.Library fixture=Catalog.read();
        Catalog.Video movie=fixture.find(id);
        try {
            device.runOnMainSync(()->{
                activity.library=fixture;
                ((HomeScreen)find(v->v instanceof HomeScreen)).open(fixture.rows.get(0));
            });
            waitFor("title share icon",()->find(v->"Share".equals(text(v))&&v.isShown())!=null);
            View anchor=main(()->find(v->"Share".equals(text(v))&&v.isShown()));
            assertTrue(main(anchor::performClick));
            waitFor("native share menu",()->activity.prompt!=null &&
                    find(activity.prompt,v->"Share this movie".equals(text(v))&&v.isClickable()&&v.getWidth()>0)!=null);
            SystemClock.sleep(625);
            AppPrompt menu=main(()->activity.prompt);
            View selected=main(()->{
                assertFalse(menu.getClipToPadding());
                int column=-1;
                View first=null;
                assertNull(find(menu,v->"Local Share".equals(text(v))));
                for(String name:new String[]{"Share this movie","Watch Party"}){
                    ViewGroup row=(ViewGroup)find(menu,v->name.equals(text(v))&&v.isClickable());
                    assertNotNull(row);
                    assertEquals(3,row.getChildCount());
                    if(first==null){
                        first=row;
                        assertTrue(row.getChildAt(0) instanceof android.widget.FrameLayout);
                        column=row.getChildAt(1).getLeft();
                    }
                    assertEquals(column,row.getChildAt(1).getLeft());
                    assertEquals(first.getHeight(),row.getHeight());
                    for(int i=0;i<3;i++){
                        View cell=row.getChildAt(i);
                        assertTrue(Math.abs(cell.getTop()+cell.getBottom()-row.getHeight())<=2);
                    }
                }
                int[] a=new int[2],p=new int[2];
                anchor.getLocationOnScreen(a);
                menu.getChildAt(0).getLocationOnScreen(p);
                View sheet=menu.getChildAt(0);
                int verticalGap=a[1]-p[1]-sheet.getHeight();
                int horizontalGap=p[0]-a[0]-anchor.getWidth();
                int endOffset=a[0]+anchor.getWidth()-p[0]-sheet.getWidth();
                String metrics="Share gap above "+verticalGap+", gap beside "+horizontalGap+", end offset "+endOffset+
                        ", anchor "+a[0]+","+a[1]+", sheet "+p[0]+","+p[1]+" "+sheet.getWidth()+"x"+sheet.getHeight();
                android.util.Log.i("OPChecks",metrics);
                if(menu.tall){
                    assertEquals(metrics,menu.dp(8),verticalGap,2);
                    assertEquals(metrics,0,endOffset,2);
                }else assertTrue(metrics,horizontalGap>0);
                assertNull(activity.player);
                return first;
            });
            if("1".equals(InstrumentationRegistry.getArguments().getString("capture"))){
                android.util.Log.i("OPChecks","native share-native");
                SystemClock.sleep(2500);
            }
            assertTrue(main(selected::performClick));
            waitFor("only the movie reviewed",()->activity.prompt!=null &&
                    find(activity.prompt,v->"Start sharing".equals(text(v)))!=null);
            device.runOnMainSync(()->{
                assertNull(find(activity.prompt,v->"Add folder".equals(text(v))));
                assertEquals(1,activity.server.status().optJSONArray("items").length());
                assertNull(activity.player);
            });
            device.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
            waitFor("review cancelled",()->activity.prompt==null&&!activity.server.engaged());
            assertNotNull(Catalog.read().find(id));
        } finally {
            Catalog.remove(movie);
        }
    }

    @Test public void nativeMissingArtworkShowsOtherTitles() throws Exception {
        assumeTrue("1".equals(InstrumentationRegistry.getArguments().getString("isolated")));
        assumeTrue(Catalog.read().videos.isEmpty() && !Options.enabled(activity,"online",false));
        Catalog.Library sample=OtherTitles.library();
        org.json.JSONObject state=new org.json.JSONObject().put("role","host");
        org.json.JSONObject media=new org.json.JSONObject().put("id",8101);
        state.put("items",new org.json.JSONArray().put(media)).put("members",1);
        assertFalse(NativeCast.connected(state)); // Local Share
        media.put("castAt",0);
        assertTrue(NativeCast.connected(state));
        assertFalse(NativeCast.connected(state.put("members",0)));
        assertTrue(NativeCast.connected(state.put("role","guest")));
        assertFalse(NativeCast.connected(state.put("connecting",true)));
        device.runOnMainSync(()->{
            activity.library=sample;
            ((HomeScreen)find(v->v instanceof HomeScreen)).open(sample.rows.get(0));
        });
        waitFor("native title",()->find(v->v instanceof Details&&v.getHeight()>0)!=null);
        View detail=main(()->find(v->v instanceof Details));
        waitFor("native movie and series shelves",()->find(detail,v->"Movies".equals(text(v))&&v.getWidth()>0)!=null
                &&find(detail,v->"Series".equals(text(v))&&v.getWidth()>0)!=null);
        android.widget.ScrollView sheet=main(()->(android.widget.ScrollView)find(detail,v->v instanceof android.widget.ScrollView));
        View movies=main(()->find(detail,v->"Movies".equals(text(v))));
        View recommendations=main(()->find(detail,v->"Recommend".equals(text(v))));
        assertNotNull(recommendations);
        waitFor("Recommend directly below controls",()->{
            int[] top=new int[2],heading=new int[2];
            sheet.getLocationInWindow(top);
            recommendations.getLocationInWindow(heading);
            return sheet.getScrollY()==0&&heading[1]>top[1]&&heading[1]<top[1]+sheet.getHeight();
        });
        device.runOnMainSync(()->sheet.scrollTo(0,sheet.getHeight()/4));
        waitFor("Movies visible after scrolling",()->movies.getGlobalVisibleRect(new android.graphics.Rect()));
        device.runOnMainSync(()->sheet.scrollTo(0,sheet.getChildAt(0).getHeight()));
        View back=main(()->find(detail,v->"Close details".equals(text(v))));
        if (back!=null) {
            waitFor("portrait controls scroll with the title",()->{
                android.graphics.Rect visible=new android.graphics.Rect();
                return !back.getGlobalVisibleRect(visible)||sheet.getScrollY()<back.getHeight();
            });
        }
        View series=main(()->find(detail,v->v.isClickable()&&"Info · Last Tide".equals(text(v))));
        assertNotNull(series);
        assertNotNull(main(()->find(detail,v->v.isClickable()&&"Watch · Last Tide".equals(text(v)))));
        assertNull(main(()->find(detail,v->v.isClickable()&&"Info · Detour".equals(text(v)))));
        if("1".equals(InstrumentationRegistry.getArguments().getString("capture"))){
            SystemClock.sleep(700);
            android.util.Log.i("OPChecks","native other-native");
            SystemClock.sleep(2500);
        }
        assertTrue(main(series::performClick));
        waitFor("series",()->find(v->"Last Tide".equalsIgnoreCase(text(v)))!=null);
        assertNotNull(main(()->find(v->v.isClickable()&&"Info · Detour".equals(text(v)))));
        assertNull(main(()->activity.player));
    }

    @Test public void nativeAddShareAndCastHaveDistinctMenus() {
        press("Add video");
        waitFor("add menu", () -> activity.prompt!=null &&
                find(activity.prompt,v -> "Find movies & series".equals(text(v)))!=null);
        assertNull(main(() -> find(activity.prompt,v -> "Local Share".equals(text(v)) || "Watch Party".equals(text(v)))));
        device.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
        waitFor("add closed", () -> activity.prompt==null);
        press("Share");
        waitFor("share menu", () -> activity.prompt!=null &&
                find(activity.prompt,v -> "Local Share".equals(text(v)))!=null);
        assertNotNull(main(() -> find(activity.prompt,v -> "Watch Party".equals(text(v)))));
        assertNull(main(() -> find(activity.prompt,v -> "Add folder".equals(text(v)))));
        device.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
        waitFor("share closed", () -> activity.prompt==null);
        press("Cast");
        waitFor("cast menu", () -> activity.prompt!=null &&
                find(activity.prompt,v -> "Built-in Cast".equals(text(v)))!=null);
        assertNotNull(main(() -> find(activity.prompt,v -> "Cast a title".equals(text(v)))));
        assertNotNull(main(() -> find(activity.prompt,v -> "Device Cast".equals(text(v)))));
        assertFalse(main(() -> activity.server.engaged()));
        assertTrue(main(() -> find(activity.prompt,v -> "Receive Cast".contentEquals(
                String.valueOf(v.getContentDescription()))).performClick()));
        waitFor("receiver menu", () -> activity.prompt!=null &&
                find(activity.prompt,v -> "Video & audio".equals(text(v)))!=null);
        assertNotNull(main(() -> find(activity.prompt,v -> "Audio only".equals(text(v)))));
        assertNull(main(() -> find(activity.prompt,v -> "Device Cast".equals(text(v)))));
        device.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
        waitFor("cast closed", () -> activity.prompt==null);
        assertFalse(main(() -> activity.server.engaged()));
    }

    @Test public void pairCodePreservesZeroesAndRequiresEightDigits() {
        java.util.concurrent.atomic.AtomicReference<String> result=new java.util.concurrent.atomic.AtomicReference<>();
        device.runOnMainSync(()->AppPrompt.castCode(activity,"Test screen",result::set));
        waitFor("pairing code",()->activity.prompt!=null && activity.prompt.isShown()
                && activity.prompt.hasWindowFocus());
        android.widget.EditText input=(android.widget.EditText)main(()->find(activity.prompt,v->v instanceof android.widget.EditText));
        View connect=main(()->find(activity.prompt,v->text(v).equals("Connect")));
        assertNotNull(input);
        assertNotNull(connect);
        assertFalse(main(connect::isEnabled));
        if(Options.television(activity)){
            assertTrue(main(()->find(activity.prompt,v->text(v).equals("3")).performClick()));
            assertEquals("3",main(()->input.getText().toString()));
            assertTrue(main(()->find(activity.prompt,v->text(v).equals("Clear")).performClick()));
            for(int n=0;n<7;n++)device.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_0+n);
        }else device.runOnMainSync(()->input.setText("0123456"));
        assertEquals("0123456",main(()->input.getText().toString()));
        assertFalse(main(connect::isEnabled));
        assertNull(result.get());
        device.runOnMainSync(()->input.append("78"));
        assertEquals("01234567",main(()->input.getText().toString()));
        assertTrue(main(connect::isEnabled));
        assertTrue(main(connect::performClick));
        waitFor("pair submitted",()->activity.prompt==null && result.get()!=null);
        assertEquals("01234567",result.get());
        assertEquals("",main(()->input.getText().toString()));
    }

    @Test public void dialogsOnlyRunExplicitActions() {
        java.util.concurrent.atomic.AtomicInteger accepted = new java.util.concurrent.atomic.AtomicInteger();
        Runnable offer = () -> AppPrompt.findVideos(activity, accepted::incrementAndGet);
        device.runOnMainSync(offer);
        waitFor("Find videos prompt", () -> activity.prompt != null && activity.prompt.getWidth() > 0);
        View accept = main(() -> find(activity.prompt, v -> text(v).equals("Find videos")));
        View cancel = main(() -> find(activity.prompt, v -> text(v).equals("Not now")));
        assertNotNull(accept);
        assertNotNull(cancel);
        assertNotNull(main(() -> find(activity.prompt, v -> text(v).equals("Scan this device for videos?"))));
        assertTrue(main(() -> accept.getHeight() >= activity.prompt.dp(48)));
        assertTrue("Discovery must sit at the bottom with vertically stacked buttons", main(() -> {
            AppPrompt prompt = activity.prompt;
            View sheet = prompt.getChildAt(0);
            return sheet.getBottom() == prompt.getHeight() - prompt.getPaddingBottom()
                    && prompt.getPaddingBottom() <= prompt.dp(36)
                    && accept.getBottom() < cancel.getTop();
        }));
        assertTrue(main(cancel::performClick));
        waitFor("dismissed prompt", () -> activity.prompt == null);
        assertEquals(0, accepted.get());
        device.runOnMainSync(offer);
        waitFor("second prompt", () -> activity.prompt != null && activity.prompt.isShown());
        device.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
        waitFor("back dismisses", () -> activity.prompt == null);
        assertFalse("Back closed Home with a prompt open",main(()->activity.isFinishing()||activity.isDestroyed()));
        assertEquals(0, accepted.get());
        device.runOnMainSync(offer);
        waitFor("third prompt", () -> activity.prompt != null && activity.prompt.isShown());
        device.runOnMainSync(() -> {
            View confirm = find(activity.prompt, v -> text(v).equals("Find videos"));
            confirm.performClick();
            confirm.performClick();
        });
        waitFor("confirmed", () -> activity.prompt == null);
        assertEquals(1, accepted.get());
        assertFalse(activity.isFinishing());
    }

    @Test public void reducedDiscoveryMotionAndReplacementNeverStartAnOldScan() {
        android.content.SharedPreferences prefs = Options.store(activity);
        int before = prefs.getInt("motion", 0);
        java.util.concurrent.atomic.AtomicInteger accepted = new java.util.concurrent.atomic.AtomicInteger();
        try {
            for (int level : new int[]{1, 2}) {
                prefs.edit().putInt("motion", level).apply();
                device.runOnMainSync(() -> AppPrompt.findVideos(activity, accepted::incrementAndGet));
                waitFor("motion preference", () -> activity.prompt != null && activity.prompt.getWidth() > 0);
                assertEquals(0f, (float) main(() -> activity.prompt.getChildAt(0).getTranslationY()), 0f);
                if (level == 2) assertEquals(1f, (float) main(() -> activity.prompt.getChildAt(0).getAlpha()), 0f);
                device.runOnMainSync(() -> activity.prompt.performClick());
                waitFor("backdrop dismisses", () -> activity.prompt == null);
            }
            prefs.edit().putInt("motion", 0).apply();
            device.runOnMainSync(() -> AppPrompt.findVideos(activity, accepted::incrementAndGet));
            waitFor("sheet settled", () -> activity.prompt != null && activity.prompt.getWidth() > 0
                    && activity.prompt.getChildAt(0).getAlpha() == 1f);
            device.runOnMainSync(() -> {
                AppPrompt old = activity.prompt;
                AppPrompt.findVideos(activity, accepted::incrementAndGet);
                find(old, v -> text(v).equals("Find videos")).performClick();
            });
            waitFor("new sheet", () -> activity.prompt != null && activity.prompt.getWidth() > 0);
            device.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
            waitFor("closed replacement", () -> activity.prompt == null);
            assertEquals(0, accepted.get());
        } finally {
            prefs.edit().putInt("motion", before).apply();
        }
    }

    @Test public void nativeRecoveryIsBoundedToARecentDependencyExit() {
        assumeTrue(android.os.Build.VERSION.SDK_INT>=30);
        int dependency = android.app.ApplicationExitInfo.REASON_DEPENDENCY_DIED;
        assertTrue(LocalInterface.recentDependencyFailure(dependency,0));
        assertTrue(LocalInterface.recentDependencyFailure(dependency,15*60_000L-1));
        assertFalse(LocalInterface.recentDependencyFailure(dependency,-1));
        assertFalse(LocalInterface.recentDependencyFailure(dependency,15*60_000L));
        assertFalse(LocalInterface.recentDependencyFailure(android.app.ApplicationExitInfo.REASON_USER_REQUESTED,1));
    }

    @Test public void phoneDiscoverySwipeNeverGrantsAccess() {
        assumeTrue(!Options.television(activity));
        java.util.concurrent.atomic.AtomicInteger accepted = new java.util.concurrent.atomic.AtomicInteger();
        device.runOnMainSync(() -> AppPrompt.findVideos(activity, accepted::incrementAndGet));
        waitFor("discovery sheet", () -> activity.prompt != null && activity.prompt.getWidth()>0
                && activity.prompt.getChildAt(0).getAlpha()==1f);
        int[] position = main(() -> {
            View sheet=activity.prompt.getChildAt(0);
            int[] at=new int[2];
            sheet.getLocationOnScreen(at);
            return new int[]{at[0]+sheet.getWidth()/2,at[1]+activity.prompt.dp(12),activity.prompt.dp(1)};
        });
        swipeFrom(position, 27, 0);
        waitFor("short drag returns", () -> activity.prompt!=null
                && activity.prompt.getChildAt(0).getTranslationY()==0f);
        swipeFrom(position, 0, 30);
        waitFor("short downward drag returns", () -> activity.prompt!=null
                && activity.prompt.getChildAt(0).getTranslationY()==0f);
        swipeFrom(position, 0, 114);
        waitFor("swipe dismissal", () -> activity.prompt==null);
        assertEquals(0,accepted.get());
        assertFalse(activity.isFinishing());
    }

    private void swipeFrom(int[] start, int dx, int dy) {
        long down=SystemClock.uptimeMillis();
        for(int i=0;i<=8;i++){
            int action=i==0?android.view.MotionEvent.ACTION_DOWN:i==8?
                    android.view.MotionEvent.ACTION_UP:android.view.MotionEvent.ACTION_MOVE;
            android.view.MotionEvent event=android.view.MotionEvent.obtain(down,SystemClock.uptimeMillis(),action,
                    start[0]+dx*start[2]*i/8f,start[1]+dy*start[2]*i/8f,0);
            event.setSource(android.view.InputDevice.SOURCE_TOUCHSCREEN);
            try { device.sendPointerSync(event); } finally { event.recycle(); }
            SystemClock.sleep(18);
        }
        device.waitForIdleSync();
    }

    @Test public void nativeStreamAndPictureOptionsOpenWithoutStartingANetworkSession(){
        device.runOnMainSync(()->{
            PreferencesModel model=new PreferencesModel(false);
            assertTrue(model.save(activity,"advancedBrightness",1));
            assertTrue(model.save(activity,"boostSound",1));
            assertTrue(model.save(activity,"streamRam",0));
            assertTrue(model.save(activity,"streamDisk",1));
            assertTrue(PictureFilter.selected(activity).advanced);
            assertEquals(15, Options.lightFlags(activity));
            assertTrue(model.save(activity,"lightShadows",0));
            assertTrue(model.save(activity,"lightHdr",1));
            assertEquals(29, Options.lightFlags(activity));
            assertTrue(model.save(activity,"lightShadows",1));
            assertTrue(model.save(activity,"lightHdr",0));
            new Options(activity,()->{});
            assertTrue(Options.enabled(activity,"boostSound",false));
            assertFalse(Options.enabled(activity,"streamRam",true));
            assertTrue(Options.enabled(activity,"streamDisk",false));
            assertFalse(model.save(activity,"boostSound",2));
            model.save(activity,"advancedBrightness",0);
            model.save(activity,"boostSound",0);
            model.save(activity,"streamRam",1);
            model.save(activity,"streamDisk",0);
            activity.torrent.openNative(0);
        });
        waitFor("Native Stream picker",()->activity.prompt!=null);
        device.runOnMainSync(()->{
            assertNotNull(activity.prompt);
            assertFalse(activity.torrent.playing());
            activity.prompt.dismiss();
            assertFalse(activity.server.engaged());
        });
    }

    @Test public void nativeChoicesKeepSelectionsAndUseOneAction() {
        java.util.concurrent.atomic.AtomicInteger result = new java.util.concurrent.atomic.AtomicInteger(-1);
        java.util.concurrent.atomic.AtomicInteger dismissed = new java.util.concurrent.atomic.AtomicInteger();
        device.runOnMainSync(() -> AppPrompt.choose(activity, "Playback speed", Options.SPEEDS, 2,
                result::set, dismissed::incrementAndGet));
        waitFor("current speed", () -> activity.prompt != null &&
                find(activity.prompt, v -> text(v).contains("✓") && text(v).endsWith("1×")) != null);
        device.runOnMainSync(() -> {
            android.widget.ListView list = (android.widget.ListView) find(activity.prompt, v -> v instanceof android.widget.ListView);
            list.performItemClick(list.getChildAt(0), 0, 0);
        });
        waitFor("list closed", () -> activity.prompt == null);
        assertEquals(0, result.get());
        assertEquals(1, dismissed.get());
    }

    @Test public void compatibilityBundleCoversTheStockAndroid7Engine() {
        assertFalse(LocalInterface.supportedAgent("Chrome/51.0"));
        assertTrue(LocalInterface.supportedAgent("Android 7.0 Chrome/52.0.2743.98 Mobile"));
        assertTrue(LocalInterface.supportedAgent("Chrome/80.0"));
        assertTrue(LocalInterface.supportedAgent("Chrome/121.0 Mobile"));
        assertTrue(LocalInterface.supportedAgent("Unknown WebView"));
        String id="01234567-abcd-4321-a000-000000000000";
        assertTrue(LocalInterface.localObjectUrl(android.net.Uri.parse("blob:https://appassets.androidplatform.net/"+id)));
        assertFalse(LocalInterface.localObjectUrl(android.net.Uri.parse("https://appassets.androidplatform.net/"+id)));
        assertFalse(LocalInterface.localObjectUrl(android.net.Uri.parse("blob:https://example.org/"+id)));
        assertFalse(LocalInterface.localObjectUrl(android.net.Uri.parse("blob:https://appassets.androidplatform.net/card")));
    }

    private Player player() {
        PlayerView video = (PlayerView) find(v -> v instanceof PlayerView);
        return video == null ? null : video.getPlayer();
    }

    private boolean hasCaption(String fragment) {
        if (player() == null) return false;
        PlayerScreen screen = (PlayerScreen) find(v -> v instanceof PlayerScreen);
        for (Cue cue : screen.activeCues()) {
            if (cue.text != null && cue.text.toString().contains(fragment)) return true;
        }
        return false;
    }

    private void position(long ms) {
        device.runOnMainSync(() -> { player().seekTo(ms); player().play(); });
        waitFor("playback after seek", () -> player() != null && player().isPlaying()
                && player().getCurrentPosition() > ms + 650);
    }

    private void select(String track, String expected) {
        device.runOnMainSync(() -> player().pause());
        press("Subtitles");
        press(track);
        position(600);
        waitFor(track + " text", () -> hasCaption(expected));
        position(27_000);
        waitFor(track + " text after seek", () -> hasCaption(expected));
    }


    @Test public void previewAndBoostDoNotReplaceHistory() {
        assumeTrue("OPTests".equals(InstrumentationRegistry.getArguments().getString("fixture")));
        Catalog.Video sample = main(() -> {
            for (Catalog.Video video : activity.library.videos) {
                if (video.name.equals("Coast.S01E01.mp4") && video.uri.toString().contains("OPTests")) return video;
            }
            return null;
        });
        assertNotNull(sample);
        device.runOnMainSync(() -> activity.preview(sample));
        waitFor("automatic preview",30_000,() -> player()!=null && player().isPlaying() && player().getCurrentPosition()>1000);
        waitFor("preview audio",this::audioOutput);
        assertTrue(main(() -> player().getVolume()>0));
        device.runOnMainSync(()->activity.player.previewSound(false));
        assertEquals(0f,(float)main(()->player().getVolume()),0f);
        device.runOnMainSync(()->activity.player.previewSound(true));
        assertTrue(main(() -> player().getVolume()>0));
        device.runOnMainSync(activity::closePlayer);
        waitFor("home after preview",() -> find(v -> "Home".equals(text(v))) != null);
        assertEquals(sample.position, (long)main(() -> activity.library.find(sample.id).position));
        device.runOnMainSync(() -> activity.restart(sample));
        waitFor("full video",30_000,() -> player()!=null && player().isPlaying() && player().isCurrentMediaItemSeekable());
        float speed = main(() -> player().getPlaybackParameters().speed);
        device.runOnMainSync(() -> player().pause());
        PlayerScreen target = main(() -> (PlayerScreen)find(v -> v instanceof PlayerScreen));
        assertTrue(main(target::performLongClick));
        waitFor("2x playback", () -> player().isPlaying() && player().getPlaybackParameters().speed == 2f);
        device.runOnMainSync(() -> {
            long now = SystemClock.uptimeMillis();
            android.view.MotionEvent up = android.view.MotionEvent.obtain(now,now,android.view.MotionEvent.ACTION_UP,0,0,0);
            target.dispatchTouchEvent(up);
            up.recycle();
        });
        waitFor("normal speed and pause restored",() -> !player().getPlayWhenReady() && player().getPlaybackParameters().speed == speed);
    }

    private boolean audioOutput() {
        if (!(player() instanceof androidx.media3.exoplayer.ExoPlayer)) return false;
        androidx.media3.exoplayer.ExoPlayer exo = (androidx.media3.exoplayer.ExoPlayer)player();
        androidx.media3.exoplayer.DecoderCounters counters = exo.getAudioDecoderCounters();
        if (counters == null) return false;
        counters.ensureUpdated();
        return exo.isPlaying() && counters.renderedOutputBufferCount > 5;
    }

    @Test public void headphonePlaybackAndPoseTimeout() throws Exception {
        assumeTrue(!Options.television(activity));
        assumeTrue("Pass -e matrix Sound for headphone fixtures",
                "Sound".equals(InstrumentationRegistry.getArguments().getString("matrix")));
        Catalog.Video file=main(()->{
            for(Catalog.Video sample:activity.library.videos)if(sample.name.startsWith("Sound.S01E03") &&
                    sample.uri.toString().contains("OPTests"))return sample;
            return null;
        });
        assertNotNull(file);
        android.content.SharedPreferences prefs=Options.store(activity);
        int old=prefs.getInt("spatialMode",-1);
        try{
            for(int mode:new int[]{1,2}){
                prefs.edit().putInt("spatialMode",mode).apply();
                device.runOnMainSync(()->activity.restart(file));
                waitFor("headphone PCM",18_000,()->audioOutput() &&
                        activity.player.spatialAudio().startsWith("Fixed") &&
                        activity.player.audioOutput().contains("2 ch"));
                if(mode==2){
                    byte[] pose=java.nio.ByteBuffer.allocate(48).order(java.nio.ByteOrder.LITTLE_ENDIAN)
                            .putDouble(24,38.0).array();
                    java.net.DatagramPacket packet=new java.net.DatagramPacket(pose,pose.length,
                            java.net.InetAddress.getByName("127.0.0.1"),4242);
                    try(java.net.DatagramSocket sender=new java.net.DatagramSocket()){
                        for(int n=0;n<9;n++){sender.send(packet);SystemClock.sleep(35);}
                    }
                    assertTrue(main(()->activity.player.spatialAudio().startsWith("Head tracking")));
                    waitFor("fixed after expiry",()->activity.player.spatialAudio().startsWith("Fixed"));
                    assertTrue(main(this::audioOutput));
                }
                device.runOnMainSync(activity::closePlayer);
                waitFor("player closed",()->activity.player==null);
            }
        }finally{
            if(old<0)prefs.edit().remove("spatialMode").apply();
            else prefs.edit().putInt("spatialMode",old).apply();
        }
    }
    /** Optional six-second CFR fixtures. Sample the media and monotonic clocks immediately
     * before each SurfaceView submission. The panel can present a different cadence. */
    @Test public void sourceFrameTiming() {
        assumeTrue("Pass -e frames OPFrames with the generated frame fixtures",
                "OPFrames".equals(InstrumentationRegistry.getArguments().getString("frames")));
        android.content.SharedPreferences prefs=Options.store(activity);
        int saved=prefs.getInt("frameTiming",-1);
        RefreshRate refresh=main(()->new RefreshRate(activity));
        android.view.SurfaceView surface=main(()->{
            android.view.SurfaceView view=new android.view.SurfaceView(activity);
            activity.setContentView(view);
            return view;
        });
        try {
            waitFor("frame test surface",()->surface.getHolder().getSurface().isValid());
            prefs.edit().putInt("frameTiming",Options.KEEP_FRAMES).apply();
            for (int rate : new int[]{60,120}) {
                java.io.File file=new java.io.File(activity.getFilesDir(),"OPFrames/"+rate+".mp4");
                assertTrue("Missing "+file.getName(),file.isFile());
                Playback factory=main(()->new Playback(activity));
                androidx.media3.exoplayer.ExoPlayer exo=main(()->factory.create(activity,false));
                // Keep logging, allocation and sorting out of the playback callback.
                long[] timestamps=new long[rate*6],wall=new long[rate*6];
                java.util.concurrent.atomic.AtomicInteger submitted=new java.util.concurrent.atomic.AtomicInteger();
                try {
                    long started=SystemClock.elapsedRealtime();
                    device.runOnMainSync(()->{
                        exo.setVolume(0);
                        refresh.match(rate);
                        exo.setVideoSurfaceView(surface);
                        exo.setVideoFrameMetadataListener((pts,release,format,media)->{
                            long now=SystemClock.elapsedRealtimeNanos();
                            int i=submitted.get();
                            if(i<wall.length){
                                wall[i]=now;
                                timestamps[i]=pts;
                            }
                            submitted.incrementAndGet();
                        });
                        exo.setMediaItem(androidx.media3.common.MediaItem.fromUri(android.net.Uri.fromFile(file)));
                        exo.prepare();
                        exo.play();
                    });
                    waitFor("first second at "+rate+" fps",20_000,()->submitted.get()>=rate || exo.getPlayerError()!=null);
                    String display=main(()->{
                        android.view.Display screen=surface.getDisplay();
                        return screen==null?"unknown":String.format(java.util.Locale.ROOT,
                                "%.2f Hz (mode %.2f Hz)",screen.getRefreshRate(),screen.getMode().getRefreshRate());
                    });
                    waitFor("source "+rate+" fps",30_000,()->exo.getPlaybackState()==Player.STATE_ENDED || exo.getPlayerError()!=null);
                    assertNull("Video error",main(exo::getPlayerError));
                    assertEquals("Keep every frame",factory.frameTiming());
                    androidx.media3.exoplayer.DecoderCounters counters=main(exo::getVideoDecoderCounters);
                    assertNotNull(counters);
                    counters.ensureUpdated();
                    assertEquals("Metadata callbacks at "+rate+" fps",wall.length,submitted.get());
                    long elapsed=wall[wall.length-1]-wall[0];
                    assertTrue("Missing elapsed time",elapsed>0);
                    long[] gaps=new long[wall.length-1];
                    int count=0;
                    for(int i=1;i<wall.length;i++){
                        assertTrue("Monotonic clock went backwards",wall[i]>=wall[i-1]);
                        if(wall[i-1]-wall[0]>=1_000_000_000L)gaps[count++]=wall[i]-wall[i-1];
                    }
                    assertTrue("No steady frame intervals",count>0);
                    java.util.Arrays.sort(gaps,0,count);
                    double p95=gaps[(int)Math.ceil(.95*count)-1]/1e6;
                    double peak=gaps[count-1]/1e6;
                    double observed=(wall.length-1)*1e9/elapsed;
                    android.util.Log.i("OpenPlayerTest","Frames "+rate+" fps, input "+counters.queuedInputBufferCount
                            +", rendered "+counters.renderedOutputBufferCount+", PTS "+submitted.get()
                            +", dropped "+counters.droppedBufferCount+", skipped "+counters.skippedOutputBufferCount
                            +", display "+display+", first to last "+elapsed/1_000_000+" ms"
                            +", total "+(SystemClock.elapsedRealtime()-started)+" ms"
                            +String.format(java.util.Locale.ROOT,", observed %.2f fps, steady p95 %.2f ms, max %.2f ms",
                                    observed,p95,peak));
                    String limit=InstrumentationRegistry.getArguments().getString("maxSteadyGapMs");
                    if(limit!=null)assertTrue("Steady gap at "+rate+" fps reached "+peak+" ms",
                            peak<=Double.parseDouble(limit));
                    assertEquals(0,counters.droppedBufferCount);
                    assertEquals(0,counters.skippedOutputBufferCount);
                    assertEquals(0,counters.droppedToKeyframeCount);
                    assertEquals(rate*6,counters.renderedOutputBufferCount);
                    long first=timestamps[0];
                    for(int i=0;i<timestamps.length;i++){
                        long error=Math.abs(timestamps[i]-first-Math.round(i*1_000_000.0/rate));
                        assertTrue("Unexpected timestamp at frame "+i+" by "+error+" us",error<=2);
                    }
                    assertTrue("No audio output",main(()->exo.getAudioDecoderCounters()!=null &&
                            exo.getAudioDecoderCounters().renderedOutputBufferCount>0));
                } finally {
                    device.runOnMainSync(exo::release);
                    factory.releasePose();
                }
            }
        } finally {
            device.runOnMainSync(refresh::reset);
            if(saved<0)prefs.edit().remove("frameTiming").apply();
            else prefs.edit().putInt("frameTiming",saved).apply();
        }
    }

    @Test public void platformSoundSettings() throws Exception {
        String tv=new PreferencesModel(true).get(activity).toString();
        String phone=new PreferencesModel(false).get(activity).toString();
        assertTrue(tv.contains("Surround sound") && tv.contains("HDMI passthrough"));
        assertFalse(tv.contains("Head tracking") || tv.contains("spatialMode") || tv.contains("spatial audio"));
        assertTrue(phone.contains("Head tracking") && phone.contains("Fixed"));
        assertFalse(phone.contains("tvSound"));
    }

    /** Synthetic 7.1 PCM tests the channel count accepted by the Android AudioTrack.
     * It is intentionally silent and does not claim to measure an attached receiver. */
    @Test public void pcmPlaybackRoutesTheSelectedChannels() throws Exception {
        // The APK variant defines the output choices, independently of
        // the emulator's screen orientation or its uiMode override.
        boolean tv=Options.television(activity);
        if(tv)assertEquals(3,Options.spatial(activity));
        String key=tv?"tvSound":"channels";
        android.content.SharedPreferences prefs=Options.store(activity);
        int saved=prefs.getInt(key,-1);
        java.io.File test=java.io.File.createTempFile("surround-",".wav",activity.getCacheDir());
        try {
            // 3 seconds of uncompressed 48 kHz 16-bit PCM with all eight channels.
            int size=48_000*8*2*3;
            java.nio.ByteBuffer header=java.nio.ByteBuffer.allocate(44).order(java.nio.ByteOrder.LITTLE_ENDIAN);
            header.putInt(0x46464952).putInt(36+size).putInt(0x45564157).putInt(0x20746d66)
                    .putInt(16).putShort((short)1).putShort((short)8).putInt(48000)
                    .putInt(48000*16).putShort((short)16).putShort((short)16).putInt(0x61746164).putInt(size);
            try(java.io.RandomAccessFile wav=new java.io.RandomAccessFile(test,"rw")){
                wav.write(header.array());
                wav.setLength(44+size);
            }
            for(int setting=1;setting<=3;setting++){
                prefs.edit().putInt(key,setting).apply();
                int target=Options.channelLimit(activity);
                assertEquals(new int[]{0,2,6,8}[setting],target);
                Playback factory=main(()->new Playback(activity));
                Signals events=new Signals();
                androidx.media3.exoplayer.ExoPlayer exo=main(()->factory.create(activity,false));
                try {
                    device.runOnMainSync(()->{
                        events.attach(exo);
                        exo.setVolume(0);
                        exo.setMediaItem(androidx.media3.common.MediaItem.fromUri(android.net.Uri.fromFile(test)));
                        exo.prepare();
                        exo.play();
                    });
                    waitFor("PCM output "+target, 12_000, () -> exo.getPlayerError()!=null ||
                            exo.getCurrentPosition()>=150 && !events.output().startsWith("Waiting"));
                    assertNull("PCM playback error",main(exo::getPlayerError));
                    String output=main(events::output);
                    android.util.Log.i("OpenPlayerTest","Surround input 8 ch, selected "+target+" ch, track "+output);
                    assertTrue(output,output.contains(target+" ch"));
                }finally{
                    device.runOnMainSync(exo::release);
                    factory.releasePose();
                }
            }
        } finally {
            if(saved<0)prefs.edit().remove(key).apply();
            else prefs.edit().putInt(key,saved).apply();
            if(!test.delete())test.deleteOnExit();
        }
    }

    @Test public void audioMatrix() {
        assumeTrue("Pass -e matrix Sound for the extra audio fixtures",
                "Sound".equals(InstrumentationRegistry.getArguments().getString("matrix")));
        java.util.List<Catalog.Video> samples = main(() -> new java.util.ArrayList<>(activity.library.videos));
        int count = 0;
        java.util.List<String> failed = new java.util.ArrayList<>();
        for (Catalog.Video sample : samples) {
            if (!sample.name.startsWith("Sound.S01E") || !sample.uri.toString().contains("OPTests")) continue;
            count++;
            device.runOnMainSync(() -> activity.restart(sample));
            try {
                waitFor("audio "+sample.name,18_000,() -> player()!=null &&
                        (player().getPlayerError()!=null || audioOutput()));
                boolean ok = main(this::audioOutput);
                if (!ok) failed.add(sample.name);
                android.util.Log.i("OpenPlayerTest",sample.name+" decoded="+ok);
            } catch (AssertionError timeout) {
                failed.add(sample.name);
                android.util.Log.e("OpenPlayerTest",sample.name+" no audio buffers");
            }
            device.runOnMainSync(activity::closePlayer);
            waitFor("home after "+sample.name,() -> find(v -> "Home".equals(text(v))) != null);
        }
        assertEquals("Import all generated Sound fixtures",9,count);
        assertTrue("Audio did not reach the sink for "+failed,failed.isEmpty());
    }

    @Test public void subtitlesAudioAndResume() throws Exception {
        assumeTrue("Pass -e fixture OPTests on a test device", "OPTests".equals(
                InstrumentationRegistry.getArguments().getString("fixture")));
        Catalog.Video sample = main(() -> {
            for (Catalog.Video video : activity.library.videos) {
                if (video.name.equals("Coast.S01E01.mp4") && video.uri.toString().contains("OPTests")) return video;
            }
            return null;
        });
        assertNotNull("Import the OPTests folder before running this test", sample);
        assertEquals(3, Catalog.captions(sample.id).length());
        assertEquals(2, main(() -> activity.library.next(sample.id)).episode);
        device.runOnMainSync(() -> activity.play(sample));
        // A cold emulator must also load Media3 and bring up its software codecs.
        waitFor("video and audio", 30_000, () -> player() != null &&
                (player().getPlaybackState() == Player.STATE_READY || player().getPlayerError() != null));
        assertNull("Media3 failed to prepare the fixture", main(() -> player().getPlayerError()));
        waitFor("decoded AAC",this::audioOutput);
        device.runOnMainSync(() -> player().setVolume(0));
        position(300);
        assertTrue(main(() -> player().getVideoSize().height > 0));
        select("Tamil", "கடல்");
        select("Sinhala", "මුහුද");
        select("Hindi", "समंदर");
        device.runOnMainSync(() -> player().pause());
        press("Subtitles");
        press("+50 ms");
        assertNotNull(main(() -> find(v -> text(v).contains("+50 ms") && text(v).startsWith("Subtitle sync"))));
        press("Off");
        waitFor("captions off", () -> !player().getCurrentTracks().isTypeSelected(C.TRACK_TYPE_TEXT));
        int audioCount = main(() -> {
            int count = 0;
            for (Tracks.Group group : player().getCurrentTracks().getGroups()) {
                if (group.getType() == C.TRACK_TYPE_AUDIO) count += group.length;
            }
            return count;
        });
        assertTrue("Requires two audio tracks", audioCount >= 2);
        press("Audio");
        assertTrue(main(() -> {
            View other = find(v -> v.isClickable() && text(v).matches(".*[0-9]\\.[01].*") && !text(v).contains("✓"));
            return other != null && other.performClick();
        }));
        device.runOnMainSync(activity::closePlayer);
        waitFor("persisted position", () -> activity.library.find(sample.id).position >= 27000);
        device.runOnMainSync(() -> activity.play(activity.library.find(sample.id)));
        waitFor("resume", 30_000, () -> player() != null && player().isPlaying() && player().getCurrentPosition() >= 27000);
    }
}
