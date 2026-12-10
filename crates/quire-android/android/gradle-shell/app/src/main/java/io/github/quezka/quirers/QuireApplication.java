package io.github.quezka.quirers;

import android.app.Activity;
import android.app.Application;
import android.os.Bundle;
import android.os.FileObserver;


/** Sets the system alarms for Quire's reminders and focus timer whenever Rust rewrites them or the app goes to the background, so they come with Quire closed. */
public class QuireApplication extends Application {
    /** kept: an unreferenced FileObserver stops watching */
    private FileObserver watcher;

    @Override
    public void onCreate() {
        super.onCreate();
        // Rust rewrites alarms.json (temp file + rename) when reminders change: set the alarms right away, app open or not
        watcher = new FileObserver(getFilesDir().getPath(), FileObserver.MOVED_TO | FileObserver.CLOSE_WRITE) {
            @Override
            public void onEvent(int event, String path) {
                if ("alarms.json".equals(path)) Alarms.schedule(QuireApplication.this);
                if ("bedside.json".equals(path)) NextWidget.refresh(QuireApplication.this);
            }
        };
        watcher.startWatching();
        Alarms.schedule(this);
        registerActivityLifecycleCallbacks(new ActivityLifecycleCallbacks() {
            @Override public void onActivityPaused(Activity a) { Alarms.schedule(QuireApplication.this); }
            @Override public void onActivityStopped(Activity a) { Alarms.schedule(QuireApplication.this); }
            @Override public void onActivityCreated(Activity a, Bundle b) {}
            @Override public void onActivityStarted(Activity a) {}
            @Override public void onActivityResumed(Activity a) {}
            @Override public void onActivitySaveInstanceState(Activity a, Bundle b) {}
            @Override public void onActivityDestroyed(Activity a) {}
        });
    }
}
