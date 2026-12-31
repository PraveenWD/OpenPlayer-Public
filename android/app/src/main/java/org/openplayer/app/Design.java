package org.openplayer.app;

import android.content.Context;
import android.content.res.Configuration;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.animation.PathInterpolator;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;

abstract class Design extends FrameLayout implements Theme {
    static final int NIGHT = BLACK, PAPER = OFF_WHITE, WHITE = TEXT, SECONDARY = TEXT_DIM;
    static final int SMOKE = 0xd7000000 | (CARD_HOVER & 0xffffff);
    static final int FILL = ViewGroup.LayoutParams.MATCH_PARENT, WRAP = ViewGroup.LayoutParams.WRAP_CONTENT;
    static final PathInterpolator EASE = new PathInterpolator(.2f, .82f, .28f, 1f);
    private static final PathInterpolator FOCUS_EASE = new PathInterpolator(.2f, .9f, .24f, 1.06f);
    final MainActivity host;
    final boolean tv;
    final float density;
    int width, height, gutter;
    boolean tall, compact;

    Design(MainActivity context) {
        super(context);
        host = context;
        density = getResources().getDisplayMetrics().density;
        tv = Options.television(context);
        setClipChildren(false);
        dimensions();
    }

    final void dimensions() {
        Configuration c = getResources().getConfiguration();
        width = c.screenWidthDp;
        height = c.screenHeightDp;
        tall = height > width;
        compact = width < 660 || height < 460;
        gutter = tv ? Math.max(30, width / 24) : tall ? 21 : Math.max(22, width / 24);
    }

    final int dp(float amount) { return Math.round(amount * density); }
    final int size(int amount) { return amount < 0 ? amount : dp(amount); }
    final int motionMs(int base) { return DiscoveryMotion.duration(host,base); }
    final boolean smoothMotion() {
        return Options.enabled(host,"smoothMotion",true) && motionMs(1)>0;
    }
    final int corners(int radius) { return Options.index(host,"corners",2,3)==1 ? 2 : radius; }

    final GradientDrawable rounded(int color, float radius, int border, float stroke) {
        GradientDrawable background = new GradientDrawable();
        background.setColor(color);
        background.setCornerRadius(dp(radius));
        if (stroke > 0) background.setStroke(Math.max(1, dp(stroke)), border);
        return background;
    }

    final void shade(FrameLayout parent, GradientDrawable.Orientation axis, int... colors) {
        View gradient = new View(host);
        gradient.setBackground(new GradientDrawable(axis, colors));
        parent.addView(gradient, new FrameLayout.LayoutParams(FILL, FILL));
    }

    final FrameLayout.LayoutParams place(int w, int h, int gravity, int left, int top, int right, int bottom) {
        FrameLayout.LayoutParams layout = new FrameLayout.LayoutParams(size(w), size(h), gravity);
        layout.setMargins(dp(left), dp(top), dp(right), dp(bottom));
        return layout;
    }

    final LinearLayout stack(boolean horizontal) {
        LinearLayout row = new LinearLayout(host);
        row.setOrientation(horizontal ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);
        row.setGravity(horizontal ? Gravity.CENTER_VERTICAL : Gravity.START);
        row.setClipChildren(false);
        row.setClipToPadding(false);
        return row;
    }

    final void put(LinearLayout row, View view, int w, int h, int gap, float weight) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(size(w), size(h), weight);
        if (row.getOrientation() == LinearLayout.HORIZONTAL) p.setMarginStart(dp(gap));
        else p.topMargin = dp(gap);
        row.addView(view, p);
    }

    final TextView label(String text, float sp, int color, boolean bold) {
        TextView view = new TextView(host);
        view.setText(text);
        view.setTextSize(sp);
        view.setTypeface(Typeface.create(bold ? "sans-serif-medium" : "sans-serif", Typeface.NORMAL));
        view.setTextColor(color);
        view.setIncludeFontPadding(false);
        view.setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
        view.setEllipsize(TextUtils.TruncateAt.END);
        view.setMaxLines(1);
        return view;
    }

    private void buttonSurface(View view, float radius, int color, boolean focused) {
        int border = focused ? (color==PAPER || color==WHITE ? 0xffff973f : WHITE) : Color.TRANSPARENT;
        int normal = focused && color == Color.TRANSPARENT ? 0x28ffffff : color;
        int over = color == RED ? RED_HOVER : color == PAPER ? TEXT_DIM : CARD_HOVER;
        float line = focused ? 2 : 0;
        android.graphics.drawable.StateListDrawable states = new android.graphics.drawable.StateListDrawable();
        states.addState(new int[]{android.R.attr.state_pressed}, rounded(over,radius,border,line));
        states.addState(new int[]{android.R.attr.state_hovered}, rounded(over,radius,border,line));
        states.addState(new int[]{}, rounded(normal,radius,border,line));
        view.setBackground(states);
    }

    final void interactive(View view, Runnable action, float radius, int background, float zoom) {
        view.setClickable(true);
        view.setFocusable(true);
        if (android.os.Build.VERSION.SDK_INT >= 26) view.setDefaultFocusHighlightEnabled(false);
        buttonSurface(view,radius,background,false);
        view.setOnClickListener(v -> {
            pressFeedback(v);
            host.fromButton(v,action);
        });
        view.setOnFocusChangeListener((v, focused) -> {
            focusFeedback(v,focused,zoom);
            buttonSurface(v,radius,background,focused);
        });
    }

    final void pressFeedback(View view) {
        int duration = motionMs(300);
        if (duration == 0 || !Options.enabled(host,"smoothMotion",true)) return;
        view.setAlpha(.72f);
        view.animate().alpha(1f).setInterpolator(EASE).setDuration(duration).start();
    }

    final void focusFeedback(View view,boolean focused,float zoom) {
        int duration = motionMs(focused ? 240 : 180);
        if (duration == 0 || !Options.enabled(host,"smoothMotion",true)) {
            view.animate().cancel();
            // An icon without a background still needs a visible remote focus cue.
            float scale = focused && view instanceof Glyph && view.getBackground() == null ? zoom : 1f;
            view.setScaleX(scale);
            view.setScaleY(scale);
            view.setAlpha(1f);
            view.setTranslationZ(0);
            return;
        }
        view.animate().scaleX(focused ? zoom : 1f).scaleY(focused ? zoom : 1f)
                .translationZ(focused ? dp(5) : 0)
                .setDuration(duration).setInterpolator(focused ? FOCUS_EASE : EASE).start();
    }

    final TextView button(String text, boolean primary, Runnable action) {
        TextView button = label(text, compact ? 14 : 16, primary ? NIGHT : WHITE, true);
        button.setGravity(Gravity.CENTER);
        button.setPadding(dp(compact ? 13 : 19), 0, dp(compact ? 13 : 19), 0);
        interactive(button, action, corners(25), primary ? PAPER : SMOKE, 1.04f);
        return button;
    }

    final Glyph glyph(String icon, String description, Runnable action) {
        Glyph view = new Glyph(host, icon);
        view.setContentDescription(description);
        interactive(view, action, 32, Color.TRANSPARENT, 1.09f);
        return view;
    }

    /** Original line icons in a 24-unit coordinate system. */
    static final class Glyph extends View {
        private String name;
        private int tint = WHITE;
        void tint(int color) { tint = color; invalidate(); }
        private final Paint pen = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();

        Glyph(Context context, String value) {
            super(context);
            name = value;
            pen.setStrokeCap(Paint.Cap.ROUND);
            pen.setStrokeJoin(Paint.Join.ROUND);
            pen.setStrokeWidth(1.8f);
        }

        void update(String value, String description) {
            if (name.equals(value) && description.contentEquals(String.valueOf(getContentDescription()))) return;
            name = value;
            setContentDescription(description);
            invalidate();
        }

        @Override protected void onDraw(Canvas c) {
            float extent = Math.min(getWidth(), getHeight());
            c.translate(getWidth() / 2f, getHeight() / 2f);
            c.scale(extent / 47f, extent / 47f);
            c.translate(-12, -12);
            pen.setColor(tint);
            pen.setStyle(Paint.Style.STROKE);
            path.reset();
            switch (name) {
                case "waiting": return;
                case "find":
                case "stream":
                    if ("find".equals(name)) {
                        path.moveTo(3,9);path.lineTo(3,6);path.quadTo(3,3,6,3);path.lineTo(9,3);
                        for(int i=0;i<4;i++){ c.drawPath(path,pen);c.rotate(90f,12,12); }
                    } else {
                        c.drawArc(3,3,21,21,129,102,false,pen);
                        c.drawArc(3,3,21,21,-51,102,false,pen);
                    }
                    pen.setStyle(Paint.Style.FILL);
                    path.reset();path.moveTo(9,7);path.lineTo(17,12);path.lineTo(9,17);path.close();c.drawPath(path,pen);
                    break;
                case "menu":
                    c.drawLine(3,6,21,6,pen); c.drawLine(3,12,21,12,pen); c.drawLine(3,18,21,18,pen);
                    break;
                case "sun":
                    c.drawCircle(12,12,4.3f,pen);
                    for(int n=0;n<8;n++){c.drawLine(12,1,12,4,pen);c.rotate(45f,12,12);}
                    break;
                case "cast":
                    path.moveTo(2,8);path.lineTo(2,4);path.lineTo(22,4);path.lineTo(22,20);path.lineTo(15,20);
                    c.drawPath(path,pen);c.drawArc(-8,10,12,30,-90,90,false,pen);c.drawArc(-4,14,8,26,-90,90,false,pen);
                    pen.setStyle(Paint.Style.FILL);c.drawCircle(3,19,1.65f,pen);
                    break;
                case "folder":
                    path.moveTo(2,6);path.quadTo(2,4,4,4);path.lineTo(9,4);path.lineTo(12,7);
                    path.lineTo(20,7);path.quadTo(22,7,22,9);path.lineTo(22,18);path.quadTo(22,20,20,20);
                    path.lineTo(4,20);path.quadTo(2,20,2,18);path.close();c.drawPath(path,pen);
                    break;
                case "network":
                    c.drawRoundRect(2,3,22,16,2,2,pen);
                    path.moveTo(12,16);path.lineTo(7,21);path.lineTo(17,21);path.close();c.drawPath(path,pen);
                    break;
                case "down":
                    path.moveTo(5,9);path.lineTo(12,16);path.lineTo(19,9);c.drawPath(path,pen);
                    break;
                case "right":
                    path.moveTo(9,4);path.lineTo(17,12);path.lineTo(9,20);c.drawPath(path,pen);
                    break;
                case "pip":
                    c.drawRoundRect(1,4,23,20,3,3,pen);
                    pen.setStyle(Paint.Style.FILL);
                    c.drawRoundRect(11,11,21,18,1,1,pen);
                    break;
                case "share":
                    c.drawLine(7.9f,10.7f,16.1f,6.3f,pen);
                    c.drawLine(7.9f,13.3f,16.1f,17.7f,pen);
                    c.drawCircle(5.4f,12,2.8f,pen);
                    c.drawCircle(18.6f,5,2.8f,pen);
                    c.drawCircle(18.6f,19,2.8f,pen);
                    break;
                case "volume":
                case "muted":
                    path.moveTo(1,9); path.lineTo(5,9); path.lineTo(11,3);
                    path.lineTo(11,21); path.lineTo(5,15); path.lineTo(1,15); path.close();
                    pen.setStyle(Paint.Style.FILL); c.drawPath(path,pen); pen.setStyle(Paint.Style.STROKE);
                    if ("muted".equals(name)) {
                        c.drawLine(15,9,21,15,pen); c.drawLine(15,15,21,9,pen);
                    } else {
                        c.drawArc(7,7,17,17,-48,96,false,pen);
                        c.drawArc(3,2,23,22,-48,96,false,pen);
                    }
                    break;
                case "wave":
                    for (int i=0;i<7;i++) {
                        int height = i == 3 ? 10 : (i == 0 || i == 6 ? 2 : i % 2 == 0 ? 5 : 7);
                        c.drawLine(3+i*3,12-height,3+i*3,12+height,pen);
                    }
                    break;
                case "speed":
                    c.drawCircle(12,12,10,pen);
                    for (int i=0;i<8;i++) { c.drawLine(12,5,12,6,pen); c.rotate(45,12,12); }
                    c.drawLine(12,12,17,7,pen); c.drawCircle(12,12,1,pen);
                    break;
                case "locked":
                case "unlocked":
                    c.drawRoundRect(5,10,19,21,2,2,pen);
                    c.drawArc(8,2,16,10,180,180,false,pen);
                    c.drawLine(8,6,8,10,pen); c.drawLine(16,6,16,"locked".equals(name) ? 10 : 7,pen);
                    c.drawLine(12,14,12,16,pen);
                    break;
                case "settings":
                    c.drawCircle(12,12,8.2f,pen);
                    c.drawCircle(12,12,3,pen);
                    for (int i=0; i<8; i++) {
                        c.drawLine(12,1,12,3.7f,pen);
                        c.rotate(45,12,12);
                    }
                    break;
                case "add":
                    c.drawLine(3,12,21,12,pen);
                    c.drawLine(12,3,12,21,pen);
                    break;
                case "close":
                    c.drawLine(5,5,19,19,pen);
                    c.drawLine(19,5,5,19,pen);
                    break;
                case "more":
                    pen.setStyle(Paint.Style.FILL);
                    for(int k=5;k<=19;k+=7)c.drawCircle(k,12,1.9f,pen);
                    break;
                case "home":
                    path.moveTo(3,10); path.lineTo(12,2); path.lineTo(21,10); path.lineTo(21,21);
                    path.lineTo(15,21); path.lineTo(15,14); path.lineTo(9,14); path.lineTo(9,21);
                    path.lineTo(3,21); path.close(); c.drawPath(path,pen);
                    break;
                case "history":
                    c.drawArc(3,3,21,21,204,309,false,pen);
                    path.moveTo(3,3); path.lineTo(3,9); path.lineTo(9,9);
                    path.moveTo(12,7); path.lineTo(12,12); path.lineTo(15.5f,14.5f);
                    c.drawPath(path,pen);
                    break;
                case "search":
                    c.drawCircle(10,10,7,pen);
                    c.drawLine(15.2f,15.2f,21.4f,21.4f,pen);
                    break;
                case "play":
                    pen.setStyle(Paint.Style.FILL);
                    path.moveTo(6, 2); path.lineTo(22, 12); path.lineTo(6, 22); path.close();
                    c.drawPath(path, pen);
                    break;
                case "pause":
                    pen.setStyle(Paint.Style.FILL);
                    c.drawRoundRect(5, 3, 10, 21, 1.5f, 1.5f, pen);
                    c.drawRoundRect(14, 3, 19, 21, 1.5f, 1.5f, pen);
                    break;
                case "back":
                    path.moveTo(15, 3); path.lineTo(6, 12); path.lineTo(15, 21);
                    c.drawPath(path, pen);
                    break;
                case "captions":
                    path.moveTo(8, 19); path.lineTo(5, 22); path.lineTo(5, 19);
                    path.quadTo(2, 19, 2, 16); path.lineTo(2, 7); path.quadTo(2, 4, 5, 4);
                    path.lineTo(19, 4); path.quadTo(22, 4, 22, 7); path.lineTo(22, 16);
                    path.quadTo(22, 19, 19, 19); path.close();
                    c.drawPath(path, pen);
                    c.drawLine(6, 10, 18, 10, pen); c.drawLine(6, 14, 14, 14, pen);
                    break;
                case "audio":
                    c.drawArc(3, 3, 21, 21, 180, 180, false, pen);
                    c.drawRoundRect(3, 12, 8, 20, 1.8f, 1.8f, pen);
                    c.drawRoundRect(16, 12, 21, 20, 1.8f, 1.8f, pen);
                    break;
                case "info":
                    c.drawCircle(12, 12, 10, pen);
                    c.drawLine(12, 11, 12, 17, pen); c.drawCircle(12, 7, .6f, pen);
                    break;
                case "expand":
                    path.moveTo(3, 10); path.lineTo(3, 3); path.lineTo(10, 3);
                    path.moveTo(14, 21); path.lineTo(21, 21); path.lineTo(21, 14);
                    path.moveTo(3, 3); path.lineTo(9, 9); path.moveTo(21, 21); path.lineTo(15, 15);
                    c.drawPath(path, pen);
                    break;
                case "rewind":
                case "forward":
                    c.save();
                    if ("forward".equals(name)) c.scale(-1, 1, 12, 12);
                    c.drawArc(2, 3, 22, 23, -120, 291, false, pen);
                    path.moveTo(7, 0); path.lineTo(6, 5); path.lineTo(11, 6);
                    c.drawPath(path, pen);
                    c.restore();
                    pen.setStyle(Paint.Style.FILL);
                    pen.setTextSize(9);
                    pen.setTypeface(Typeface.DEFAULT_BOLD);
                    pen.setTextAlign(Paint.Align.CENTER);
                    c.drawText(Integer.toString(Options.skip(getContext())), 12, 16, pen);
                    break;
            }
        }
    }
}
