package org.openplayer.app;

import android.content.ContentResolver;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.CancellationSignal;
import android.os.Environment;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.system.Os;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.Closeable;
import java.io.IOException;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/** Read-only handles from one temporary SAF grant. Never adds a catalog entry. */
final class ServerFolder implements Closeable {
    static final int MAX_FILES = 128;
    static final String AUTHORITY = "com.android.externalstorage.documents";
    private static final String MEDIA_DOCUMENTS = "com.android.providers.media.documents";
    private static final String VOLUME = "(?i)[a-f0-9]{4}-[a-f0-9]{4}|[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}";
    static final String LOCAL_FILE = "Choose a downloaded video or audio file on this device.";
    static final String TOO_LARGE = "Choose a smaller folder. Local Server can share up to 128 media files in total.";
    static final String LOCAL_ONLY = "Choose a folder on this device or a local storage card.";
    private static final String[] COLUMNS = {
            Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME,
            Document.COLUMN_MIME_TYPE, Document.COLUMN_FLAGS
    };
    static final class SelectionError extends IOException {
        SelectionError(String message) { super(message); }
    }

    final int id;
    final String name;
    private final String root;
    private final Set<String> episodeRoots = new HashSet<>();
    private final ArrayList<Media> files = new ArrayList<>();

    private static final java.util.concurrent.atomic.AtomicInteger NEXT_REVIEW = new java.util.concurrent.atomic.AtomicInteger();
    private static final class Media {
        final int review = NEXT_REVIEW.incrementAndGet();
        ParcelFileDescriptor handle;
        final String title;
        final boolean audioOnly;
        final long bytes;

        Media(ParcelFileDescriptor handle, JSONObject label, long bytes) {
            this.handle = handle;
            this.title = label.optString("title");
            this.audioOnly = label.optBoolean("audioOnly");
            this.bytes = bytes;
        }
    }

    private ServerFolder(int id, String root, String name) {
        this.id = id;
        this.root = root;
        this.name = name;
    }

    boolean episodeBatch() { return !episodeRoots.isEmpty(); }

    private boolean overlaps(String key) {
        String next = key.toLowerCase(Locale.ROOT) + "/";
        String base = root.toLowerCase(Locale.ROOT) + "/";
        if (next.startsWith(base) || base.startsWith(next)) return true;
        for (String episode : episodeRoots) {
            String path = episode + "/";
            if (next.startsWith(path) || path.startsWith(next)) return true;
        }
        return false;
    }

    static ServerFolder readEpisodes(ContentResolver resolver, List<Catalog.Video> selected, int id,
                                     CancellationSignal cancel) throws Exception {
        if (selected.isEmpty() || selected.size()>MAX_FILES) throw new SelectionError(TOO_LARGE);
        ArrayList<ServerFolder> opened = new ArrayList<>();
        try {
            for (Catalog.Video video : selected) {
                cancel.throwIfCanceled();
                opened.add(readTitle(resolver, video, id, opened, cancel));
            }
            ServerFolder batch = new ServerFolder(id, opened.get(0).root, "Selected episodes");
            for (ServerFolder file : opened) {
                batch.episodeRoots.add(file.root.toLowerCase(Locale.ROOT));
                batch.files.addAll(file.files);
            }
            // All handles have been transferred to the batch; only the
            // selected library IDs were opened or granted for review.
            opened.clear();
            return batch;
        } finally {
            for (ServerFolder file : opened) file.close();
        }
    }

    @Override public void close() {
        // Once Rust owns its copies, retain only the reviewed labels, counts
        // and local root for enforcing overlap checks on subsequent selections.
        for (Media file : files) {
            if (file.handle != null) close(file.handle);
            file.handle = null;
        }
    }

    private static void close(ParcelFileDescriptor handle) {
        try { handle.close(); } catch (IOException ignored) { }
    }

    static JSONArray descriptions(List<ServerFolder> folders) {
        JSONArray roots = new JSONArray();
        for (ServerFolder folder : folders) {
            roots.put(LocalInterface.object("id", folder.id, "name", folder.name, "count", folder.files.size()));
        }
        return roots;
    }

    static JSONArray items(List<ServerFolder> folders) {
        JSONArray items = new JSONArray();
        for (ServerFolder folder : folders) {
            for (Media file : folder.files) {
                items.put(LocalInterface.object("id", items.length() + 1, "title", file.title,
                        "folder", folder.name, "audioOnly", file.audioOnly, "bytes", file.bytes));
            }
        }
        return items;
    }

    // These IDs belong only to the local review strip, never to the network
    // manifest. Removing a neighbour must not renumber a pending command.
    static JSONArray review(List<ServerFolder> folders) {
        JSONArray rows=items(folders);
        int index=0;
        for (ServerFolder folder:folders) for (Media file:folder.files) {
            try { rows.optJSONObject(index++).put("reviewId",file.review); }
            catch (org.json.JSONException impossible) { throw new IllegalStateException(impossible); }
        }
        return rows;
    }

    static boolean edit(List<ServerFolder> folders,long reviewId,boolean only) {
        boolean known=false;
        for (ServerFolder folder:folders) for (Media f:folder.files) if(f.review==reviewId)known=true;
        if(!known)return false;
        for(int i=folders.size()-1;i>=0;i--){
            ServerFolder folder=folders.get(i);
            for(int n=folder.files.size()-1;n>=0;n--){
                Media current=folder.files.get(n);
                if((current.review==reviewId)!=only){
                    folder.files.remove(n);
                    if(current.handle!=null)close(current.handle);
                    current.handle=null;
                }
            }
            if(folder.files.isEmpty())folders.remove(i);
        }
        return true;
    }

    void forgetShared(int index){ files.remove(index); }

    static void authorize(List<ServerFolder> folders,java.util.Map<Integer,ParcelFileDescriptor> grants){
        for(ServerFolder folder:folders)for(Media file:folder.files)
            if(!file.audioOnly&&file.handle!=null)grants.put(file.review,file.handle);
    }

    static int[] descriptors(List<ServerFolder> folders) {
        int[] result = new int[count(folders)];
        int i = 0;
        for (ServerFolder folder : folders) {
            for (Media file : folder.files) result[i++] = file.handle.getFd();
        }
        return result;
    }

    static int count(List<ServerFolder> folders) {
        int count = 0;
        for (ServerFolder folder : folders) count += folder.files.size();
        return count;
    }

    // Host snapshots follow review order, but the IDs can contain gaps after
    // revocation. Never interpret a row number or a guest-supplied name as ID.
    static int[] mediaIds(List<ServerFolder> folders, JSONArray items, int index) {
        if (index < 0 || index >= folders.size() || items == null || items.length() != count(folders))
            return null;
        int[] result = new int[folders.get(index).files.size()];
        Set<Integer> unique = new HashSet<>();
        int at = 0;
        for (int i = 0; i < folders.size(); i++) {
            ServerFolder folder = folders.get(i);
            for (int n = 0; n < folder.files.size(); n++) {
                JSONObject item = items.optJSONObject(at++);
                if (item == null || !folder.name.equals(item.opt("folder"))) return null;
                long id = LocalInterface.exactNumber(item, "id");
                if (id <= 0 || id > Integer.MAX_VALUE || !unique.add((int)id)) return null;
                if (i == index) result[n] = (int)id;
            }
        }
        return result;
    }

    private static boolean safeName(String name) {
        if (name == null || name.length() > 255 || name.trim().isEmpty() || name.trim().startsWith(".")) return false;
        for (int i = 0; i < name.length(); i++) {
            char c = name.charAt(i);
            if (c == '/' || c == '\\' || c == ':' || Character.isISOControl(c)
                    || c == '\u061c' || c == '\u200e' || c == '\u200f'
                    || c >= '\u202a' && c <= '\u202e' || c >= '\u2066' && c <= '\u2069') return false;
        }
        return true;
    }

    // Only ExternalStorageProvider has the volume:relative/path ID convention
    // used for direct-child and descriptor checks. Other providers fail closed.
    static String rootId(Uri tree) {
        if (tree == null || !"content".equals(tree.getScheme()) || !AUTHORITY.equals(tree.getAuthority())
                || !DocumentsContract.isTreeUri(tree) || tree.getPathSegments().size() != 2) return null;
        String id = DocumentsContract.getTreeDocumentId(tree);
        if (!tree.equals(DocumentsContract.buildTreeDocumentUri(AUTHORITY, id)) || id.length() > 4096) return null;
        int colon = id.indexOf(':');
        if (colon <= 0 || !("primary".equalsIgnoreCase(id.substring(0,colon)) || id.substring(0,colon).matches(VOLUME)))
            return null;
        for (String part : id.substring(colon + 1).split("/", -1)) if (!safeName(part)) return null;
        return id;
    }

    static String documentId(Uri uri){
        if(uri==null||!"content".equals(uri.getScheme())||!AUTHORITY.equals(uri.getAuthority())
                ||uri.getPathSegments().size()!=2||!"document".equals(uri.getPathSegments().get(0)))return null;
        String id=DocumentsContract.getDocumentId(uri);
        if(!uri.equals(DocumentsContract.buildDocumentUri(AUTHORITY,id)))return null;
        return rootId(DocumentsContract.buildTreeDocumentUri(AUTHORITY,id));
    }

    // The system picker's Videos and Audio collections return numeric media
    // IDs, not relative paths. Only allow a canonical single-item URI. The
    // caller checks the system provider and grant, then openSingle verifies
    // the actual read-only local handle just as it does for a library item.
    static boolean mediaDocument(Uri uri) {
        if (uri == null || !"content".equals(uri.getScheme())) return false;
        if (MEDIA_DOCUMENTS.equals(uri.getAuthority()) && uri.getPathSegments().size() == 2
                && "document".equals(uri.getPathSegments().get(0))) {
            String id = DocumentsContract.getDocumentId(uri);
            return id.matches("(?:video|audio):[1-9][0-9]{0,18}") &&
                    uri.equals(DocumentsContract.buildDocumentUri(MEDIA_DOCUMENTS, id));
        }
        return "media".equals(uri.getAuthority()) && uri.toString().matches(
                "content://media/(?:external|external_primary|[a-fA-F0-9]{4}-[a-fA-F0-9]{4})/(?:video|audio)/media/[1-9][0-9]{0,18}");
    }

    static ServerFolder readFile(ContentResolver resolver, Uri uri, int id, List<ServerFolder> previous,
                                 CancellationSignal cancel)throws Exception{
        String key=documentId(uri);
        if(key==null&&!mediaDocument(uri))throw new SelectionError(LOCAL_FILE);
        return openSingle(resolver,uri,id,previous,cancel,key);
    }

    // A library title can come from MediaStore or a retained SAF tree. Verify
    // its open handle and never enumerate siblings or send the device path.
    static ServerFolder readTitle(ContentResolver resolver, Catalog.Video video, int id,
                                  List<ServerFolder> previous, CancellationSignal cancel)throws Exception{
        if(video.stream||video.serverMediaId!=0||video.id<=0||video.id==LocalSession.GUEST)
            throw new SelectionError(LOCAL_ONLY);
        Uri uri=video.uri;
        if(!"content".equals(uri.getScheme())&&!"file".equals(uri.getScheme()))throw new SelectionError(LOCAL_ONLY);
        return openSingle(resolver,uri,id,previous,cancel,null);
    }

    // Android 7 MediaStore can return a descriptor on the backing mount.
    // Only translate the current user's exact mount prefix. Never open a
    // path from readlink or drop the relative path check for SAF grants.
    private static String visibleMount(String target,String primary) {
        if(primary.matches("/storage/emulated/[0-9]+")){
            String user=primary.substring(primary.lastIndexOf('/')+1);
            String backing="/data/media/"+user+"/";
            if(target.startsWith(backing))return primary+"/"+target.substring(backing.length());
            // MediaStore FUSE paths vary by Android version and device. Keep
            // both the owning user and the full relative file path intact.
            if(target.startsWith("/mnt/")){
                for(String alias:new String[]{"user/"+user,"pass_through/"+user,"installer/"+user,
                        "runtime/read","runtime/write","runtime/default","runtime/full"}){
                    String prefix="/mnt/"+alias+"/";
                    if(!target.startsWith(prefix))continue;
                    String rest=target.substring(prefix.length());
                    if(rest.startsWith("emulated/"+user+"/"))return "/storage/"+rest;
                    if(alias.startsWith("user/")&&rest.startsWith("primary/"))
                        return primary+"/"+rest.substring("primary/".length());
                    int slash=rest.indexOf('/');
                    if(slash>0&&rest.substring(0,slash).matches(VOLUME))return "/storage/"+rest;
                    return target;
                }
            }
        }
        if(target.startsWith("/mnt/media_rw/")){
            String path=target.substring("/mnt/media_rw/".length());
            int slash=path.indexOf('/');
            if(slash>0&&path.substring(0,slash).matches(VOLUME))return "/storage/"+path;
        }
        return target;
    }

    static String localKey(String target,String primary) throws SelectionError {
        target=visibleMount(target,primary);
        String key;
        if(target.startsWith(primary+"/"))key="primary:"+target.substring(primary.length()+1);
        else if(target.startsWith("/storage/")&&target.indexOf('/',9)>9){
            int slash=target.indexOf('/',9);
            key=target.substring(9,slash)+":"+target.substring(slash+1);
        }else throw new SelectionError(LOCAL_FILE);
        if(rootId(DocumentsContract.buildTreeDocumentUri(AUTHORITY,key))==null)throw new SelectionError(LOCAL_FILE);
        return key;
    }

    private static ServerFolder openSingle(ContentResolver resolver, Uri uri, int id, List<ServerFolder> previous,
                                           CancellationSignal cancel,String expected)throws Exception{
        ParcelFileDescriptor fd=resolver.openFileDescriptor(uri,"r",cancel);
        if(fd==null)throw new IOException();
        boolean keep=false;
        try{
            cancel.throwIfCanceled();
            String target=Os.readlink("/proc/self/fd/"+fd.getFd());
            String primary=Environment.getExternalStorageDirectory().getAbsolutePath();
            String key=expected==null?localKey(target,primary):expected;
            if(!matchesTarget(key,target,primary))throw new SelectionError(LOCAL_FILE);
            ServerFolder selected=singleFile(fd,key,id,previous);
            keep=true;
            return selected;
        } finally {if(!keep)close(fd);}
    }

    private static ServerFolder singleFile(ParcelFileDescriptor fd, String key, int id,
                                           List<ServerFolder> previous)throws Exception{
        String fileName=key.substring(Math.max(key.indexOf(':'),key.lastIndexOf('/'))+1);
        if(!safeName(fileName)||count(previous)>=MAX_FILES)throw new SelectionError(TOO_LARGE);
        Set<String> names=new HashSet<>();
        for(ServerFolder folder:previous){
            if(folder.overlaps(key))throw new SelectionError("This file is already included.");
            names.add(folder.name.toLowerCase(Locale.ROOT));
        }
        String name="Selected file";
        for(int n=2;names.contains(name.toLowerCase(Locale.ROOT));n++)name="Selected file ("+n+")";
        ServerFolder selected=new ServerFolder(id,key,name);
        String label=LocalSession.serverItem(fileName);
        if(label==null)throw new SelectionError("Choose a video or audio file.");
        long size=LocalSession.serverFileSize(fd.getFd());
        if(size<=0)throw new SelectionError("Choose a readable video or audio file.");
        selected.files.add(new Media(fd,new JSONObject(label),size));
        return selected;
    }

    static boolean child(String parent, String id, String name, int flags) {
        if ((flags & Document.FLAG_VIRTUAL_DOCUMENT) != 0
                || Build.VERSION.SDK_INT >= 29 && (flags & Document.FLAG_PARTIAL) != 0) return false;
        return id != null && id.length() <= 4096 && safeName(name) && id.equals(parent + "/" + name);
    }

    // Never open this path. Compare the *already opened* descriptor with the
    // granted document ID so a link or a provider alias cannot escape the tree.
    static boolean matchesTarget(String id, String target, String primary) {
        int colon = id.indexOf(':');
        if (colon <= 0 || target == null) return false;
        String volume = id.substring(0, colon);
        String mount = "primary".equalsIgnoreCase(volume) ? primary : "/storage/" + volume;
        return visibleMount(target,primary).equals(mount + "/" + id.substring(colon + 1));
    }

    interface Tree {
        Cursor children(String parent) throws Exception;
        ParcelFileDescriptor open(String id) throws Exception;
    }

    static ServerFolder read(ContentResolver resolver, Uri tree, int id, List<ServerFolder> previous,
                             CancellationSignal cancel) throws Exception {
        String root = rootId(tree);
        if (root == null) throw new SelectionError(LOCAL_ONLY);
        Uri directory = DocumentsContract.buildDocumentUriUsingTree(tree, root);
        Tree source = new Tree() {
            @Override public Cursor children(String parent) throws Exception {
                if (!root.equals(parent) && Build.VERSION.SDK_INT >= 29
                        && !DocumentsContract.isChildDocument(resolver, directory,
                        DocumentsContract.buildDocumentUriUsingTree(tree, parent))) throw new SelectionError(LOCAL_ONLY);
                return resolver.query(DocumentsContract.buildChildDocumentsUriUsingTree(tree, parent),
                        COLUMNS, null, null, null, cancel);
            }
            @Override public ParcelFileDescriptor open(String key) throws Exception {
                Uri uri = DocumentsContract.buildDocumentUriUsingTree(tree, key);
                if (Build.VERSION.SDK_INT >= 29 && !DocumentsContract.isChildDocument(resolver, directory, uri))
                    return null;
                ParcelFileDescriptor fd = resolver.openFileDescriptor(uri, "r", cancel);
                if (fd == null) throw new IOException();
                boolean keep = false;
                try {
                    String target = Os.readlink("/proc/self/fd/" + fd.getFd());
                    keep = matchesTarget(key, target, Environment.getExternalStorageDirectory().getAbsolutePath());
                    return keep ? fd : null;
                } finally {
                    if (!keep) close(fd);
                }
            }
        };
        return scan(source, root, id, previous, cancel);
    }

    static ServerFolder scan(Tree source, String root, int id, List<ServerFolder> previous,
                             CancellationSignal cancel) throws Exception {
        Set<String> names = new HashSet<>();
        for (ServerFolder folder : previous) {
            if (folder.overlaps(root))
                throw new SelectionError("This folder overlaps a folder already selected.");
            names.add(folder.name.toLowerCase(Locale.ROOT));
        }
        String base = root.substring(Math.max(root.lastIndexOf('/'), root.indexOf(':')) + 1).trim();
        if (base.codePointCount(0, base.length()) > 170) base = base.substring(0, base.offsetByCodePoints(0, 170));
        String name = base;
        for (int suffix = 2; names.contains(name.toLowerCase(Locale.ROOT)); suffix++) name = base + " (" + suffix + ")";
        ServerFolder folder = new ServerFolder(id, root, name);
        int remaining = MAX_FILES - count(previous);
        int inspected = 0;
        ArrayDeque<String> pending = new ArrayDeque<>();
        pending.add(root);
        boolean success = false;
        try {
            while (!pending.isEmpty()) {
                cancel.throwIfCanceled();
                String parent = pending.removeLast();
                try (Cursor rows = source.children(parent)) {
                    if (rows == null || rows.getExtras().getBoolean(DocumentsContract.EXTRA_LOADING)
                            || rows.getExtras().containsKey(DocumentsContract.EXTRA_ERROR)) throw new IOException();
                    while (rows.moveToNext()) {
                        cancel.throwIfCanceled();
                        if (++inspected > 20000) throw new SelectionError(TOO_LARGE);
                        String key = rows.getString(0), display = rows.getString(1);
                        if (!child(parent, key, display, rows.getInt(3))) continue;
                        if (Document.MIME_TYPE_DIR.equals(rows.getString(2))) pending.addLast(key);
                        else folder.add(source, key, display, remaining);
                    }
                }
            }
            cancel.throwIfCanceled();
            if (folder.files.isEmpty()) throw new SelectionError("No supported local videos or music found in that folder.");
            folder.files.sort((a, b) -> a.title.compareToIgnoreCase(b.title));
            success = true;
            return folder;
        } finally {
            // A failed or cancelled scan never returns a truncated preview.
            if (!success) folder.close();
        }
    }

    private void add(Tree source, String key, String display, int remaining) throws Exception {
        String label = LocalSession.serverItem(display);
        if (label == null) return;
        ParcelFileDescriptor handle = source.open(key);
        if (handle == null) return;
        boolean keep = false;
        try {
            long size = LocalSession.serverFileSize(handle.getFd());
            if (size <= 0) return;
            if (files.size() >= remaining) throw new SelectionError(TOO_LARGE);
            files.add(new Media(handle, new JSONObject(label), size));
            keep = true;
        } finally {
            if (!keep) close(handle);
        }
    }
}
