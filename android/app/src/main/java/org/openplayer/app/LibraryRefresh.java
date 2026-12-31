package org.openplayer.app;

import android.Manifest;
import android.content.Context;
import android.content.SharedPreferences;
import android.content.UriPermission;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.os.storage.StorageManager;
import android.os.storage.StorageVolume;
import android.provider.DocumentsContract;
import android.provider.MediaStore;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;

/** A missing row is meaningful only inside an available, fully readable source.
 * Never open a network provider or request a new permission during Refresh. */
final class LibraryRefresh {
    private static final String PRIMARY = "external_primary";
    private final Context context;
    private final Set<String> mounted = new HashSet<>();
    private final Map<Uri,List<Catalog.Video>> folders = new HashMap<>();
    private final List<Catalog.Video> indexed = new ArrayList<>();
    private final Set<Uri> grants = new HashSet<>();
    private final JSONArray missing = new JSONArray();
    boolean unavailable;

    LibraryRefresh(Context app) {
        context = app;
        for (UriPermission grant : app.getContentResolver().getPersistedUriPermissions()) {
            if (grant.isReadPermission()) grants.add(grant.getUri());
        }
        if (Build.VERSION.SDK_INT >= 29) mounted.addAll(MediaStore.getExternalVolumeNames(app));
        else if (readable(Environment.getExternalStorageState())) mounted.add(PRIMARY);
        StorageManager storage = app.getSystemService(StorageManager.class);
        if (storage != null) for (StorageVolume volume : storage.getStorageVolumes()) {
            if (!readable(volume.getState())) continue;
            if (volume.isPrimary()) mounted.add(PRIMARY);
            else if (volume.getUuid() != null) mounted.add(volume.getUuid().toLowerCase(Locale.ROOT));
        }
    }

    private static boolean readable(String state) {
        return Environment.MEDIA_MOUNTED.equals(state) || Environment.MEDIA_MOUNTED_READ_ONLY.equals(state);
    }

    static String volumeColumn() {
        return Build.VERSION.SDK_INT >= 29 ? MediaStore.MediaColumns.VOLUME_NAME : MediaStore.MediaColumns.DATA;
    }

    static String volume(Context app, String value) {
        if (value == null || value.isEmpty()) return null;
        if (Build.VERSION.SDK_INT >= 29) return value.toLowerCase(Locale.ROOT);
        // Before Android 10 DATA is a local path. Never retain the path.
        StorageManager manager = app.getSystemService(StorageManager.class);
        StorageVolume drive;
        try {
            drive = manager == null ? null : manager.getStorageVolume(new File(value));
        } catch (RuntimeException unavailable) {
            return null;
        }
        if (drive == null) return null;
        return drive.isPrimary() ? PRIMARY : drive.getUuid() == null ? null :
                drive.getUuid().toLowerCase(Locale.ROOT);
    }

    private static SharedPreferences sources(Context context) {
        return context.getSharedPreferences("library-volumes", Context.MODE_PRIVATE);
    }

    static void remember(Context app, JSONArray ids, List<String> values) throws JSONException {
        if (values.size() != ids.length()) return;
        SharedPreferences.Editor editor = sources(app).edit();
        for (int i=0; i<values.size(); i++) {
            String name = values.get(i);
            if (name != null && !name.isEmpty()) editor.putString(Long.toString(ids.getLong(i)), name);
        }
        editor.apply();
    }

    private void absent(Catalog.Video item) throws JSONException {
        missing.put(new JSONObject().put("id", item.id).put("location", item.uri.toString()));
    }

    private boolean fullAccess() {
        String access = Build.VERSION.SDK_INT >= 33 ? Manifest.permission.READ_MEDIA_VIDEO :
                Manifest.permission.READ_EXTERNAL_STORAGE;
        return context.checkSelfPermission(access) == PackageManager.PERMISSION_GRANTED;
    }

    static boolean complete(Cursor cursor) {
        return cursor != null && !cursor.getExtras().getBoolean(DocumentsContract.EXTRA_LOADING, false)
                && !cursor.getExtras().containsKey(DocumentsContract.EXTRA_ERROR);
    }

    static boolean missingIndexed(boolean full, String volume, Set<String> mounted, boolean present) {
        return full && !present && volume != null && mounted.contains(volume);
    }

    private void checkIndex() throws JSONException {
        if (indexed.isEmpty()) return;
        if (!fullAccess()) { unavailable = true; return; }
        Map<Long,Catalog.Video> remaining = new HashMap<>();
        for (Catalog.Video item : indexed) {
            try { remaining.put(Long.parseLong(item.uri.getLastPathSegment()), item); }
            catch (RuntimeException bad) { unavailable = true; }
        }
        SharedPreferences volumes = sources(context);
        SharedPreferences.Editor updates = volumes.edit();
        try (Cursor rows = context.getContentResolver().query(MediaStore.Video.Media.EXTERNAL_CONTENT_URI,
                new String[]{MediaStore.Video.Media._ID,volumeColumn()},null,null,null)) {
            if (!complete(rows)) { unavailable = true; return; }
            while (rows.moveToNext()) {
                Catalog.Video item = remaining.remove(rows.getLong(0));
                if (item == null) continue;
                String name = volume(context, rows.getString(1));
                if (name != null) updates.putString(Long.toString(item.id), name);
            }
            if (!complete(rows) || !fullAccess()) { unavailable = true; return; }
        } catch (RuntimeException denied) { unavailable = true; return; }
        updates.apply();
        if (Build.VERSION.SDK_INT >= 29) mounted.retainAll(MediaStore.getExternalVolumeNames(context));
        boolean full = fullAccess();
        for (Catalog.Video item : remaining.values()) {
            String name = volumes.getString(Long.toString(item.id), null);
            if (missingIndexed(full, name, mounted, false)) absent(item);
            else unavailable = true;
        }
    }

    static String parentId(String tree,String document) {
        if (tree==null || tree.indexOf(':')<=0 || document==null || document.contains("/../")
                || document.contains(":/../") || document.contains(":../") || document.endsWith("/..")
                || document.indexOf(':')<=0)
            return null;
        String prefix = tree.endsWith(":") ? tree : tree + "/";
        if (!document.startsWith(prefix) || document.length() <= prefix.length()) return null;
        int slash = document.lastIndexOf('/');
        return slash < prefix.length() ? tree : document.substring(0,slash);
    }

    // A document picked individually can later fall within a folder grant.
    // Use the original grant or a matching one from the same local provider.
    static Uri grantedTree(Uri document, Set<Uri> readable) {
        if (!"content".equals(document.getScheme()) ||
                !"com.android.externalstorage.documents".equals(document.getAuthority())) return null;
        String id = DocumentsContract.getDocumentId(document);
        if (DocumentsContract.isTreeUri(document)) {
            String tree = DocumentsContract.getTreeDocumentId(document);
            Uri original = DocumentsContract.buildTreeDocumentUri(document.getAuthority(), tree);
            if (readable.contains(original) && parentId(tree, id) != null) return original;
        }
        Uri best = null;
        int length = 0;
        for (Uri grant : readable) {
            if (!document.getAuthority().equals(grant.getAuthority()) ||
                    !DocumentsContract.isTreeUri(grant)) continue;
            String tree = DocumentsContract.getTreeDocumentId(grant);
            if (tree.length() > length && parentId(tree, id) != null) {
                best = grant;
                length = tree.length();
            }
        }
        return best;
    }

    private void group(Catalog.Video item) {
        Uri uri = item.uri;
        if (!"content".equals(uri.getScheme())) { unavailable = true; return; }
        if ("media".equals(uri.getAuthority()) && uri.getPath() != null
                && uri.getPath().matches("/external/video/media/[0-9]+")) {
            indexed.add(item);
            return;
        }
        Uri grant = grantedTree(uri, grants);
        if (grant == null) { unavailable = true; return; }
        String tree = DocumentsContract.getTreeDocumentId(grant);
        String parent = parentId(tree, DocumentsContract.getDocumentId(uri));
        String drive = tree.substring(0,tree.indexOf(':')).toLowerCase(Locale.ROOT);
        if (!mounted.contains("primary".equals(drive) ? PRIMARY : drive)) { unavailable = true; return; }
        Uri children = DocumentsContract.buildChildDocumentsUriUsingTree(grant,parent);
        folders.computeIfAbsent(children,k->new ArrayList<>()).add(item);
    }

    private void checkFolder(Uri folder, List<Catalog.Video> items) throws JSONException {
        Set<String> present = new HashSet<>();
        try (Cursor rows = context.getContentResolver().query(folder,
                new String[]{DocumentsContract.Document.COLUMN_DOCUMENT_ID},null,null,null)) {
            if (!complete(rows)) { unavailable = true; return; }
            while (rows.moveToNext()) {
                if (rows.isNull(0)) { unavailable = true; return; }
                present.add(rows.getString(0));
            }
            if (!complete(rows)) { unavailable = true; return; }
        } catch (RuntimeException denied) { unavailable = true; return; }
        for (Catalog.Video item : items) {
            if (!present.contains(DocumentsContract.getDocumentId(item.uri))) absent(item);
        }
    }

    JSONArray scan(Catalog.Library library) throws JSONException {
        for (Catalog.Video item : library.videos) {
            if (item.id<=0 || item.id==LocalSession.GUEST || item.stream) continue;
            try { group(item); } catch (RuntimeException invalid) { unavailable = true; }
        }
        for (Map.Entry<Uri,List<Catalog.Video>> group : folders.entrySet()) {
            checkFolder(group.getKey(), group.getValue());
        }
        checkIndex();
        return missing;
    }

    static void forget(Context app, JSONArray ids) throws JSONException {
        if (ids.length()==0) return;
        SharedPreferences.Editor editor = sources(app).edit();
        for (int i=0;i<ids.length();i++) editor.remove(Long.toString(ids.getLong(i)));
        editor.apply();
    }
}
