package org.openplayer.app;

import android.view.Display;
import android.view.Window;
import android.view.WindowManager;

/** Select a compatible mode at the current resolution only while video plays. */
final class RefreshRate {
    private final MainActivity host;
    private final int initial;
    private int requested=-1;
    RefreshRate(MainActivity host) {
        this.host=host;
        initial=host.getWindow().getAttributes().preferredDisplayModeId;
    }

    static int select(float source, int preference, float[] rates) {
        if (preference==2 || source<=0 || (preference==0&&source<49)) return -1;
        float target = preference==1 ? Math.max(source,120f) : source;
        int best=-1;
        float score=Float.MAX_VALUE;
        for (int i=0;i<rates.length;i++) {
            float hz=rates[i];
            if (hz<source-.65f || (preference==1 && hz<119f)) continue;
            float ratio=hz/source;
            float candidate=Math.abs(hz-target)+(Math.abs(ratio-Math.round(ratio))<.025f?0:150);
            if(candidate<score){best=i;score=candidate;}
        }
        return best;
    }
    void match(float source) {
        Display screen=host.getWindow().getDecorView().getDisplay();
        if(screen==null||host.floating()||source<=0)return;
        Display.Mode current=screen.getMode();
        Display.Mode[] modes=screen.getSupportedModes();
        float[] rates=new float[modes.length];
        for(int i=0;i<modes.length;i++){
            if(modes[i].getPhysicalWidth()==current.getPhysicalWidth()
                    && modes[i].getPhysicalHeight()==current.getPhysicalHeight())rates[i]=modes[i].getRefreshRate();
        }
        int best=select(source,Options.index(host,"refresh",0,3),rates);
        set(best<0 ? initial : modes[best].getModeId());
    }
    void reset(){set(initial);}
    private void set(int id) {
        if(requested==id)return;
        requested=id;
        Window window=host.getWindow();
        WindowManager.LayoutParams params=window.getAttributes();
        if(params.preferredDisplayModeId==id)return;
        params.preferredDisplayModeId=id;
        window.setAttributes(params);
    }
}
