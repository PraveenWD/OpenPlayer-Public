package org.openplayer.app;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.widget.SeekBar;

/** A fine rounded track with a much taller drag target. Touch, accessibility
 *  and remote input still use the platform SeekBar implementation. */
final class PlaybackRail extends SeekBar {
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final int fill;
    private final float scale;
    private final boolean slider;

    PlaybackRail(Context context, int color, boolean volume) {
        super(context);
        fill = color;
        slider = volume;
        scale = getResources().getDisplayMetrics().density;
        setMax(volume ? 100 : 10000);
        setKeyProgressIncrement(volume ? 5 : 100);
        setThumb(null);
        setBackground(null);
        setPadding((int)(6*scale),0,(int)(6*scale),0);
        setLayoutDirection(LAYOUT_DIRECTION_LTR);
    }

    @Override protected synchronized void onDraw(Canvas canvas) {
        float h = getHeight()/2f, left = getPaddingLeft(), right = getWidth()-getPaddingRight();
        float pos = left + (right-left) * getProgress() / getMax();
        boolean active = isPressed() || hasFocus();
        float r = (active ? 4 : fill == Theme.RED ? 1.7f : 2.7f)*scale;
        paint.setColor(fill == Theme.RED ? Theme.TRACK : 0x65ffffff);
        canvas.drawRoundRect(left,h-r,right,h+r,r,r,paint);
        paint.setColor(fill);
        if (pos > left) canvas.drawRoundRect(left,h-r,pos,h+r,r,r,paint);
        if (active || (fill == Theme.RED && !slider)) canvas.drawCircle(pos,h,(active ? 6 : 5)*scale,paint);
    }
}
