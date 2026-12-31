package org.openplayer.app;

import android.animation.ObjectAnimator;
import android.animation.PropertyValuesHolder;
import android.animation.StateListAnimator;
import android.animation.ValueAnimator;
import android.content.Context;
import android.os.Build;
import android.provider.Settings;
import android.view.View;
import android.view.animation.PathInterpolator;

/** The system animation setting takes priority over the app's motion preferences. */
final class DiscoveryMotion {
    private static final PathInterpolator ARRIVE = new PathInterpolator(.18f, .86f, .25f, 1f);
    private static final PathInterpolator LEAVE = new PathInterpolator(.4f, 0f, .7f, 1f);
    private final boolean tv, off, reduced;
    private final float speed;

    DiscoveryMotion(Context context, boolean television) {
        tv = television;
        int level = Options.index(context, "motion", 0, 3);
        speed = speed(context);
        off = !systemEnabled(context) || level == 2;
        reduced = off || level == 1 || Options.enabled(context, "low", false)
                || !Options.enabled(context, "smoothMotion", true);
    }

    static boolean systemEnabled(Context context) {
        return Build.VERSION.SDK_INT >= 26 ? ValueAnimator.areAnimatorsEnabled()
                : Settings.Global.getFloat(context.getContentResolver(), Settings.Global.ANIMATOR_DURATION_SCALE, 1f) > 0;
    }

    private static float speed(Context context) {
        int rate = Options.index(context, "motionSpeed", 1, 3);
        return rate == 0 ? 1.38f : rate == 2 ? .73f : 1f;
    }

    // Read at the point of interaction. Home stays alive while Settings changes.
    static int duration(Context context, int milliseconds) {
        if (Options.index(context,"motion",0,3) != 0 || Options.enabled(context,"low",false)
                || !systemEnabled(context)) return 0;
        return Math.round(milliseconds * speed(context));
    }

    long castDuration(){return reduced?0:duration(1160);}

    private long duration(int ms) {
        return Math.round(ms * speed);
    }

    void prepare(View sheet, int travel) {
        if (off) return;
        sheet.setAlpha(0f);
        if (!reduced) sheet.setTranslationY(travel);
    }

    void enter(View sheet) {
        if (off) return;
        sheet.animate().translationY(0).alpha(1f).setInterpolator(ARRIVE)
                .setDuration(reduced ? 120 : duration(tv ? 340 : 420)).start();
    }

    void settle(View sheet) {
        if (reduced) {
            sheet.setTranslationY(0);
            sheet.setAlpha(1);
            return;
        }
        sheet.animate().translationY(0).alpha(1f).setInterpolator(ARRIVE)
                .setDuration(duration(275)).start();
    }

    void leave(View sheet, int bottomInset, Runnable done) {
        sheet.animate().cancel();
        if (off || !sheet.isLaidOut() || sheet.getAlpha() == 0) {
            done.run();
            return;
        }
        float height = sheet.getHeight() + bottomInset;
        float remaining = Math.max(0f, 1f - sheet.getTranslationY() / height);
        // Continue from the finger's last position, including a drag interrupted by Back.
        float to = reduced ? sheet.getTranslationY() : tv ? height * .19f : height;
        sheet.animate().translationY(to).alpha(0f).setInterpolator(LEAVE)
                .setDuration(reduced ? 100 : duration(tv ? 180 : Math.round(110 + 140 * remaining)))
                .withEndAction(done).start();
    }

    void button(View view) {
        if (reduced) return;
        StateListAnimator states = new StateListAnimator();
        states.addState(new int[]{android.R.attr.state_pressed}, scale(view, .962f, 100));
        states.addState(new int[]{android.R.attr.state_focused}, scale(view, 1.025f, 220));
        states.addState(new int[]{android.R.attr.state_hovered}, scale(view, 1.012f, 180));
        states.addState(new int[]{}, scale(view, 1f, 215));
        view.setStateListAnimator(states);
    }

    private ObjectAnimator scale(View view, float factor, int ms) {
        ObjectAnimator animator = ObjectAnimator.ofPropertyValuesHolder(view,
                PropertyValuesHolder.ofFloat(View.SCALE_X, factor),
                PropertyValuesHolder.ofFloat(View.SCALE_Y, factor));
        animator.setInterpolator(ARRIVE);
        animator.setDuration(duration(ms));
        return animator;
    }
}
