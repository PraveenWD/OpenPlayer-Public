package org.openplayer.app;

import android.os.Build;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import java.util.LinkedHashMap;
import java.util.Map;

/** Only known preference IDs and bounded indices can cross from the bundled UI. */
final class PreferencesModel {
    static final String ONLINE_HELP="Cinemeta, Wikidata, MetaHub and Wikimedia can see your IP when loading titles, cast and posters. "
            +"These lookups do not use the Stream proxy. Turn off for local artwork only.";
    private static final String[] BOOL={"Off","On"};
    static final class Field {
        final String id, title, hint;
        final String[] labels;
        final int initial;
        boolean toggle(){return labels==BOOL;}
        Field(String id,String title,int initial,String[] labels,String hint) {
            this.id=id;this.title=title;this.hint=hint;this.labels=labels;this.initial=initial;
        }
    }
    private final Map<String,Map<String,Field>> groups=new LinkedHashMap<>();
    private Map<String,Field> section;

    PreferencesModel(boolean tv) {
        group("Home");
        toggle("genreRows","Group by genre",true,"Show each title in its main genre. Unmatched titles stay in Local.");
        toggle("previews","Autoplay previews",true,"Plays short previews on Home and title pages. Disabled in low memory mode.");
        toggle("previewSound","Preview sound",true,"Plays sound during previews. The speaker button also changes this setting.");
        toggle("online","Online title details",false,ONLINE_HELP);

        group("Stream");
        toggle("streamRam","RAM cache",true,"Load upcoming video in memory for smoother playback. Up to 24 MB, or 8 MB in low memory mode. Applies to the next stream.");
        toggle("streamDisk","Disk cache",false,"Reuse recent chunks when you seek back. Up to 128 MB of temporary encrypted storage, cleared when you close the stream.");
        group("Playback");
        add("rate","Playback speed",2,Options.SPEEDS,"");
        toggle("resume","Remember position",true,"");
        toggle("backgroundAudio","Play audio in background",true,"Keep listening to videos and streams when you leave the app. Picture in picture takes priority.");
        toggle("autonext","Play next episode",true,"");
        toggle("nextMovie","Play next movie",false,"Play the next release in the series, then a newer film in the same genre.");
        add("repeat","Repeat",0,new String[]{"Off","Current video","Series"},"Repeat takes priority over automatic next episode.");
        add("sleep","Sleep timer",0,new String[]{"Off","15 min","30 min","45 min","60 min","90 min"},"Starts at Play and continues across episodes. Change the active timer in Playback info.");
        toggle("low","Low memory mode",false,"Reduces buffering and motion. Turns off previews and scrub thumbnails. Keeps video resolution.");

        group("Appearance");
        add("theme","Theme",2,new String[]{"Dark","Light","OLED Black","Monochrome","System"},"System follows the device appearance. Monochrome leaves video and artwork in colour.");
        add("accent","Accent colour",0,new String[]{"Red","Custom"},"");
        add("interfaceSize","Text size",0,new String[]{"Default","Small","Large"},"");
        add("corners","Corners",2,new String[]{"Default","Square","Rounded"},"");
        add("motion","Animations",0,new String[]{"System","Reduced","Off"},"");

        add("motionSpeed","Animation speed",1,new String[]{"Slow","Normal","Fast"},"Changes menus and transitions. Video speed stays the same.");
        toggle("smoothMotion","Smooth animations",true,"Ease in and out when browsing. Turn off for simpler movement.");

        group("Controls");
        if(!tv)add("home","Home layout",0,new String[]{"Classic","Full bleed"},"");
        add("hide","Hide controls after",Options.DEFAULT_HIDE,Options.HIDE_TIMES,"");
        add("skip","Skip interval",1,new String[]{"5 seconds","10 seconds","15 seconds","30 seconds"},"");
        toggle("hold","Hold for 2×",true,"Release to restore your previous speed and play state.");
        if (!tv) {
            toggle("doubleTap","Double tap to skip",true,"");
            toggle("gestures","Swipe gestures",true,"Swipe horizontally to seek. Swipe vertically on the left for brightness or right for volume.");
        }

        group("Auto pause");
        toggle(tv?"pauseControls":"pausePhoneControls","Player controls",false,
                tv?"":"Pause when you tap to show controls. Tap the video again to resume.");
        toggle("pauseMoments","Moments",false,"");
        toggle("pauseSpeed","Playback speed",false,"");
        toggle("pauseTracks","Audio & subtitles",false,"");
        toggle("pauseEpisodes","Episodes",false,"");
        toggle("pauseInfo","Playback info & tools",false,"");

        group("Video");
        add("fit","Picture size",0,Options.FIT,"Default on this device. Fill crops the edges. Stretch changes proportions.");
        add("aspect","Aspect ratio",0,PictureFilter.CROPS,"Changes the display proportions in Fit and Fill. Stretch uses the full screen.");
        add("crop","Video crop",0,PictureFilter.CROPS,"Centre crop after rotation. Applies to the next video.");
        add("zoom","Video zoom",0,VideoSurface.ZOOMS,"Zoom the centre of the picture. Subtitles stay the same size.");
        add("videoMode","Video decoder",0,Options.MODES,"Auto uses the device decoder first. Try software for a file with a black picture.");
        add("frameTiming","Frame timing",Options.KEEP_FRAMES,Options.FRAME_TIMING,Options.FRAMES_HELP);
        add("refresh","Refresh rate",0,new String[]{"Match high frame rates","Prefer 120 Hz","System default"},
                "Requests a compatible screen mode for this window. Actual refresh rate depends on the device.");
        add("rotation","Video rotation",0,PictureFilter.ROTATIONS,"Rotate clockwise on the next video.");
        add("flip","Flip video",0,PictureFilter.FLIPS,"Mirror the picture on the next video.");

        add("deinterlace","Deinterlacing",0,new String[]{"Auto","On","Off"},
                "Auto leaves it to the decoder. On smooths alternate scan lines. Off skips the extra filter.");

        group("Picture");
        toggle("advancedBrightness","Advanced brightness",false,"Show the sun button in the player. Adjust each video from 0% to 200%. 100% is the original picture.");
        toggle("lightSmart","Smart brightness",true,"");
        toggle("lightShadows","Shadow enhancement",true,"");
        toggle("lightHighlights","Highlight protection",true,"");
        toggle("lightContrast","Dynamic contrast",true,"");
        add("lightHdr","HDR mode",0,new String[]{"Auto","Original"},"Choose Original to keep HDR videos at their original brightness.");
        add("denoise","Video noise reduction",0,new String[]{"Off","Light","Medium","Strong"},"Smooths grain in flat areas. Extra GPU work. Applies to the next video.");
        add("enhance","Video enhancement",0,new String[]{"Off","Subtle","Balanced","Strong"},"Sharpens edges without changing the resolution. Extra GPU work. Applies to the next video.");
        add("brightness","Brightness",0,PictureFilter.LEVELS,"Adjusts the video picture without changing screen brightness.");
        add("contrast","Contrast",0,PictureFilter.LEVELS,"");
        add("saturation","Saturation",0,PictureFilter.LEVELS,"");
        add("hue","Hue",0,PictureFilter.LEVELS,"");
        add("gamma","Gamma",0,PictureFilter.LEVELS,"Adjusts midtones. Picture changes apply to the next video.");

        group("Audio");
        add("audioVisual","Audio visual",0,new String[]{"Bloom","Silk","Orbit","Still"},
                "Animation for audio playback on this screen. Sound and video quality stay unchanged.");
        toggle("boostSound","Boost sound",false,"Allow up to 200% for quiet tracks. Loud sounds may clip. Encoded audio stays at the original level.");
        add("audio","Audio language",0,Options.LANGS,"");
        add("audioMode","Audio decoder",0,Options.MODES,"Try Software first if a track is silent.");
        if (tv) {
            add("tvSound","Audio output",0,Options.TV_SOUND,Options.TV_HELP);
        } else {
            add("channels","Audio output",0,Options.PHONE_SOUND,
                    "Choose a speaker layout or listen to one side of a stereo mix. Your device determines the output.");
            add("spatialMode","Spatial audio",0,Options.SPATIAL,Options.SPATIAL_HELP);
        }
        toggle("surround","Dolby Atmos · Auto",true,"Prefer a supported immersive track in the selected language. Your audio system determines the output.");
        add("restore","Audio enhancement",0,RestoreProcessor.MODES,
                "Studio surround adds depth and balances dialogue. Start at low volume. Applies on next play. Passthrough stays original.");
        add("audioNoise","Audio noise reduction",0,RestoreProcessor.NOISE,"Auto reduces hiss in Quiet recordings and Studio surround.");
        add("hum","Hum filter",0,RestoreProcessor.HUM,"Choose the frequency of a steady electrical buzz.");
        add("repair","Click and clipping repair",0,RestoreProcessor.REPAIR,"Softens short clicks and clipped peaks.");
        add("harmonics","Harmonic enhancement",0,RestoreProcessor.TONE,"Adds bass or brighter highs.");
        add("stereoWidth","Stereo width",0,RestoreProcessor.WIDTH,"Adds space to mono or stereo sound.");
        add("eq","Equalizer",0,GraphicEqualizer.PRESETS,
                "Presets use your device’s equalizer. Custom adjusts decoded audio. Passthrough keeps the original sound.");
        toggle("pitch","Preserve audio pitch",true,"Keep voices at their original pitch when playback speed changes.");
        add("gain","ReplayGain",0,new String[]{"Off","Track","Album"},
                "Balances decoded audio using gain tags in the file. No change when a tag is missing.");
        add("compressor","Audio compressor",0,DynamicsProcessor.LEVELS,
                "Soften loud peaks on decoded audio. HDMI passthrough keeps the original signal.");
        add("normalize","Volume normalization",0,DynamicsProcessor.LEVELS,
                "Gradually balance quiet and loud sections. Applies to decoded audio on next play.");
        toggle("silence","Skip silence",false,"For spoken videos. May affect timing with external playback devices.");
        toggle("noisy","Pause on headphone disconnect",true,"");
        toggle("volumeSave","Remember app volume",false,"");

        group("Graphic equalizer");
        add("eqPreamp","Preamp",0,GraphicEqualizer.LEVELS,
                "Changing a level selects Custom for the next video. Lower the preamp if boosted bands distort.");
        for(int hz:GraphicEqualizer.FREQUENCIES)
            add("eq"+hz,hz>=1000?hz/1000+" kHz":hz+" Hz",0,GraphicEqualizer.LEVELS,"");

        group("Subtitles");
        toggle("captions","Show subtitles",true,"");
        add("text","Subtitle language",0,Options.LANGS,"");
        add("size","Subtitle size",1,new String[]{"Small","Normal","Large","Extra large"},"");
        add("subtitleFont","Subtitle font",0,new String[]{"System","Sans serif","Serif","Monospace"},
                "Android caption preferences take priority when enabled.");
        add("ink","Text colour",0,new String[]{"White","Yellow","Off white","Green"},"");
        add("subtitlePosition","Subtitle position",0,new String[]{"Bottom","Centre","Top"},"Applies to text subtitles.");
        add("subtitleAlignment","Text alignment",0,new String[]{"Centre","Left","Right"},"");
        add("subtitleOutline","Text outline",0,new String[]{"Normal","Thin","Thick","Off"},"");
        add("background","Subtitle background",0,new String[]{"Transparent","Shadow","Black"},"");
        add("position","Bottom margin",1,new String[]{"Low","Normal","High"},"");

        add("encoding","Text encoding",0,new String[]{"Auto","Western European","Central European","Cyrillic","Arabic","Japanese","Simplified Chinese","Korean"},
                "Fallback for SRT, VTT and ASS files when the text is not UTF-8.");
        add("styling","Styled subtitles",0,new String[]{"Original","Override styles","Plain text"},
                "Override replaces embedded styling. Plain text also ignores file placement.");

        group("Files");
        toggle("filter","Movies & series only",true,"Only applies to device scans. Files and folders you choose are always included.");
        toggle("autoscan","Scan at launch",false,"Requires local video access.");

    }
    private void group(String title) {
        section=new LinkedHashMap<>();
        groups.put(title,section);
    }
    private void add(String key,String name,int initial,String[] labels,String hint) {
        section.put(key,new Field(key,name,initial,labels,hint));
    }
    private void toggle(String key,String name,boolean value,String hint) {add(key,name,value?1:0,BOOL,hint);}
    Iterable<Field> controls(String group){return groups.get(group).values();}
    static int current(MainActivity host, Field f) {
        if(f.id.equals("spatialMode"))return Options.spatial(host);
        if(f.id.equals("tvSound"))return Options.tvSound(host);
        if(f.id.equals("styling"))return Options.styling(host);
        return f.toggle()?(Options.enabled(host,f.id,f.initial!=0)?1:0):
                Options.index(host,f.id,f.initial,f.labels.length);
    }
    Iterable<String> groupNames(MainActivity host) {
        if(Build.VERSION.SDK_INT>=31 && host.canFloat() && !groups.get("Playback").containsKey("autoPip")) {
            groups.get("Playback").put("autoPip",new Field("autoPip","Automatic picture in picture",0,BOOL,
                    "Keep playing video or received audio in a small window when you return home."));
        }
        return groups.keySet();
    }
    JSONArray get(MainActivity host) throws JSONException {
        JSONArray result=new JSONArray();
        for (String group:groupNames(host)) {
            JSONArray entries=new JSONArray();
            for (Field f:controls(group)) {
                int index=current(host,f);
                JSONArray choices=new JSONArray(f.labels);
                if(f.id.equals("accent")){
                    int colour=Options.index(host,"accent",0,0x1000001);
                    index=colour>0?1:0;
                    if(colour>0)choices.put(1,String.format(java.util.Locale.ROOT,"#%06X",colour-1));
                }
                entries.put(new JSONObject().put("key",f.id).put("label",f.title).put("hint",f.hint)
                        .put("index",index).put("values",choices));
            }
            result.put(new JSONObject().put("name",group).put("settings",entries));
        }
        return result;
    }
    void set(MainActivity host,String key,int index) {
        if(!save(host,key,index))return;
        if ("online".equals(key)&&index==0) host.facts.cancel();
        if ("autoscan".equals(key)&&index==1) host.pick(MainActivity.INDEX);
    }
    boolean save(android.content.Context context,String key,int index) {
        for (Map<String,Field> fields:groups.values()) {
            Field field=fields.get(key);
            if(field==null||index<0||index>=(key.equals("accent")?0x1000001:field.labels.length))continue;
            if(field.labels==BOOL) Options.store(context).edit().putBoolean(key,index==1).apply();
            else {
                android.content.SharedPreferences.Editor update=Options.store(context).edit().putInt(key,Options.storedIndex(key,index));
                if(field.labels==GraphicEqualizer.LEVELS)update.putInt("eq",GraphicEqualizer.CUSTOM);
                update.apply();
            }
            return true;
        }
        return false;
    }
}
