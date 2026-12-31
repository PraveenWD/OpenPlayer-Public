package org.openplayer.app;

import android.content.Context;
import android.util.AttributeSet;
import android.view.View;
import androidx.media3.ui.AspectRatioFrameLayout;
import androidx.media3.ui.PlayerView;

/** Size the native video surface independently of captions and transport controls. */
@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
public final class VideoSurface extends PlayerView {
    static final String[] ZOOMS={"100%","110%","125%","150%","200%","75%"};
    private static final float[] SCALE={1f,1.1f,1.25f,1.5f,2f,.75f};
    private float aspect;

    public VideoSurface(Context context, AttributeSet attrs) {
        super(context,attrs);
    }

    void configure(Context context,boolean preview) {
        aspect=preview?0:PictureFilter.aspect(context);
        float zoom=preview?1:SCALE[Options.index(context,"zoom",0,SCALE.length)];
        View surface=getVideoSurfaceView();
        if(surface!=null) {
            surface.setScaleX(zoom);
            surface.setScaleY(zoom);
        }
    }

    @Override protected void onContentAspectRatioChanged(AspectRatioFrameLayout frame,float source) {
        super.onContentAspectRatioChanged(frame,aspect>0 && source>0?aspect:source);
    }
}
