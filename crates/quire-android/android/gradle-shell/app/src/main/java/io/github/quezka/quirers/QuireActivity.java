package io.github.quezka.quirers;

import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.util.Log;

import com.google.androidgamesdk.GameActivity;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * GameActivity plus what Quire's Rust side asks for over JNI: the system photo picker (pickPicture, then takePicked
 * returns the copied file) and text shared to Quire from other apps (takeShared).
 */
public class QuireActivity extends GameActivity {
    private static final int PICK = 41;
    private volatile String picked;
    private volatile String shared;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        readShare(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        readShare(intent);
    }

    private void readShare(Intent intent) {
        if (intent == null || !Intent.ACTION_SEND.equals(intent.getAction())) return;
        String text = intent.getStringExtra(Intent.EXTRA_TEXT);
        String subject = intent.getStringExtra(Intent.EXTRA_SUBJECT);
        if (text == null) return;
        Log.i("quezka", "share in: " + text.length() + " chars");
        shared = (subject != null && !text.contains(subject)) ? subject + "\n" + text : text;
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
        File copy = new File(getCacheDir(), "picked-" + System.currentTimeMillis());
        try (InputStream in = getContentResolver().openInputStream(uri); OutputStream out = new FileOutputStream(copy)) {
            byte[] buffer = new byte[65536];
            int n;
            while (in != null && (n = in.read(buffer)) > 0) out.write(buffer, 0, n);
            picked = copy.getAbsolutePath();
        } catch (Exception ignored) {
            copy.delete();
        }
    }

    public String takePicked() {
        String p = picked;
        picked = null;
        return p;
    }

    public String takeShared() {
        String s = shared;
        shared = null;
        if (s != null) Log.i("quezka", "share taken");
        return s;
    }
}
