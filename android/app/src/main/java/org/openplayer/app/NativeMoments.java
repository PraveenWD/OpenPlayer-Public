package org.openplayer.app;

import android.view.Gravity;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONArray;

import java.util.Locale;
import java.util.function.LongConsumer;

import static org.openplayer.app.Design.FILL;
import static org.openplayer.app.Design.WRAP;

/** Offline, per-title bookmarks. The displayed timestamp is captured at open
 * so reading the panel while a movie plays cannot change the saved moment. */
final class NativeMoments extends LinearLayout {
    private static final int PAGE=20;
    private final PlayerScreen owner;
    private final long position;
    private final LongConsumer seek;
    private final TextView save;
    private final LinearLayout list;
    private int page;
    private boolean loading;

    NativeMoments(PlayerScreen owner,long position,LongConsumer seek,Runnable share) {
        super(owner.host);
        this.owner=owner;
        this.position=position;
        this.seek=seek;
        setOrientation(VERTICAL);
        TextView stamp=owner.label(time(position),1.6f*owner.unit,owner.ink,true);
        stamp.setGravity(Gravity.CENTER);
        owner.put(this,stamp,FILL,WRAP,8,0);
        save=action("Add bookmark",()->request(position,true));
        owner.put(this,save,FILL,WRAP,14,0);
        owner.put(this,action("Share with room",share),FILL,WRAP,6,0);
        owner.put(this,owner.copy("Bookmarks stay on this device."),FILL,WRAP,10,0);
        list=owner.stack(false);
        owner.put(this,list,FILL,WRAP,12,0);
        request(null,null);
    }

    private static String time(long at) {
        return Catalog.formatTime(at)+String.format(Locale.ROOT,".%03d",at%1000);
    }

    private TextView action(String name,Runnable click) {
        TextView text=owner.label(name,owner.unit,owner.ink,true);
        text.setGravity(Gravity.CENTER_VERTICAL|Gravity.START);
        text.setMinHeight(owner.dp(48));
        text.setPadding(owner.dp(15),owner.dp(8),owner.dp(15),owner.dp(8));
        text.setMaxLines(2);
        owner.menuAction(text,click,owner.rowFill,owner.corners(24));
        return text;
    }

    private void request(Long at,Boolean keep) {
        if (loading || !owner.canManageMoments()) return;
        if (Boolean.TRUE.equals(keep) && !owner.canAddMark(at)) return;
        loading=true;
        save.setEnabled(false);
        save.setText(at==null?"Loading…":"Saving…");
        long id=owner.item.id;
        owner.host.work(()->{
            try {
                JSONArray times=Catalog.marks(id,at,keep);
                owner.host.runOnUiThread(()->{
                    if (!isAttachedToWindow() || !owner.canManageMoments()) return;
                    loading=false;
                    populate(times);
                });
            } catch (Exception unavailable) {
                owner.host.runOnUiThread(()->{
                    if (!isAttachedToWindow()) return;
                    loading=false;
                    save.setEnabled(true);
                    save.setText("Add bookmark");
                    list.removeAllViews();
                    owner.put(list,action("Reload bookmarks",()->request(null,null)),FILL,WRAP,0,0);
                    owner.host.toast("Could not update bookmarks.");
                });
            }
        });
    }

    private void populate(JSONArray times) {
        boolean saved=false;
        for (int i=0;i<times.length();i++) if (times.optLong(i,-1)==position) saved=true;
        save.setText(saved?"Bookmarked":times.length()>=256?"Bookmark limit reached":"Add bookmark");
        save.setEnabled(!saved && times.length()<256);
        save.setAlpha(save.isEnabled()?1f:.65f);
        list.removeAllViews();
        if (times.length()==0) {
            owner.put(list,owner.copy("No bookmarks yet"),FILL,WRAP,5,0);
            return;
        }
        owner.put(list,owner.label("Bookmarks",owner.unit,owner.ink,true),FILL,WRAP,6,0);
        page=Math.min(page,(times.length()-1)/PAGE);
        if (page>0) owner.put(list,action("Previous bookmarks",()->{ page--; populate(times); }),FILL,WRAP,6,0);
        for (int i=page*PAGE;i<Math.min(times.length(),(page+1)*PAGE);i++) {
            long at=times.optLong(i,-1);
            if (at<0) continue;
            LinearLayout row=owner.stack(true);
            TextView jump=action(time(at),()->{ if (!loading) seek.accept(at); });
            jump.setContentDescription("Go to bookmark at "+time(at));
            jump.setEnabled(owner.canAddMark(at));
            owner.put(row,jump,0,WRAP,0,1);
            Design.Glyph remove=owner.icon("close",owner.ink);
            remove.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_YES);
            remove.setContentDescription("Remove bookmark at "+time(at));
            owner.menuAction(remove,()->request(at,false),owner.rowFill,owner.corners(24));
            owner.put(row,remove,48,48,6,0);
            owner.put(list,row,FILL,WRAP,6,0);
        }
        if ((page+1)*PAGE<times.length())
            owner.put(list,action("More bookmarks",()->{ page++; populate(times); }),FILL,WRAP,6,0);
    }
}
