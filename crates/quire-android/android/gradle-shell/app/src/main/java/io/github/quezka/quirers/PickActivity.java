package io.github.quezka.quirers;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;

/** Opens the system photo picker and copies the chosen picture to files/inbox/picked-* for the note editor. */
public class PickActivity extends Activity {
    private static final int PICK = 41;

    static File inbox(Activity a) {
        File dir = new File(a.getFilesDir(), "inbox");
        dir.mkdirs();
        return dir;
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (state != null) return; // coming back after a rotation: the picker is already open
        Intent pick = new Intent(Intent.ACTION_GET_CONTENT);
        pick.setType("image/*");
        pick.addCategory(Intent.CATEGORY_OPENABLE);
        startActivityForResult(pick, PICK);
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == PICK && result == RESULT_OK && data != null && data.getData() != null) {
            String name = "picked-" + System.currentTimeMillis();
            File part = new File(inbox(this), name + ".part");
            try (InputStream in = getContentResolver().openInputStream(data.getData()); OutputStream out = new FileOutputStream(part)) {
                byte[] buffer = new byte[65536];
                int n;
                while (in != null && (n = in.read(buffer)) > 0) out.write(buffer, 0, n);
                out.close();
                part.renameTo(new File(inbox(this), name));
            } catch (Exception e) {
                part.delete();
            }
        }
        finish();
    }
}
