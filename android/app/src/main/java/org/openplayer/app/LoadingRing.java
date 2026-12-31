package org.openplayer.app;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Shader;
import android.view.View;
import android.view.animation.AnimationUtils;

/** The same 48-unit fading arc as the embedded UI, for the native fallback. */
final class LoadingRing extends View {
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final boolean animate;

    LoadingRing(Context context) {
        super(context);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        animate = DiscoveryMotion.duration(context, 1100) > 0;
        int accent = MenuPanel.accentColor(context, Options.index(context, "theme", 2, 5));
        int rgb = accent & 0xffffff;
        paint.setStrokeCap(Paint.Cap.ROUND);
        paint.setStyle(Paint.Style.STROKE);
        paint.setStrokeWidth(2.5f);
        paint.setShader(new LinearGradient(0, 1.75f, 0, 46.25f,
                new int[]{accent, 0xb5000000 | rgb, 0x85000000 | rgb,
                        0x47000000 | rgb, 0x1f000000 | rgb, rgb},
                new float[]{0, .5f, .75f, .93f, .98f, 1}, Shader.TileMode.CLAMP));
    }

    @Override protected void onDraw(Canvas canvas) {
        float scale = Math.min(getWidth(), getHeight()) / 48f;
        canvas.translate(getWidth() / 2f, getHeight() / 2f);
        canvas.scale(scale, scale);
        if (animate && isShown() && getWindowVisibility() == VISIBLE) {
            canvas.rotate(AnimationUtils.currentAnimationTimeMillis() % 1100 * (360f / 1100));
            postInvalidateOnAnimation();
        }
        canvas.translate(-24, -24);
        canvas.drawArc(1.75f, 1.75f, 46.25f, 46.25f, 90, 180, false, paint);
    }
}
