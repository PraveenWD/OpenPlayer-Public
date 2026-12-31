package org.openplayer.app;

import static org.junit.Assert.*;

import android.graphics.Bitmap;
import android.graphics.Color;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import org.junit.Test;
import org.junit.runner.RunWith;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/** Synthetic cards exercise selection without storage access or a decoder. */
@RunWith(AndroidJUnit4.class)
public final class CoversTest {
    private interface Pixel {
        int value(int x, int y);
    }

    private static Bitmap image(Pixel pixel) {
        int[] pixels = new int[96 * 72];
        for (int i = 0; i < pixels.length; i++) {
            int v = pixel.value(i % 96, i / 96);
            pixels[i] = Color.rgb(v, v, v);
        }
        return Bitmap.createBitmap(pixels, 96, 72, Bitmap.Config.ARGB_8888);
    }

    @Test public void openingCardsAndFadesAreNotScenes() {
        assertEquals(0, Covers.frameScore(null));
        assertEquals(0, Covers.frameScore(image((x, y) -> 255)));
        assertEquals(0, Covers.frameScore(image((x, y) -> (x + y) % 25)));
        assertEquals(0, Covers.frameScore(image((x, y) -> y >= 14 && y < 58 ? 200 : 0)));
        assertEquals(0, Covers.frameScore(image((x, y) -> y % 8 < 2 && x % 4 != 0 ? 0 : 247)));
        Bitmap form = image((x, y) -> (x + y * 3) % 7 < 2 ? 30 : 180 + (x + y) % 40);
        assertTrue(Covers.frameScore(form) < Covers.GOOD);
        int smooth = Covers.frameScore(image((x, y) -> x * 2));
        assertTrue(smooth > 0 && smooth < Covers.GOOD);
        assertTrue(Covers.frameScore(image((x, y) -> 30 + (x * 7 + y * 11) % 185)) >= Covers.GOOD);
    }

    @Test public void stopsWhenClearAndHonoursLowMemoryLimit() {
        List<Long> seeks = new ArrayList<>();
        Bitmap blank = image((x, y) -> 255);
        Bitmap clear = image((x, y) -> 30 + (x * 7 + y * 11) % 185);
        Bitmap smooth = image((x, y) -> x * 2);
        assertSame(clear, Covers.bestFrame(100000, false, false, (at, timeout) -> {
            seeks.add(at);
            return at == 20000 ? blank : clear;
        }));
        assertEquals(Arrays.asList(20000L, 43000L), seeks);
        seeks.clear();
        assertSame(smooth, Covers.bestFrame(100000, true, true, (at, timeout) -> {
            seeks.add(at);
            return at == 36000 ? smooth : blank;
        }));
        assertEquals(Arrays.asList(36000L, 54000L), seeks);
        seeks.clear();
        assertNull(Covers.bestFrame(100000, false, false, (at, timeout) -> {
            seeks.add(at);
            return blank;
        }));
        assertEquals(Arrays.asList(20000L, 43000L, 64000L), seeks);
    }

    @Test public void failedRetryKeepsEarlierChoice() {
        Bitmap smooth = image((x, y) -> x * 2);
        List<Long> seeks = new ArrayList<>();
        assertSame(smooth, Covers.bestFrame(0, false, false, (at, timeout) -> {
            seeks.add(at);
            if (at < 0) return smooth;
            throw new java.io.IOException("decoder unavailable");
        }));
        assertEquals(Arrays.asList(-1L, 15000L), seeks);
    }
}
