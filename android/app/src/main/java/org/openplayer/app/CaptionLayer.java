package org.openplayer.app;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Typeface;
import android.text.Layout;
import android.text.SpannableStringBuilder;
import android.text.TextDirectionHeuristics;
import android.view.accessibility.CaptioningManager;
import android.widget.FrameLayout;
import androidx.media3.common.text.Cue;
import androidx.media3.ui.CaptionStyleCompat;
import androidx.media3.ui.SubtitleView;
import java.util.ArrayList;
import java.util.List;

/** One renderer for embedded tracks and selected subtitle files. */
@androidx.annotation.OptIn(markerClass=androidx.media3.common.util.UnstableApi.class)
final class CaptionLayer extends FrameLayout {
    private final SubtitleView view;
    private final int styling,position,alignment;
    private final boolean thick;
    private boolean textOnly;

    CaptionLayer(Context context) {
        super(context);
        position=Options.index(context,"subtitlePosition",0,3);
        alignment=Options.index(context,"subtitleAlignment",0,3);
        styling=Options.styling(context);
        view=new SubtitleView(context);
        addView(view,new LayoutParams(LayoutParams.MATCH_PARENT,LayoutParams.MATCH_PARENT));
        CaptioningManager manager=context.getSystemService(CaptioningManager.class);
        boolean system=manager!=null&&manager.isEnabled();
        view.setApplyEmbeddedStyles(styling==0&&!system);
        int outline=Options.index(context,"subtitleOutline",0,4);
        thick=!system&&outline==2;
        if(system){
            view.setUserDefaultStyle();
            view.setUserDefaultTextSize();
        }else{
            int[] ink={Color.WHITE,Color.YELLOW,Theme.OFF_WHITE,Theme.MATCH};
            int[] background={Color.TRANSPARENT,0x80000000,Color.BLACK};
            Typeface[] fonts={null,Typeface.SANS_SERIF,Typeface.SERIF,Typeface.MONOSPACE};
            int edge=outline==0?CaptionStyleCompat.EDGE_TYPE_DROP_SHADOW:
                    outline==3?CaptionStyleCompat.EDGE_TYPE_NONE:CaptionStyleCompat.EDGE_TYPE_OUTLINE;
            view.setStyle(new CaptionStyleCompat(ink[Options.index(context,"ink",0,ink.length)],
                    background[Options.index(context,"background",0,background.length)],
                    Color.TRANSPARENT,edge,Color.BLACK,fonts[Options.index(context,"subtitleFont",0,fonts.length)]));
            view.setFractionalTextSize(.047f*Options.SIZES[Options.index(context,"size",1,Options.SIZES.length)]/100f);
        }
    }

    void setBottomPaddingFraction(float fraction){view.setBottomPaddingFraction(fraction);}

    void setCues(List<Cue> cues){
        textOnly=true;
        for(Cue cue:cues)if(cue.bitmap!=null){textOnly=false;break;}
        view.setCues(layout(cues,styling,position,alignment));
    }

    static List<Cue> layout(List<Cue> cues,int style,int position,int alignment){
        if(cues.isEmpty()||position==0&&alignment==0&&style!=2)return cues;
        ArrayList<Cue> result=new ArrayList<>(cues.size());
        SpannableStringBuilder stack=null;
        for(Cue cue:cues){
            if(cue.text==null||cue.verticalType!=Cue.TYPE_UNSET){result.add(cue);continue;}
            if(cues.size()>1&&(position!=0||style==2)){
                // Multiple simultaneous lines share one anchor. Stack instead of overlapping.
                if(stack==null)stack=new SpannableStringBuilder();
                else stack.append('\n');
                stack.append(cue.text);
            }else result.add(place(cue,style,position,alignment));
        }
        if(stack!=null)result.add(place(new Cue.Builder().setText(stack).build(),style,position,alignment));
        return result;
    }

    private static Cue place(Cue cue,int style,int position,int alignment){
        Cue.Builder builder=style==2?new Cue.Builder().setText(cue.text.toString()):cue.buildUpon();
        if(position!=0){
            builder.setLine(position==1?.5f:.06f,Cue.LINE_TYPE_FRACTION)
                    .setLineAnchor(position==1?Cue.ANCHOR_TYPE_MIDDLE:Cue.ANCHOR_TYPE_START);
        }
        if(alignment!=0){
            boolean left=alignment==1;
            boolean rtl=TextDirectionHeuristics.FIRSTSTRONG_LTR.isRtl(cue.text,0,cue.text.length());
            builder.setTextAlignment(left!=rtl?Layout.Alignment.ALIGN_NORMAL:Layout.Alignment.ALIGN_OPPOSITE)
                    .setPosition(left?.05f:.95f).setPositionAnchor(left?Cue.ANCHOR_TYPE_START:Cue.ANCHOR_TYPE_END)
                    .setSize(.90f);
        }
        return builder.build();
    }

    @Override protected void dispatchDraw(Canvas canvas){
        // Media3 has a fixed stroke width. Extend just the outline for thick text.
        if(thick&&textOnly){
            float offset=getResources().getDisplayMetrics().density;
            for(int i=0;i<4;i++){
                int count=canvas.save();
                canvas.translate(i==0?-offset:i==1?offset:0,i==2?-offset:i==3?offset:0);
                super.dispatchDraw(canvas);
                canvas.restoreToCount(count);
            }
        }
        super.dispatchDraw(canvas);
    }
}
