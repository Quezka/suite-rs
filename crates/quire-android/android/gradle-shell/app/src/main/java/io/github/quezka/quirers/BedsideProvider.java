package io.github.quezka.quirers;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.time.LocalDate;

/**
 * The Vesper bedside clock's feed (contract: quire docs/bedside.md): content://<applicationId>.bedside/feed, one row,
 * read only, behind the READ_BEDSIDE permission. Built from files/bedside.json, which Quire's Rust side keeps fresh;
 * what is "now or next" is picked here by the clock, so it stays right between writes.
 */
public class BedsideProvider extends ContentProvider {
    static final String[] COLUMNS = {
        "generated_ms", "next_title", "next_kind", "next_start_ms", "next_end_ms",
        "tomorrow_title", "tomorrow_kind", "tomorrow_start_ms",
        "tasks_today", "tasks_tomorrow", "task_title", "task_due_epoch_day",
        "focus_phase", "focus_ends_ms", "focus_label",
    };

    private Context own;

    @Override
    public boolean onCreate() {
        return true;
    }

    /** For the widget: the same row without going through the content resolver (no permission needed in-app). */
    BedsideProvider attachTo(Context c) {
        own = c;
        return this;
    }

    private Context ctx() {
        return own != null ? own : getContext();
    }

    private static Object opt(JSONObject o, String key) {
        return o.isNull(key) ? null : o.opt(key);
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] args, String sort) {
        if (!"/feed".equals(uri.getPath()) || ctx() == null) return null;
        MatrixCursor cursor = new MatrixCursor(COLUMNS, 1);
        long now = System.currentTimeMillis();
        try {
            File file = new File(ctx().getFilesDir(), "bedside.json");
            JSONObject f = new JSONObject(new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8));
            // written yesterday (the app wasn't opened since midnight): its "tomorrow" is today
            boolean stale = !LocalDate.now().toString().equals(f.optString("day"));
            JSONArray today = stale ? f.optJSONArray("tomorrow") : f.optJSONArray("today");
            JSONArray tomorrow = stale ? new JSONArray() : f.optJSONArray("tomorrow");
            JSONObject next = null;
            for (int i = 0; today != null && i < today.length(); i++) {
                JSONObject it = today.getJSONObject(i);
                if (it.getLong("end") > now && (next == null || it.getLong("start") < next.getLong("start"))) next = it;
            }
            JSONObject first = null;
            for (int i = 0; tomorrow != null && i < tomorrow.length(); i++) {
                JSONObject it = tomorrow.getJSONObject(i);
                if (it.optBoolean("first", true) && (first == null || it.getLong("start") < first.getLong("start"))) first = it;
            }
            boolean focusOn = !f.isNull("focus_ends_ms") && f.optLong("focus_ends_ms") > now;
            cursor.addRow(new Object[]{
                now,
                next == null ? null : next.optString("title"), next == null ? null : next.optString("kind"),
                next == null ? null : next.getLong("start"), next == null ? null : next.getLong("end"),
                first == null ? null : first.optString("title"), first == null ? null : first.optString("kind"),
                first == null ? null : first.getLong("start"),
                stale ? null : f.optInt("tasks_today"), stale ? null : f.optInt("tasks_tomorrow"),
                stale ? null : opt(f, "task_title"), stale ? null : opt(f, "task_due_epoch_day"),
                focusOn ? opt(f, "focus_phase") : null, focusOn ? f.optLong("focus_ends_ms") : null,
                focusOn ? opt(f, "focus_label") : null,
            });
        } catch (Exception e) {
            cursor.addRow(new Object[]{now, null, null, null, null, null, null, null, 0, 0, null, null, null, null, null});
        }
        return cursor;
    }

    @Override
    public String getType(Uri uri) {
        return "vnd.android.cursor.item/vnd.quire.bedside.feed";
    }

    @Override public Uri insert(Uri uri, ContentValues values) { return null; }
    @Override public int delete(Uri uri, String s, String[] a) { return 0; }
    @Override public int update(Uri uri, ContentValues v, String s, String[] a) { return 0; }
}
