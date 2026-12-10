package io.github.quezka.quirers;

import android.Manifest;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.util.Log;

import com.google.androidgamesdk.GameActivity;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;

/**
 * GameActivity plus what Quire's Rust side needs from Android. Results are handed over as files in
 * files/inbox (share-*.txt, picked-*), which Rust picks up: no JNI calls back into this class while frames run.
 * Rust calls only pickPicture() (on a tap) to open the system photo picker.
 */
public class QuireActivity extends GameActivity {
    private static final int PICK = 41;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (Build.VERSION.SDK_INT >= 33
                && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS}, 7);
        }
        readShare(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        readShare(intent);
    }

    private File inbox() {
        File dir = new File(getFilesDir(), "inbox");
        dir.mkdirs();
        return dir;
    }

    /** Writes to a .part file, then renames, so Rust never reads half a file. */
    private void drop(String name, byte[] data) {
        File part = new File(inbox(), name + ".part");
        try (OutputStream out = new FileOutputStream(part)) {
            out.write(data);
        } catch (Exception e) {
            part.delete();
            return;
        }
        part.renameTo(new File(inbox(), name));
    }

    private void readShare(Intent intent) {
        if (intent == null || !Intent.ACTION_SEND.equals(intent.getAction())) return;
        String text = intent.getStringExtra(Intent.EXTRA_TEXT);
        String subject = intent.getStringExtra(Intent.EXTRA_SUBJECT);
        if (text == null) return;
        String shared = (subject != null && !text.contains(subject)) ? subject + "\n" + text : text;
        drop("share-" + System.currentTimeMillis() + ".txt", shared.getBytes(StandardCharsets.UTF_8));
        intent.setAction(Intent.ACTION_MAIN); // a rotation re-delivers getIntent(): not twice
        Log.i("quezka", "share in: " + shared.length() + " chars");
    }

    public void pickPicture() {
        runOnUiThread(() -> {
            Intent pick = new Intent(Intent.ACTION_GET_CONTENT);
            pick.setType("image/*");
            pick.addCategory(Intent.CATEGORY_OPENABLE);
            startActivityForResult(pick, PICK);
        });
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != PICK || result != RESULT_OK || data == null || data.getData() == null) return;
        Uri uri = data.getData();
        String name = "picked-" + System.currentTimeMillis();
        File part = new File(inbox(), name + ".part");
        try (InputStream in = getContentResolver().openInputStream(uri); OutputStream out = new FileOutputStream(part)) {
            byte[] buffer = new byte[65536];
            int n;
            while (in != null && (n = in.read(buffer)) > 0) out.write(buffer, 0, n);
        } catch (Exception e) {
            part.delete();
            return;
        }
        part.renameTo(new File(inbox(), name));
    }
}
