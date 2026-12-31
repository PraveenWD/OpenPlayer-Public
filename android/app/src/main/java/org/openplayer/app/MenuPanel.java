package org.openplayer.app;

import android.content.Context;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.StateListDrawable;
import android.os.Build;
import android.view.Gravity;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.util.Locale;

/** Native counterpart of the shared UI's button-anchored panels. */
abstract class MenuPanel extends Design {
    private View anchor, anchoredPanel;
    View railHeader;
    boolean shareMenu;
    int surface, ink, secondary, rowFill, hover, divider, accent, accentInk, track;
    float unit;

    MenuPanel(MainActivity host) {
        super(host);
        // Padding limits measurement. An anchored panel can then move into
        // those margins, including to the opposite side of the screen.
        setClipToPadding(false);
        readAppearance();
    }

    static int accentColor(Context context, int theme) {
        int colour = Options.index(context, "accent", 0, 0x1000001);
        return theme == 3 ? WHITE : colour == 0 ? RED : Color.BLACK | (colour - 1);
    }

    final void readAppearance() {
        int theme = Options.index(host,"theme",2,5);
        boolean light = theme == 1 || theme == 4 &&
                (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                        == Configuration.UI_MODE_NIGHT_NO;
        surface = light ? WHITE : theme == 2 ? BLACK : CARD;
        ink = light ? 0xff17181c : WHITE;
        secondary = light ? 0xff595b63 : SECONDARY;
        rowFill = light ? 0xfff6f6f7 : theme == 2 ? 0xff101010 : 0xff242424;
        hover = light ? 0xffe6e7eb : theme == 2 ? 0xff212121 : CARD_HOVER;
        divider = light ? 0x2217181c : 0x26ffffff;
        track = light ? 0xffc5c6cd : TRACK;
        accent = accentColor(host, theme);
        accentInk = Color.luminance(accent) > .179f ? BLACK : WHITE;
        int size = Options.index(host,"interfaceSize",0,3);
        unit = size == 1 ? Math.max(13,Math.min(21,width*.011f))
                : size == 2 ? Math.max(16,Math.min(27,width*.014f))
                : Math.max(14,Math.min(24,width*.0123f));
    }

    final void fitPanel(int w,int h) {
        boolean portrait = h > w;
        // Match the shared UI even when the system WebView cannot start.
        int end = Math.round(w*(portrait?.04f:.031f));
        int desired = Math.min(Math.round(w*.56f),Math.max(dp(railHeader==null?380:312),Math.min(dp(640),Math.round(w*.34f))));
        int start = portrait ? shareMenu ? Math.max(end,w-end-Math.min(dp(360),Math.round(w*.79f))) : end : w-end-desired;
        int edge = Math.round(h*.13f);
        int bottom = portrait ? Math.min(dp(12),edge) : edge;
        setPadding(start,portrait ? h/2-bottom : edge,end,bottom);
    }

    final void framePanel(View panel) {
        panel.setBackground(rounded(surface,corners(Math.round(unit*1.45f)),divider,1));
        panel.setClipToOutline(true);
        panel.setElevation(dp(8));
        panel.setClickable(true);
        addView(panel,new LayoutParams(FILL,WRAP,tall ? Gravity.BOTTOM : Gravity.CENTER_VERTICAL));
    }

    @Override protected void onLayout(boolean changed,int left,int top,int right,int bottom) {
        super.onLayout(changed,left,top,right,bottom);
        if(anchor==null || anchoredPanel==null || anchoredPanel.getParent()!=this || !anchor.isShown())return;
        // Dialogs can have a different window origin to the video surface.
        int[] control=new int[2], parent=new int[2];
        anchor.getLocationOnScreen(control);
        getLocationOnScreen(parent);
        int x=control[0]-parent[0]+anchor.getWidth()/2;
        int y=control[1]-parent[1]+anchor.getHeight()/2;
        int w=anchoredPanel.getMeasuredWidth(),h=anchoredPanel.getMeasuredHeight();
        int dx=Math.max(0,Math.min(dp(12),(getWidth()-w)/2));
        int dy=Math.max(0,Math.min(dp(12),(getHeight()-h)/2));
        int beside=x+anchor.getWidth()/2+Math.max(dp(8),Math.round(anchor.getWidth()*.28f));
        boolean onRail=railHeader!=null && beside+w+dx<=getWidth();
        // A dialog already excludes the system bars. A short phone can be
        // a pixel shy of the 12dp margin while the whole menu fits above.
        int gap=anchor.getHeight()/2+dp(8);
        int up=y-gap-h;
        boolean above=shareMenu && tall && up>=0;
        int start=above?x+anchor.getWidth()/2-w:x-w/2;
        int px=onRail?beside:Math.max(dx,Math.min(start,getWidth()-w-dx));
        int target=onRail?y-railHeader.getTop()-railHeader.getHeight()/2:y>=getHeight()/2?up:y+gap;
        int py=Math.min(getHeight()-h-dy,above?up:Math.max(dy,target));
        anchoredPanel.layout(px,py,px+w,py+h);
        anchoredPanel.setPivotX(x-px);
        anchoredPanel.setPivotY(y-py);
    }

    final void enterPanel(View panel) {
        anchor=host.popupButton;
        if(anchor!=null && anchor.isShown())anchoredPanel=panel;
        int duration = motionMs(tall ? 410 : 340);
        if (duration == 0) return;
        if (smoothMotion()) {
            if (anchoredPanel!=null) {
                panel.setScaleX(.68f);
                panel.setScaleY(.68f);
            } else if (tall) panel.setTranslationY(dp(height*.12f));
            else panel.setTranslationX(dp(14));
        }
        panel.setAlpha(.2f);
        panel.animate().translationX(0).translationY(0).scaleX(1f).scaleY(1f).alpha(1f).setDuration(duration)
                .setInterpolator(EASE).start();
    }

    final LinearLayout panelHeader(String title,Runnable close) {
        LinearLayout bar = stack(true);
        bar.setMinimumHeight(dp(4.5f*unit));
        bar.setPadding(dp(5),dp(3),0,dp(3));
        TextView heading = label(title,1.6f*unit,ink,true);
        heading.setTypeface(Typeface.DEFAULT_BOLD);
        heading.setLetterSpacing(-.035f);
        heading.setMaxLines(2);
        if (Build.VERSION.SDK_INT >= 28) heading.setAccessibilityHeading(true);
        put(bar,heading,0,WRAP,0,1);
        Glyph cross = icon("close",ink);
        cross.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_YES);
        cross.setContentDescription("Close "+title.toLowerCase(Locale.ROOT));
        menuAction(cross,close,Color.TRANSPARENT,24);
        put(bar,cross,48,48,8,0);
        return bar;
    }

    final Glyph icon(String name,int tint) {
        Glyph icon = new Glyph(host,name);
        icon.tint(tint);
        icon.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        return icon;
    }

    final StateListDrawable menuSurface(int fill,int radius) {
        StateListDrawable states = new StateListDrawable();
        states.addState(new int[]{android.R.attr.state_pressed},rounded(hover,radius,ink,1));
        states.addState(new int[]{android.R.attr.state_focused},rounded(hover,radius,ink,1.6f));
        states.addState(new int[]{android.R.attr.state_hovered},rounded(hover,radius,0,0));
        states.addState(new int[]{},rounded(fill,radius,0,0));
        return states;
    }

    final void menuAction(View view,Runnable action,int fill,int radius) {
        view.setBackground(menuSurface(fill,radius));
        if (action == null) {
            view.setEnabled(false);
            view.setAlpha(.48f);
            return;
        }
        view.setFocusable(true);
        if (Build.VERSION.SDK_INT >= 26) view.setDefaultFocusHighlightEnabled(false);
        view.setOnClickListener(v -> {
            pressFeedback(v);
            host.fromButton(v,action);
        });
    }

    final TextView copy(String text) {
        TextView view = label(text,.92f*unit,secondary,false);
        view.setMaxLines(Integer.MAX_VALUE);
        view.setLineSpacing(0,1.28f);
        return view;
    }

    final LinearLayout entry(String image,String title,String hint,Runnable action) {
        return entry(image,title,hint,action,null);
    }

    final LinearLayout entry(String image,String title,String hint,Runnable action,View preview) {
        LinearLayout row = stack(true);
        boolean detailed = !hint.isEmpty();
        boolean sharing=shareMenu;
        row.setContentDescription(title);
        row.setMinimumHeight(dp(detailed && !sharing ? 70 : 48));
        int inset = dp(sharing ? (compact?5:8) : detailed ? 14 : 10);
        row.setPadding(dp(sharing?10:image==null?15:5),inset,dp(9),inset);
        if (sharing) {
            int size=Math.max(26,Math.round(unit*1.85f));
            put(row,preview!=null?preview:icon(image,ink),size,Math.round(size*1.3f),0,0);
        } else if (image != null) put(row,icon(image,ink),42,42,0,0);
        LinearLayout lines = stack(false);
        put(row,lines,0,WRAP,sharing ? 10 : image==null ? 0 : 5,1);
        TextView name = label(title,unit,ink,true);
        name.setMaxLines(3);
        put(lines,name,FILL,WRAP,0,0);
        if (detailed) {
            TextView detail=copy(hint);
            if (preview!=null) detail.setMaxLines(1);
            put(lines,detail,FILL,WRAP,4,0);
        }
        int arrow=sharing?21:28;
        put(row,icon("right",secondary),arrow,arrow,5,0);
        menuAction(row,action,detailed?hover:rowFill,corners(Math.round(unit*(detailed?1.25f:1.6f))));
        return row;
    }
}
