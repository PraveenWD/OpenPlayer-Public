package org.openplayer.app;

import android.content.Context;
import android.net.Uri;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;

/** A local transfer directory for TVs that only expose the DocumentsStub. */
final class LocalTracks {
    static final String DIRECTORY = "Android/media/" + BuildConfig.APPLICATION_ID + "/Subtitles";

    @SuppressWarnings("deprecation")
    private static List<File> roots(Context context) {
        List<File> roots = new ArrayList<>();
        for (File volume : context.getExternalMediaDirs()) {
            if (volume == null) continue;
            File root = new File(volume, "Subtitles");
            if (root.isDirectory() || root.mkdirs()) roots.add(root);
        }
        return roots;
    }

    static List<File> list(Context context) {
        List<File> tracks = new ArrayList<>();
        for (File dir : roots(context)) {
            File[] files = dir.listFiles();
            if (files == null) continue;
            for (File file : files) {
                if (file.isFile() && Imports.isSubtitle(file.getName())) tracks.add(file);
            }
        }
        tracks.sort(Comparator.comparing(File::getName, String.CASE_INSENSITIVE_ORDER));
        return tracks;
    }

    static JSONObject track(File file) throws JSONException {
        return new JSONObject().put("name", file.getName()).put("location", Uri.fromFile(file).toString());
    }

    static void match(List<File> files, long id, String name) throws JSONException {
        int dot = name.lastIndexOf('.');
        if (dot < 1 || files.isEmpty()) return;
        String prefix = name.substring(0, dot + 1).toLowerCase(Locale.ROOT);
        JSONArray matches = new JSONArray();
        for (File file : files) {
            if (file.getName().toLowerCase(Locale.ROOT).startsWith(prefix)) matches.put(track(file));
            if (matches.length() == 32) break;
        }
        if (matches.length() > 0) Catalog.attach(id, matches);
    }

    static InputStream open(Context context, Uri uri) throws IOException {
        if ("content".equals(uri.getScheme())) return context.getContentResolver().openInputStream(uri);
        // Only file URIs created by our own transfer-folder importer are valid.
        // External VIEW intents are limited to content URIs.
        if ("file".equals(uri.getScheme()) && uri.getPath() != null) {
            File file = new File(uri.getPath()).getCanonicalFile();
            for (File dir : roots(context)) {
                if (dir.getCanonicalFile().equals(file.getParentFile()) && Imports.isSubtitle(file.getName())) {
                    return new FileInputStream(file);
                }
            }
        }
        throw new IOException("Invalid subtitle location");
    }
}
