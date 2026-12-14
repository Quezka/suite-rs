package io.github.quezka.quirers;

import android.app.AlarmManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.os.Build;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;

/**
 * Reads files/alarms.json (written by Quire's Rust side: [{at, title, body}]) and sets one system alarm per reminder.
 * Alarm -> Fire posts the notification; the device restarting -> Boot sets them again.
 */
public final class Alarms {
    // own channel for event reminders: high (pops up), sound, vibration, passes do not disturb
    // ! channel settings fixed once made => new id, never reuse "Quire" (kit makes it at importance default)
    static final String CHANNEL = "quire_events";
    private static final String PREFS = "alarms";

    private Alarms() {}

    private static PendingIntent intent(Context c, int slot, String title, String body) {
        Intent i = new Intent(c, Fire.class).putExtra("title", title).putExtra("body", body);
        return PendingIntent.getBroadcast(c, 1000 + slot, i, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    public static synchronized void schedule(Context c) {
        try {
            File file = new File(c.getFilesDir(), "alarms.json");
            if (!file.exists()) return;
            JSONArray list = new JSONArray(new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8));
            AlarmManager am = c.getSystemService(AlarmManager.class);
            SharedPreferences prefs = c.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
            int before = prefs.getInt("count", 0);
            for (int slot = 0; slot < before; slot++) am.cancel(intent(c, slot, "", ""));
            long now = System.currentTimeMillis();
            boolean exact = Build.VERSION.SDK_INT < 31 || am.canScheduleExactAlarms();
            int slot = 0;
            for (int k = 0; k < list.length() && slot < 60; k++) {
                JSONObject a = list.getJSONObject(k);
                long at = a.getLong("at");
                if (at <= now) continue;
                PendingIntent pi = intent(c, slot++, a.optString("title"), a.optString("body"));
                if (exact) am.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi);
                else am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi);
            }
            prefs.edit().putInt("count", slot).apply();
        } catch (Exception ignored) {
            // a bad file: keep the alarms already set
        }
    }

    /** Posts one reminder (same channel as the notifications Quire posts while open). */
    public static class Fire extends BroadcastReceiver {
        @Override
        public void onReceive(Context c, Intent i) {
            NotificationManager nm = c.getSystemService(NotificationManager.class);
            NotificationChannel ch = new NotificationChannel(CHANNEL, "Event reminders", NotificationManager.IMPORTANCE_HIGH);
            ch.enableVibration(true);
            ch.setVibrationPattern(new long[] {0, 300, 200, 300});
            ch.setBypassDnd(true);
            ch.setLockscreenVisibility(Notification.VISIBILITY_PUBLIC);
            nm.createNotificationChannel(ch);
            Intent open = c.getPackageManager().getLaunchIntentForPackage(c.getPackageName());
            PendingIntent tap = open == null ? null : PendingIntent.getActivity(c, 0, open, PendingIntent.FLAG_IMMUTABLE);
            int icon = c.getApplicationInfo().icon != 0 ? c.getApplicationInfo().icon : android.R.drawable.ic_dialog_info;
            String body = i.getStringExtra("body");
            Notification n = new Notification.Builder(c, CHANNEL).setSmallIcon(icon)
                    .setContentTitle(i.getStringExtra("title")).setContentText(body)
                    .setStyle(new Notification.BigTextStyle().bigText(body))
                    .setCategory(Notification.CATEGORY_REMINDER).setVisibility(Notification.VISIBILITY_PUBLIC)
                    .setOnlyAlertOnce(false).setAutoCancel(true).setContentIntent(tap).build();
            nm.notify((i.getStringExtra("title") + body).hashCode(), n);
        }
    }

    /** After a restart (or an app update) the alarms are gone: set them again. */
    public static class Boot extends BroadcastReceiver {
        @Override
        public void onReceive(Context c, Intent i) {
            schedule(c);
        }
    }
}
