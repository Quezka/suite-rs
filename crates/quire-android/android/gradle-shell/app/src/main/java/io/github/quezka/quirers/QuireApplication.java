package io.github.quezka.quirers;

import android.app.Activity;
import android.app.Application;
import android.os.Bundle;

/** Sets the system alarms for Quire's reminders whenever the app goes to the background, so they come with Quire closed. */
public class QuireApplication extends Application {
    @Override
    public void onCreate() {
        super.onCreate();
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
