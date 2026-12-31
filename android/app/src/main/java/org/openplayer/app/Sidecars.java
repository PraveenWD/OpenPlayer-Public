package org.openplayer.app;

import android.net.Uri;
import android.view.View;
import android.widget.FrameLayout;

import androidx.media3.common.C;
import androidx.media3.common.Format;
import androidx.media3.common.MimeTypes;
import androidx.media3.common.Player;
import androidx.media3.common.text.Cue;
import androidx.media3.extractor.text.DefaultSubtitleParserFactory;
import androidx.media3.extractor.text.Subtitle;
import androidx.media3.extractor.text.SubtitleParser;
import androidx.media3.ui.PlayerView;
import androidx.media3.common.text.CueGroup;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.Collections;
import java.util.List;
import java.util.Locale;

import static android.view.ViewGroup.LayoutParams.MATCH_PARENT;

/**
 * Keep an index for just the selected local caption file. A seek can land in
 * the middle of a cue with no following cue in the decoder's buffer. Looking
 * up the current timestamp also works during pause and after a language switch.
 */
@androidx.annotation.OptIn(markerClass = androidx.media3.common.util.UnstableApi.class)
final class Sidecars implements Player.Listener {
    private static final String[] CODEPAGES={"UTF-8","windows-1252","windows-1250","windows-1251","windows-1256","Shift_JIS","GB18030","EUC-KR"};
    // Keep a byte order mark authoritative. Explicit legacy choices should
    // never damage an already valid UTF-8 subtitle in another language.
    static byte[] textBytes(byte[] raw,int page) throws IOException {
        if(raw.length>=2&&((raw[0]==(byte)0xff&&raw[1]==(byte)0xfe)||(raw[0]==(byte)0xfe&&raw[1]==(byte)0xff))){
            return new String(raw,java.nio.charset.StandardCharsets.UTF_16).getBytes(java.nio.charset.StandardCharsets.UTF_8);
        }
        if(page<=0||page>=CODEPAGES.length)return raw;
        try {
            java.nio.charset.StandardCharsets.UTF_8.newDecoder().decode(java.nio.ByteBuffer.wrap(raw));
            return raw;
        }catch(java.nio.charset.CharacterCodingException legacy){
            if(!java.nio.charset.Charset.isSupported(CODEPAGES[page]))throw new IOException("Unavailable subtitle encoding");
            return new String(raw,java.nio.charset.Charset.forName(CODEPAGES[page])).getBytes(java.nio.charset.StandardCharsets.UTF_8);
        }
    }
    private static final int MAX_FILE = 4 * 1024 * 1024;
    private final MainActivity host;
    private final CaptionLayer layer;
    private final Playback clock;
    private final Runnable update = this::sync;
    private Subtitle index;
    private Player player;
    private int revision;
    private String selected;
    private List<Cue> visible = Collections.emptyList();

    Sidecars(MainActivity host, PlayerView view, Playback clock) {
        this.host = host;
        this.clock = clock;
        layer = new CaptionLayer(host);
        if (view.getSubtitleView() != null) view.getSubtitleView().setVisibility(View.GONE);
        layer.setVisibility(View.GONE);
        FrameLayout content = view.findViewById(androidx.media3.ui.R.id.exo_content_frame);
        content.addView(layer, new FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT));
    }

    @Override public void onCues(CueGroup group) {
        if(player!=null&&!active())display(group.cues);
    }

    void attach(Player source) {
        player = source;
        player.addListener(this);
        if(!active())display(player.getCurrentCues().cues);
    }

    void detach() {
        revision++;
        layer.removeCallbacks(update);
        if (player != null) player.removeListener(this);
        player = null;
        index = null;
        display(Collections.emptyList());
    }

    void setPadding(float fraction) { layer.setBottomPaddingFraction(fraction); }
    List<Cue> cues() { return visible; }
    boolean active() { return selected != null; }
    boolean matches(JSONObject track) { return track.optString("location").equals(selected); }

    private Subtitle read(JSONObject track) throws IOException {
        Uri file = Uri.parse(track.optString("location"));
        String name = track.optString("name").toLowerCase(Locale.ROOT);
        String type;
        if (name.endsWith(".srt")) type = MimeTypes.APPLICATION_SUBRIP;
        else if (name.endsWith(".vtt")) type = MimeTypes.TEXT_VTT;
        else if (name.endsWith(".ssa") || name.endsWith(".ass")) type = MimeTypes.TEXT_SSA;
        else if (name.endsWith(".ttml") || name.endsWith(".dfxp")) type = MimeTypes.APPLICATION_TTML;
        else throw new IOException("Unsupported subtitle format");
        Format format = new Format.Builder().setSampleMimeType(type).build();
        SubtitleParser parser = new DefaultSubtitleParserFactory().create(format);
        try (InputStream stream = LocalTracks.open(host, file);
             ByteArrayOutputStream content = new ByteArrayOutputStream()) {
            if (stream == null) throw new IOException("Couldn't read subtitles");
            byte[] block = new byte[8192];
            int size;
            while ((size = stream.read(block)) != -1) {
                if (content.size() + size > MAX_FILE) throw new IOException("Subtitle file is too large");
                content.write(block, 0, size);
            }
            byte[] bytes = content.toByteArray();
            if(!MimeTypes.APPLICATION_TTML.equals(type))
                bytes=textBytes(bytes,Options.index(host,"encoding",0,CODEPAGES.length));
            Subtitle result = parser.parseToLegacySubtitle(bytes, 0, bytes.length);
            if (result.getEventTimeCount() == 0) throw new IOException("Empty subtitles");
            return result;
        }
    }

    void choose(JSONObject track) {
        int token = ++revision;
        selected = track == null ? null : track.optString("location");
        index = null;
        layer.removeCallbacks(update);
        display(Collections.emptyList());
        if (track == null) return;
        host.work(() -> {
            try {
                Subtitle loaded = read(track);
                host.runOnUiThread(() -> {
                    if (token != revision || player == null) return;
                    index = loaded;
                    sync();
                });
            } catch (IOException | RuntimeException e) {
                host.runOnUiThread(() -> {
                    if (token != revision || player == null) return;
                    selected = null;
                    host.toast("Cannot read " + track.optString("name") + ". Check access, format and size (4 MiB max).");
                });
            }
        });
    }

    private void display(List<Cue> cues) {
        if (visible == cues) return;
        visible = cues;
        layer.setCues(visible);
        layer.setVisibility(visible.isEmpty() ? View.GONE : View.VISIBLE);
    }

    void sync() {
        layer.removeCallbacks(update);
        if (player == null || index == null) return;
        long now = clock.captionTimeMs(player.getCurrentPosition()) * 1000L;
        display(index.getCues(now));
        int next = index.getNextEventTimeIndex(now);
        if (player.isPlaying() && next != C.INDEX_UNSET) {
            long wait = (long) ((index.getEventTime(next) - now) / (1000.0 * player.getPlaybackParameters().speed));
            layer.postDelayed(update, Math.max(8, Math.min(5000, wait)));
        }
    }

    @Override public void onEvents(Player player, Player.Events events) {
        if (events.containsAny(Player.EVENT_POSITION_DISCONTINUITY, Player.EVENT_PLAYBACK_STATE_CHANGED,
                Player.EVENT_IS_PLAYING_CHANGED, Player.EVENT_PLAYBACK_PARAMETERS_CHANGED)) sync();
    }
}
