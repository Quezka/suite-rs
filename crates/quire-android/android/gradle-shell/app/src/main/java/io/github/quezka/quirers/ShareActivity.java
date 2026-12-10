package io.github.quezka.quirers;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;

import java.io.File;
import java.io.FileOutputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;

/**
 * "Share" -> Quire: drops the text in files/inbox/share-*.txt (Rust turns it into an idea), opens Quire, and goes.
 * Kept apart from the GameActivity: a GameActivity subclass hung the first frame on the emulator.
 */
public class ShareActivity extends Activity {
    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        Intent intent = getIntent();
        String text = intent == null ? null : intent.getStringExtra(Intent.EXTRA_TEXT);
        if (text != null) {
            String subject = intent.getStringExtra(Intent.EXTRA_SUBJECT);
            String shared = (subject != null && !text.contains(subject)) ? subject + "\n" + text : text;
            File dir = PickActivity.inbox(this);
            String name = "share-" + System.currentTimeMillis() + ".txt";
            File part = new File(dir, name + ".part");
            try (OutputStream out = new FileOutputStream(part)) {
                out.write(shared.getBytes(StandardCharsets.UTF_8));
                part.renameTo(new File(dir, name));
            } catch (Exception e) {
                part.delete();
            }
        }
        Intent open = getPackageManager().getLaunchIntentForPackage(getPackageName());
        if (open != null) startActivity(open.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED));
        finish();
    }
}
