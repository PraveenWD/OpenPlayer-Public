package org.openplayer.app;

import android.app.Dialog;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.StateListDrawable;
import android.os.Build;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.ViewConfiguration;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowManager;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.ScrollView;
import android.widget.TextView;

import java.util.function.IntConsumer;

/** App-owned dialogs. Android still handles the actual permission and file pickers. */
final class AppPrompt extends MenuPanel {
    private final Dialog dialog;
    private final LinearLayout body;
    private View initialFocus;
    private Runnable afterClose, onCancel;
    private boolean accepted;
    private boolean resolved;
    private final boolean bottom;
    private final boolean menu;
    private final View panel;
    private final DiscoveryMotion motion;
    private final int slop;
    private boolean dragCandidate, dragging;
    private float downX, downY, dragStart;

    private enum Style { DIALOG, MENU, SHARE, TITLE_SHARE }

    private AppPrompt(MainActivity activity, String title, boolean scroll, boolean bottom) {
        this(activity,title,scroll,bottom,Style.DIALOG);
    }

    private AppPrompt(MainActivity activity, String title, boolean scroll, boolean bottom, Style style) {
        super(activity);
        this.bottom = bottom;
        menu = style!=Style.DIALOG;
        shareMenu = style==Style.SHARE || style==Style.TITLE_SHARE;
        slop = ViewConfiguration.get(activity).getScaledTouchSlop();
        motion = bottom ? new DiscoveryMotion(host, tv) : null;
        dialog = new Dialog(activity, android.R.style.Theme_Material_Dialog_NoActionBar) {
            @Override public void cancel() {
                if (bottom) finish(null);
                else super.cancel();
            }
        };
        dialog.setTitle(title);
        dialog.setOwnerActivity(activity);
        dialog.setOnDismissListener(ignored -> {
            if (host.prompt == this) host.prompt = null;
            if (!accepted && onCancel != null) onCancel.run();
            if (afterClose != null && !host.isDestroyed() && !host.isFinishing()) afterClose.run();
        });
        setOnClickListener(v -> dialog.cancel());
        body = stack(false);
        if (menu) {
            LinearLayout column = stack(false);
            int edge = dp(unit*(shareMenu?.72f:tall?1.1f:1.25f));
            column.setPadding(edge,dp(4),edge,edge);
            View header=panelHeader(title,()->finish(null));
            if (shareMenu) {
                header.setMinimumHeight(dp(tall?44:3.65f*unit));
                if (style==Style.TITLE_SHARE && !tall) railHeader=header;
            }
            put(column,header,FILL,WRAP,0,0);
            if (scroll) {
                ScrollView page = new ScrollView(host);
                page.setOverScrollMode(OVER_SCROLL_NEVER);
                page.setVerticalScrollBarEnabled(false);
                page.addView(body,new ScrollView.LayoutParams(FILL,WRAP));
                put(column,page,FILL,WRAP,0,1);
            } else put(column,body,FILL,WRAP,0,1);
            panel = column;
            framePanel(panel);
            dialog.setContentView(this);
            return;
        }
        boolean sheet = bottom && !tv;
        int inset = dp(bottom ? (tv ? 24 : 20) : tv ? 28 : 22);
        body.setPadding(inset, sheet ? dp(10) : inset, inset, inset);
        body.setClickable(true);
        // Leave room inside the inset for the D-pad focus ring and its scale animation.
        body.setClipToPadding(false);
        body.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        if (sheet) {
            View grip = new View(host);
            grip.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
            grip.setBackground(rounded(0xff606064, 2, Color.TRANSPARENT, 0));
            LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(dp(36), dp(4));
            params.gravity = Gravity.CENTER_HORIZONTAL;
            body.addView(grip, params);
        }
        if (bottom && (tv || height >= 460)) {
            android.widget.ImageView mark = new android.widget.ImageView(host);
            mark.setImageResource(R.drawable.empty_frames);
            mark.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
            LinearLayout.LayoutParams slot = new LinearLayout.LayoutParams(dp(110), dp(55));
            slot.gravity = Gravity.CENTER_HORIZONTAL;
            slot.topMargin = sheet ? dp(14) : 0;
            body.addView(mark, slot);
        }
        TextView heading = label(title, bottom ? (tv ? 23 : 22) : (tv ? 26 : 23), WHITE, true);
        if (bottom) heading.setGravity(Gravity.CENTER);
        heading.setTypeface(Typeface.DEFAULT_BOLD);
        heading.setMaxLines(scroll ? Integer.MAX_VALUE : 2);
        heading.setLetterSpacing(-.02f);
        if (Build.VERSION.SDK_INT >= 28) heading.setAccessibilityHeading(true);
        put(body, heading, FILL, WRAP, bottom ? 10 : 0, 0);
        View card = body;
        if (scroll) {
            ScrollView page = new ScrollView(host);
            page.setOverScrollMode(OVER_SCROLL_NEVER);
            page.setVerticalScrollBarEnabled(false);
            page.addView(body, new ScrollView.LayoutParams(FILL, WRAP));
            card = page;
        }
        panel = card;
        card.setBackground(rounded(surface, bottom ? 30 : corners(tv ? 20 : 26), divider, .8f));
        heading.setTextColor(ink);
        card.setClipToOutline(true);
        int position = bottom ? Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL : Gravity.CENTER;
        addView(card, new LayoutParams(FILL, WRAP, position));
        dialog.setContentView(this);
    }

    @Override protected void onMeasure(int w, int h) {
        // Recalculate on rotation and split-screen resizing without losing focus or the selection.
        int screen = MeasureSpec.getSize(w);
        if (menu) {
            fitPanel(screen,MeasureSpec.getSize(h));
            super.onMeasure(w,h);
            return;
        }
        int viewport = MeasureSpec.getSize(h);
        boolean portrait = viewport > screen;
        int side = Math.max(Math.round(screen*(portrait?.04f:.22f)),
                (screen - dp(bottom ? 420 : tv ? 510 : 392))/2);
        int spare = bottom ? Math.min(dp(tv ? 56 : 24), viewport/6) : Math.round(viewport*(portrait?.50f:.26f));
        int lower = spare/2;
        setPadding(side,spare-lower,side,lower);
        super.onMeasure(w, h);
    }

    private void open() {
        if (host.isFinishing() || host.isDestroyed()) return;
        if (host.prompt != null) host.prompt.dismiss();
        host.prompt = this;
        Window window = dialog.getWindow();
        window.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
        window.addFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
        window.setDimAmount(bottom ? .48f : .26f);
        window.setLayout(FILL, FILL);
        window.setWindowAnimations(0);
        if (bottom) {
            motion.prepare(panel, dp(tv ? 36 : 88));
        }
        dialog.show();
        if (!bottom) enterPanel(panel);
        if (bottom) panel.postOnAnimation(() -> {
            if (!resolved && !dragging && dialog.isShowing()) motion.enter(panel);
        });
        if (initialFocus != null && (tv || !isInTouchMode())) initialFocus.requestFocus();
    }

    @Override public boolean onInterceptTouchEvent(MotionEvent event) {
        if (!bottom || tv || resolved) return false;
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                downX = event.getX();
                downY = event.getY();
                dragging = false;
                // Only start on the handle or heading. Let the buttons and any
                // vertically overflowing text keep their ordinary touch behaviour.
                dragCandidate = downX >= panel.getLeft() && downX <= panel.getRight()
                        && downY >= panel.getY() && downY < panel.getY() + dp(64)
                        && !panel.canScrollVertically(-1);
                break;
            case MotionEvent.ACTION_MOVE:
                if (!dragCandidate) break;
                float dy = event.getY() - downY, dx = Math.abs(event.getX() - downX);
                if (dy < -slop || (dx > slop && dx > dy)) dragCandidate = false;
                if (dragCandidate && dy > slop && dy > dx) {
                    panel.animate().cancel();
                    dragStart = panel.getTranslationY();
                    panel.setAlpha(1);
                    dragging = true;
                    return true;
                }
                break;
            default:
                dragCandidate = false;
        }
        return false;
    }

    @Override public boolean onTouchEvent(MotionEvent event) {
        if (resolved) return true;
        if (!dragging) return super.onTouchEvent(event);
        float distance = Math.max(0, event.getY() - downY);
        int action = event.getActionMasked();
        if (action == MotionEvent.ACTION_MOVE) {
            float drag = Math.min(panel.getHeight(), dragStart + Math.max(0, distance - slop));
            panel.setTranslationY(drag);
            panel.setAlpha(1f - .38f * drag / Math.max(1, panel.getHeight()));
        } else if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL
                || action == MotionEvent.ACTION_POINTER_DOWN) {
            dragging = false;
            boolean close = action == MotionEvent.ACTION_UP && distance >= Math.min(dp(72), panel.getHeight() * .28f);
            if (close) performClick();
            else motion.settle(panel);
        }
        return true;
    }

    // The backdrop, a completed swipe and accessibility activation all
    // dismiss without consenting to the separate permission request.
    @Override public boolean performClick() {
        return !dragging && dialog.isShowing() && super.performClick();
    }

    void back() { dialog.cancel(); }

    void onCancelled(Runnable cancel) { onCancel = cancel; }

    void onDiscoveryClosed(Runnable action) {
        if (bottom && afterClose == null) afterClose = action;
    }

    // Destruction, a replacement dialog or an incoming video invalidates a pending action.
    void dismiss() {
        resolved = true;
        panel.animate().cancel();
        dialog.dismiss();
    }

    private void finish(Runnable action) {
        if (resolved || !dialog.isShowing()) return;
        resolved = true;
        Runnable complete = () -> {
            if (!dialog.isShowing() || host.prompt != this) return;
            accepted = action != null;
            dialog.dismiss();
            if (action != null && !host.isFinishing() && !host.isDestroyed()) action.run();
        };
        if (bottom) motion.leave(panel, getPaddingBottom(), complete);
        else complete.run();
    }

    private void sheetButton(Button button, boolean primary, Runnable click) {
        int normal = primary ? PAPER : Color.TRANSPARENT;
        int title = primary ? Color.BLACK : ink;
        int[] pressed = {android.R.attr.state_pressed}, focused = {android.R.attr.state_focused};
        int[] rest = {};
        StateListDrawable states = new StateListDrawable();
        states.addState(pressed, rounded(accent, 28, Color.TRANSPARENT, 0));
        states.addState(focused, rounded(primary ? PAPER : hover, 28, accent, 2));
        states.addState(rest, rounded(normal, 28, Color.TRANSPARENT, 0));
        button.setBackground(states);
        button.setTextColor(new ColorStateList(new int[][]{pressed, rest}, new int[]{accentInk, title}));
        button.setMinimumHeight(dp(tv ? 52 : 50));
        button.setFocusable(true);
        if (Build.VERSION.SDK_INT >= 26) button.setDefaultFocusHighlightEnabled(false);
        button.setOnClickListener(v -> finish(click));
        motion.button(button);
    }

    private Button action(String text, boolean primary, Runnable click) {
        Button button = new Button(host);
        button.setAllCaps(false);
        button.setText(text);
        button.setTextSize(tv ? 17 : 16);
        button.setTypeface(Typeface.DEFAULT_BOLD);
        button.setTextColor(WHITE);
        button.setMinimumHeight(dp(tv ? 52 : 48));
        button.setMinWidth(0);
        button.setGravity(Gravity.CENTER);
        button.setPadding(dp(10), dp(9), dp(10), dp(9));
        button.setBackgroundTintList(null);
        button.setStateListAnimator(null);
        if (bottom) sheetButton(button, primary, click);
        else {
            button.setTextColor(primary ? accentInk : ink);
            interactive(button, () -> finish(click), corners(25), primary ? accent : hover, 1.015f);
        }
        return button;
    }

    static AppPrompt confirm(MainActivity host, String title, String message,
                        String accept, String cancel, boolean destructive, Runnable onAccept) {
        return confirmation(host, title, message, accept, cancel, destructive, onAccept, false, false);
    }

    static AppPrompt loading(MainActivity host, String title, String message) {
        return confirmation(host, title, message, null, "Cancel", false, null, false, true);
    }

    static void findVideos(MainActivity host, Runnable onAccept) {
        confirmation(host, host.getString(R.string.find_title),
                host.getString(R.string.find_body),
                host.getString(R.string.find_action), host.getString(R.string.not_now),
                false, onAccept, true, false);
    }

    private static AppPrompt confirmation(MainActivity host, String title, String message,
                                     String accept, String cancel, boolean destructive,
                                     Runnable onAccept, boolean bottom, boolean busy) {
        AppPrompt prompt = new AppPrompt(host, title, true, bottom);
        TextView copy = prompt.label(message, prompt.tv ? 17 : bottom ? 15 : 16, prompt.secondary, false);
        copy.setMaxLines(Integer.MAX_VALUE);
        if (bottom) copy.setGravity(Gravity.CENTER);
        copy.setLineSpacing(prompt.dp(3), 1f);
        if (busy) {
            LinearLayout status = prompt.stack(true);
            status.setGravity(Gravity.CENTER_VERTICAL);
            prompt.put(prompt.body, status, FILL, WRAP, 12, 0);
            prompt.put(status, new LoadingRing(host), 24, 24, 0, 0);
            prompt.put(status, copy, 0, WRAP, 10, 1);
        } else prompt.put(prompt.body, copy, FILL, WRAP, bottom ? 7 : 12, 0);
        boolean across = prompt.tv && !bottom;
        LinearLayout actions = prompt.stack(across);
        prompt.put(prompt.body, actions, FILL, WRAP, bottom ? 20 : 24, 0);
        Button secondary = prompt.action(cancel, false, null);
        if (accept != null) {
            Button primary = prompt.action(accept, true, onAccept);
            prompt.put(actions, primary, across ? 0 : FILL, WRAP, 0, across ? 1 : 0);
            prompt.initialFocus = destructive ? secondary : primary;
        } else prompt.initialFocus = secondary;
        prompt.put(actions, secondary, across ? 0 : FILL, WRAP, accept == null ? 0 : bottom ? 4 : 10, across ? 1 : 0);
        prompt.open();
        return prompt;
    }

    static void partyText(MainActivity host,java.util.function.Consumer<String> send) {
        AppPrompt prompt=new AppPrompt(host,"Message the room",true,false);
        prompt.privatePanel();
        android.widget.EditText text=new android.widget.EditText(host);
        text.setSingleLine();
        text.setSaveEnabled(false);
        text.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.LengthFilter(120)});
        text.setInputType(android.text.InputType.TYPE_CLASS_TEXT|android.text.InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        if(Build.VERSION.SDK_INT>=26)text.setImportantForAutofill(IMPORTANT_FOR_AUTOFILL_NO);
        text.setTextColor(prompt.ink);
        prompt.put(prompt.body,text,FILL,WRAP,12,0);
        prompt.put(prompt.body,prompt.action("Send",true,()->{
            String value=text.getText().toString().trim(); text.getText().clear();
            if(!value.isEmpty())send.accept(value);
        }),FILL,WRAP,14,0);
        prompt.put(prompt.body,prompt.action("Cancel",false,null),FILL,WRAP,10,0);
        prompt.initialFocus=text;
        prompt.open();
    }

    static void castCode(MainActivity host,String room,java.util.function.Consumer<String> join) {
        AppPrompt prompt=new AppPrompt(host,"Connect to "+room,true,false);
        prompt.privatePanel();
        android.widget.EditText code=new android.widget.EditText(host);
        code.setHint("0000 0000");
        code.setSaveEnabled(false);
        code.setSingleLine();
        code.setGravity(Gravity.CENTER);
        code.setTypeface(Typeface.MONOSPACE,Typeface.BOLD);
        code.setLetterSpacing(.12f);
        code.setTextSize(prompt.tv ? 23 : 21);
        code.setInputType(android.text.InputType.TYPE_CLASS_NUMBER);
        code.setKeyListener(android.text.method.DigitsKeyListener.getInstance("0123456789"));
        code.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.LengthFilter(8)});
        code.setImeOptions(android.view.inputmethod.EditorInfo.IME_ACTION_DONE);
        if(Build.VERSION.SDK_INT>=26)code.setImportantForAutofill(IMPORTANT_FOR_AUTOFILL_NO);
        code.setTextColor(prompt.ink);
        code.setHintTextColor(prompt.secondary);
        code.setContentDescription("8-digit code");
        prompt.put(prompt.body,code,FILL,52,12,0);
        Runnable submit=()->{
            String pin=code.getText().toString();
            if (pin.length()!=8) { code.requestFocus(); return; }
            code.getText().clear();
            prompt.finish(() -> join.accept(pin));
        };
        Button connect=prompt.action("Connect",true,null);
        connect.setOnClickListener(v->submit.run());
        connect.setEnabled(false);
        connect.setAlpha(.45f);
        code.addTextChangedListener(new android.text.TextWatcher(){
            public void beforeTextChanged(CharSequence s,int start,int count,int after) {}
            public void onTextChanged(CharSequence s,int start,int before,int count) {}
            public void afterTextChanged(android.text.Editable value) {
                connect.setEnabled(value.length()==8);
                connect.setAlpha(value.length()==8?1f:.45f);
            }
        });
        code.setOnEditorActionListener((v,action,event)->{
            if(action!=android.view.inputmethod.EditorInfo.IME_ACTION_DONE)return false;
            submit.run();
            return true;
        });
        if (prompt.tv) prompt.numberPad(code,connect,submit);
        LinearLayout actions=prompt.stack(prompt.tv);
        prompt.put(prompt.body,actions,FILL,WRAP,16,0);
        prompt.put(actions,connect,prompt.tv?0:FILL,WRAP,0,prompt.tv?1:0);
        prompt.put(actions,prompt.action("Cancel",false,null),prompt.tv?0:FILL,WRAP,10,prompt.tv?1:0);
        prompt.initialFocus=code;
        prompt.open();
    }

    private void numberPad(android.widget.EditText code,Button connect,Runnable submit) {
        code.setShowSoftInputOnFocus(false);
        String[] keys={"1","2","3","4","5","Clear","6","7","8","9","0","⌫"};
        Runnable erase=()->{
            int n=code.length();
            if(n>0)code.getText().delete(n-1,n);
        };
        LinearLayout pad=stack(false);
        put(body,pad,FILL,WRAP,10,0);
        for(int row=0;row<2;row++){
            LinearLayout line=stack(true);
            put(pad,line,FILL,WRAP,row==0?0:8,0);
            for(int col=0;col<6;col++){
                String key=keys[row*6+col];
                Button button=new Button(host);
                button.setAllCaps(false);
                button.setText(key);
                button.setTextColor(ink);
                button.setTextSize(key.equals("Clear")?13:18);
                button.setMinWidth(0);
                button.setPadding(0,0,0,0);
                button.setBackgroundTintList(null);
                if(key.equals("⌫"))button.setContentDescription("Delete last digit");
                interactive(button,()->{
                    if(key.equals("Clear"))code.getText().clear();
                    else if(key.equals("⌫"))erase.run();
                    else code.append(key);
                    if(connect.isEnabled())connect.requestFocus();
                },14,hover,1.03f);
                put(line,button,0,46,col==0?0:7,1);
            }
        }
        dialog.setOnKeyListener((d,key,event)->{
            int digit=event.getNumber()-'0';
            boolean number=digit>=0 && digit<=9;
            boolean delete=key==android.view.KeyEvent.KEYCODE_DEL;
            boolean enter=code.hasFocus() && (key==android.view.KeyEvent.KEYCODE_DPAD_CENTER
                    ||key==android.view.KeyEvent.KEYCODE_ENTER||key==android.view.KeyEvent.KEYCODE_NUMPAD_ENTER);
            if(!number&&!delete&&!enter)return false;
            if(event.getAction()==android.view.KeyEvent.ACTION_DOWN && event.getRepeatCount()==0){
                if(number)code.append(Integer.toString(digit));
                else if(delete)erase.run();
                else if(connect.isEnabled())submit.run();
                else pad.getChildAt(0).requestFocus();
            }
            return true;
        });
    }

    void privatePanel(){dialog.getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);}

    // Sensitive stream inputs never enter saved view state, suggestions or
    // activity snapshots. Only an explicit submission reaches the player.
    static void streamInput(MainActivity host, boolean proxy, java.util.function.Consumer<String[]> submit) {
        String[] hints = proxy ? new String[]{"HTTPS proxy address","Username (optional)","Password (optional)"}
                : new String[]{"Video or torrent link"};
        AppPrompt prompt = new AppPrompt(host, proxy ? "HTTPS proxy" : "Stream",true,false);
        prompt.dialog.getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        android.widget.EditText[] inputs = new android.widget.EditText[hints.length];
        for (int i=0;i<inputs.length;i++) {
            android.widget.EditText input = new android.widget.EditText(host);
            input.setSaveEnabled(false);
            if(Build.VERSION.SDK_INT>=26) {
                input.setImportantForAutofill(IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS);
                input.setImeOptions(android.view.inputmethod.EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING);
            }
            input.setHint(hints[i]);
            input.setTextColor(prompt.ink);
            input.setHintTextColor(prompt.secondary);
            input.setTextSize(16);
            input.setSingleLine(true);
            input.setInputType(android.text.InputType.TYPE_CLASS_TEXT |
                    android.text.InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS |
                    (i==2 ? android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD :
                            i==0 ? android.text.InputType.TYPE_TEXT_VARIATION_URI : 0));
            input.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.LengthFilter(
                    proxy ? 2049 : 16385)});
            prompt.put(prompt.body,input,FILL,WRAP,14,0);
            inputs[i]=input;
        }
        Button next=prompt.action(proxy ? "Save proxy" : "Open link", true, () -> {
            String[] values = new String[inputs.length];
            for(int i=0;i<inputs.length;i++) {
                values[i]=inputs[i].getText().toString();
                inputs[i].getText().clear();
            }
            submit.accept(values);
        });
        prompt.put(prompt.body,next,FILL,WRAP,18,0);
        prompt.put(prompt.body,prompt.action("Cancel",false,null),FILL,WRAP,10,0);
        prompt.initialFocus=inputs[0];
        prompt.open();
    }

    static final class Action {
        final String icon, name, help;
        final Runnable run;
        Action(String name,Runnable run){this(null,name,"",run);}
        Action(String icon,String name,String help,Runnable run){
            this.icon=icon;this.name=name;this.help=help;this.run=run;
        }
    }

    static void menu(MainActivity host,String title,String context,String subtitle,Action... choices) {
        AppPrompt prompt=new AppPrompt(host,title,true,false,Style.MENU);
        if (context != null) {
            TextView lead = prompt.label(context,prompt.unit,prompt.ink,true);
            lead.setMaxLines(2);
            prompt.put(prompt.body,lead,FILL,WRAP,0,0);
        }
        if (subtitle != null) prompt.put(prompt.body,prompt.copy(subtitle),FILL,WRAP,5,0);
        prompt.showActions(null,choices);
    }

    static void share(MainActivity host,View cover,Action... actions) {
        new AppPrompt(host,"Share",true,false,cover==null?Style.SHARE:Style.TITLE_SHARE).showActions(cover,actions);
    }

    private void showActions(View cover,Action... choices) {
        for (Action choice:choices) {
            boolean first=body.getChildCount()==0;
            View row=entry(choice.icon,choice.name,choice.help,
                    choice.run==null?null:()->finish(choice.run),first?cover:null);
            put(body,row,FILL,WRAP,shareMenu?(first?0:6):8,0);
            if (initialFocus==null && row.isEnabled()) initialFocus=row;
        }
        open();
    }

    static AppPrompt choose(MainActivity host, String title, String[] items, int selected,
                       IntConsumer choose, Runnable onDismiss) {
        return choose(host,title,items,selected,choose,onDismiss,null);
    }

    static AppPrompt choose(MainActivity host,String title,String[] items,int selected,
                            IntConsumer choose,Runnable onDismiss,String[] reactions) {
        return choices(host,title,items,selected,choose,onDismiss,reactions,"");
    }

    static AppPrompt choices(MainActivity host,String title,String[] items,int selected,
                            IntConsumer choose,Runnable onDismiss,String[] reactions,String hint) {
        AppPrompt prompt = new AppPrompt(host, title, false, false,Style.MENU);
        if(reactions!=null)prompt.privatePanel();
        prompt.afterClose = onDismiss;
        ListView list = new ListView(host);
        list.setDivider(new ColorDrawable(Color.TRANSPARENT));
        list.setDividerHeight(prompt.dp(5));
        list.setSelector(new ColorDrawable(Color.TRANSPARENT));
        list.setAdapter(new ArrayAdapter<String>(host, android.R.layout.simple_list_item_1, items) {
            @Override public View getView(int index, View recycled, ViewGroup parent) {
                TextView row = (TextView) recycled;
                if (row == null) {
                    row = prompt.label("", prompt.unit, prompt.ink, false);
                    row.setMaxLines(3);
                    row.setMinimumHeight(prompt.dp(48));
                    row.setPadding(prompt.dp(12), prompt.dp(10), prompt.dp(12), prompt.dp(10));
                }
                int radius = prompt.corners(Math.round(prompt.unit*1.6f));
                int fill = index == selected ? prompt.ink : prompt.rowFill;
                int foreground = index == selected ? prompt.surface : prompt.ink;
                StateListDrawable states = new StateListDrawable();
                states.addState(new int[]{android.R.attr.state_pressed},prompt.rounded(fill,radius,foreground,2));
                states.addState(new int[]{android.R.attr.state_selected},prompt.rounded(fill,radius,foreground,2));
                states.addState(new int[]{android.R.attr.state_hovered},prompt.rounded(fill,radius,foreground,1));
                states.addState(new int[]{},prompt.rounded(fill,radius,0,0));
                row.setBackground(states);
                row.setTextColor(foreground);
                row.setText(index == selected ? host.getString(R.string.selected_option, items[index]) : items[index]);
                row.setTypeface(index == selected ? Typeface.DEFAULT_BOLD : Typeface.DEFAULT);
                if(reactions!=null){
                    String reaction=index<reactions.length?reactions[index]:null;
                    row.setCompoundDrawablePadding(prompt.dp(10));
                    row.setCompoundDrawables(null,null,ReactionIcon.load(host,reaction,prompt.dp(38)),null);
                }
                return row;
            }
        });
        list.setOnItemClickListener((parent, row, index, id) -> prompt.finish(() -> choose.accept(index)));
        if (selected >= 0) list.setSelection(selected);
        if (!hint.isEmpty()) prompt.put(prompt.body,prompt.copy(hint),FILL,WRAP,0,0);
        prompt.put(prompt.body, list, FILL, WRAP, 8, 1);
        if (items.length>0) prompt.initialFocus = list;
        prompt.open();
        return prompt;
    }
}
