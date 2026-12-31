package org.openplayer.app;

import android.content.ClipData;
import android.content.Context;
import android.content.ContentResolver;
import android.content.ContentUris;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.provider.MediaStore;
import android.provider.OpenableColumns;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.List;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.Locale;
import java.util.Set;
import java.util.regex.Pattern;

/** The only inputs are content URIs chosen by the user or the local video index. */
final class Imports {
    private static final Pattern VIDEO = Pattern.compile(
            "(?i).+\\.(mp4|m4v|mkv|webm|avi|mov|ts|m2ts|mts|3gp|mpg|mpeg|flv|wmv|ogv|vob|mxf|3g2|3gpp|asf|f4v|m2v|mpe|m1v|m2p|divx|rm|rmvb|ogm|dv|m2t|m4s|h264|h265|hevc|av1|ivf|y4m)$");
    private static final Pattern TEXT = Pattern.compile("(?i).+\\.(srt|vtt|ass|ssa|ttml|dfxp)$");
    private final ContentResolver resolver;
    private final Context app;
    private final boolean filter;
    private final List<File> transfers;
    private JSONArray batch = new JSONArray();
    private final List<String> volumes = new ArrayList<>();
    long firstId;
    int count, skipped;
    boolean temporary;

    Imports(Context context, boolean tv) {
        app = context.getApplicationContext();
        resolver = context.getContentResolver();
        filter = Options.enabled(context, "filter", true);
        transfers = tv ? LocalTracks.list(context) : java.util.Collections.emptyList();
    }

    static boolean isSubtitle(String name) { return TEXT.matcher(name).matches(); }

    private void retain(Uri uri) {
        try {
            resolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION);
        } catch (SecurityException | UnsupportedOperationException e) {
            temporary = true;
        }
    }

    private static JSONObject source(Uri uri, String name) throws JSONException {
        return new JSONObject().put("location", uri.toString()).put("name", name);
    }

    private void add(Uri uri, String name) throws JSONException {
        add(uri, name, null);
    }

    private void add(Uri uri, String name, String volume) throws JSONException {
        batch.put(source(uri, name));
        volumes.add(volume);
        if (batch.length() >= 160) flush();
    }

    private JSONArray flush() throws JSONException {
        if (batch.length() == 0) return new JSONArray();
        JSONArray ids = Catalog.add(batch);
        if (!volumes.isEmpty()) LibraryRefresh.remember(app, ids, volumes);
        volumes.clear();
        if (firstId == 0) firstId = ids.getLong(0);
        if (!transfers.isEmpty()) {
            for (int i = 0; i < ids.length(); i++) {
                LocalTracks.match(transfers, ids.getLong(i), batch.getJSONObject(i).getString("name"));
            }
        }
        count += ids.length();
        batch = new JSONArray();
        return ids;
    }

    private String displayName(Uri uri) {
        try (Cursor cursor = resolver.query(uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst() && !cursor.isNull(0)) return cursor.getString(0);
        } catch (RuntimeException ignored) { }
        String fallback = uri.getLastPathSegment();
        return fallback == null ? "Video" : fallback;
    }

    void selected(Intent result, long subtitleFor) throws JSONException {
        Set<Uri> choices = new LinkedHashSet<>();
        if (result.getData() != null) choices.add(result.getData());
        ClipData clip = result.getClipData();
        if (clip != null) {
            for (int i = 0; i < clip.getItemCount(); i++) choices.add(clip.getItemAt(i).getUri());
        }
        JSONArray subs = new JSONArray();
        for (Uri uri : choices) {
            if (uri == null || !"content".equals(uri.getScheme())) { skipped++; continue; }
            String name = displayName(uri);
            if (subtitleFor != 0) {
                if (!TEXT.matcher(name).matches()) { skipped++; continue; }
                retain(uri);
                subs.put(source(uri, name));
            } else {
                retain(uri);
                add(uri, name);
            }
        }
        if (subtitleFor == 0) flush();
        else if (subs.length() > 0) {
            Catalog.attach(subtitleFor, subs);
            count = subs.length();
        }
    }

    private void include(JSONArray files, List<String> sources) throws JSONException {
        JSONArray indexes = Catalog.discover(files);
        skipped += files.length() - indexes.length();
        for (int i = 0; i < indexes.length(); i++) {
            int index = indexes.getInt(i);
            JSONObject file = files.getJSONObject(index);
            add(Uri.parse(file.getString("location")), file.getString("name"), sources.get(index));
        }
    }

    void device() throws JSONException {
        Uri base = MediaStore.Video.Media.EXTERNAL_CONTENT_URI;
        String[] columns = {MediaStore.Video.Media._ID, MediaStore.Video.Media.DISPLAY_NAME,
                MediaStore.Video.Media.DURATION, MediaStore.Video.Media.SIZE, MediaStore.Video.Media.BUCKET_DISPLAY_NAME,
                LibraryRefresh.volumeColumn()};
        JSONArray candidates = new JSONArray();
        List<String> sources = new ArrayList<>();
        try (Cursor cursor = resolver.query(base, columns, null, null, MediaStore.Video.Media.DATE_ADDED + " ASC")) {
            if (cursor == null) return;
            while (cursor.moveToNext()) {
                if (cursor.isNull(1)) continue;
                Uri uri = ContentUris.withAppendedId(base, cursor.getLong(0));
                String name = cursor.getString(1);
                String volume = LibraryRefresh.volume(app, cursor.getString(5));
                if (!filter) { add(uri, name, volume); continue; }
                sources.add(volume);
                candidates.put(source(uri, name).put("duration", Math.max(0, cursor.getLong(2)))
                        .put("bytes", Math.max(0, cursor.getLong(3)))
                        .put("folder", cursor.isNull(4) ? "" : cursor.getString(4)));
                if (candidates.length() >= 160) {
                    include(candidates, sources);
                    candidates = new JSONArray();
                    sources.clear();
                }
            }
        }
        if (candidates.length() > 0) include(candidates, sources);
        flush();
    }

    void folder(Uri tree) throws JSONException {
        if (tree == null || !"content".equals(tree.getScheme())) return;
        retain(tree);
        ArrayDeque<String> directories = new ArrayDeque<>();
        Set<String> visited = new HashSet<>();
        directories.add(DocumentsContract.getTreeDocumentId(tree));
        String[] columns = {Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE};
        while (!directories.isEmpty() && !Thread.currentThread().isInterrupted()) {
            String id = directories.removeFirst();
            if (!visited.add(id)) continue;
            Uri directory = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id);
            JSONArray subtitles = new JSONArray();
            try (Cursor cursor = resolver.query(directory, columns, null, null, null)) {
                if (cursor == null) { skipped++; continue; }
                while (cursor.moveToNext()) {
                    String key = cursor.getString(0);
                    String name = cursor.getString(1);
                    String mime = cursor.getString(2);
                    if (key == null || name == null) continue;
                    if (Document.MIME_TYPE_DIR.equals(mime)) {
                        directories.addLast(key);
                    } else {
                        Uri uri = DocumentsContract.buildDocumentUriUsingTree(tree, key);
                        if (TEXT.matcher(name).matches()) subtitles.put(source(uri, name));
                        else if ((mime != null && mime.startsWith("video/")) || VIDEO.matcher(name).matches()) {
                            batch.put(source(uri, name));
                        }
                    }
                }
            } catch (SecurityException | IllegalArgumentException error) {
                skipped++;
            }
            JSONArray files = batch;
            JSONArray ids = flush();
            if (subtitles.length() == 0) continue;
            for (int i = 0; i < files.length(); i++) {
                String file = files.getJSONObject(i).getString("name").toLowerCase(Locale.ROOT);
                int dot = file.lastIndexOf('.');
                if (dot < 0) continue;
                String prefix = file.substring(0, dot + 1);
                JSONArray matching = new JSONArray();
                for (int j = 0; j < subtitles.length() && matching.length() < 32; j++) {
                    JSONObject sub = subtitles.getJSONObject(j);
                    if (sub.getString("name").toLowerCase(Locale.ROOT).startsWith(prefix)) matching.put(sub);
                }
                if (matching.length() > 0) Catalog.attach(ids.getLong(i), matching);
            }
        }
    }
}
