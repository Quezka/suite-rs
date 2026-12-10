package io.github.quezka.quirers;

import android.app.PendingIntent;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.widget.RemoteViews;

import java.text.DateFormat;
import java.util.Date;

/** Home-screen widget: what's on now or next today, and the tasks due. Reads the same row as the bedside clock. */
public class NextWidget extends AppWidgetProvider {
    @Override
    public void onUpdate(Context c, AppWidgetManager manager, int[] ids) {
        RemoteViews views = render(c);
        for (int id : ids) manager.updateAppWidget(id, views);
    }

    /** Redraws every Quire widget (bedside.json changed). */
    static void refresh(Context c) {
        AppWidgetManager manager = AppWidgetManager.getInstance(c);
        int[] ids = manager.getAppWidgetIds(new ComponentName(c, NextWidget.class));
        if (ids.length > 0) manager.updateAppWidget(ids, render(c));
    }

    private static RemoteViews render(Context c) {
        RemoteViews v = new RemoteViews(c.getPackageName(), R.layout.widget);
        String title = null, time = "", tasks = "";
        boolean now = false;
        try (Cursor row = new BedsideProvider().attachTo(c).query(android.net.Uri.parse("content://x/feed"), null, null, null, null)) {
            if (row != null && row.moveToFirst()) {
                DateFormat fmt = android.text.format.DateFormat.getTimeFormat(c);
                long nowMs = System.currentTimeMillis();
                if (!row.isNull(1)) {
                    title = row.getString(1);
                    long start = row.getLong(3), end = row.getLong(4);
                    now = start <= nowMs;
                    time = fmt.format(new Date(start)) + " – " + fmt.format(new Date(end));
                } else if (!row.isNull(5)) {
                    title = row.getString(5);
                    time = c.getString(R.string.widget_tomorrow, fmt.format(new Date(row.getLong(7))));
                }
                int today = row.isNull(8) ? 0 : row.getInt(8);
                tasks = today == 0 ? c.getString(R.string.widget_no_tasks)
                        : c.getResources().getQuantityString(R.plurals.widget_tasks, today, today);
            }
        } catch (Exception ignored) {
        }
        v.setTextViewText(R.id.widget_label, c.getString(now ? R.string.widget_now : R.string.widget_next));
        v.setTextViewText(R.id.widget_title, title == null ? c.getString(R.string.widget_free) : title);
        v.setTextViewText(R.id.widget_time, time);
        v.setTextViewText(R.id.widget_tasks, tasks);
        Intent open = c.getPackageManager().getLaunchIntentForPackage(c.getPackageName());
        if (open != null) v.setOnClickPendingIntent(R.id.widget_root, PendingIntent.getActivity(c, 2, open, PendingIntent.FLAG_IMMUTABLE));
        return v;
    }
}
