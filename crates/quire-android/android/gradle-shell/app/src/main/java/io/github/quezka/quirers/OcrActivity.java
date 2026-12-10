package io.github.quezka.quirers;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Matrix;
import android.net.Uri;
import android.os.Bundle;
import android.widget.Toast;

import androidx.exifinterface.media.ExifInterface;

import com.googlecode.tesseract.android.TessBaseAPI;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.regex.Pattern;

/**
 * Text from a photo (= the Kotlin app's ocr/Ocr.kt): pick a picture, read it offline with Tesseract (Italian + English),
 * tidy the lines into paragraphs, and drop the text in files/inbox/ocr-*.txt for the note editor.
 */
public class OcrActivity extends Activity {
    private static final int PICK = 42;
    private static final String LANGUAGES = "ita+eng";
    private static final int MAX_SIDE = 2400;
    private static final Pattern LISTY = Pattern.compile("^([-•*]|\\d+[.)])\\s");

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (state != null) return;
        Intent pick = new Intent(Intent.ACTION_GET_CONTENT);
        pick.setType("image/*");
        pick.addCategory(Intent.CATEGORY_OPENABLE);
        startActivityForResult(pick, PICK);
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != PICK || result != RESULT_OK || data == null || data.getData() == null) {
            finish();
            return;
        }
        Uri uri = data.getData();
        Toast.makeText(this, "Reading the text…", Toast.LENGTH_SHORT).show();
        new Thread(() -> {
            String text = null;
            try {
                text = tidy(read(uri));
            } catch (Exception ignored) {
            }
            String done = text;
            runOnUiThread(() -> {
                if (done == null || done.isEmpty()) {
                    Toast.makeText(this, "No text found in that picture.", Toast.LENGTH_LONG).show();
                } else {
                    File dir = PickActivity.inbox(this);
                    String name = "ocr-" + System.currentTimeMillis() + ".txt";
                    File part = new File(dir, name + ".part");
                    try (OutputStream out = new FileOutputStream(part)) {
                        out.write(done.getBytes(StandardCharsets.UTF_8));
                        out.close();
                        part.renameTo(new File(dir, name));
                    } catch (Exception e) {
                        part.delete();
                    }
                }
                finish();
            });
        }).start();
    }

    /** Tesseract reads its models from files: copied out of the APK once. */
    private File dataDir() throws Exception {
        File root = new File(getNoBackupFilesDir(), "ocr");
        File dir = new File(root, "tessdata");
        dir.mkdirs();
        for (String lang : LANGUAGES.split("\\+")) {
            File target = new File(dir, lang + ".traineddata");
            if (target.exists() && target.length() > 0) continue;
            try (InputStream in = getAssets().open("tessdata/" + lang + ".traineddata"); OutputStream out = new FileOutputStream(target)) {
                byte[] buffer = new byte[65536];
                int n;
                while ((n = in.read(buffer)) > 0) out.write(buffer, 0, n);
            }
        }
        return root;
    }

    private String read(Uri uri) throws Exception {
        Bitmap bitmap = load(uri);
        if (bitmap == null) return null;
        TessBaseAPI api = new TessBaseAPI();
        try {
            if (!api.init(dataDir().getAbsolutePath(), LANGUAGES)) return null;
            api.setPageSegMode(TessBaseAPI.PageSegMode.PSM_AUTO);
            api.setImage(bitmap);
            return api.getUTF8Text();
        } finally {
            api.recycle();
            bitmap.recycle();
        }
    }

    /** The picture upright (camera photos keep their rotation in EXIF) and scaled down. */
    private Bitmap load(Uri uri) throws Exception {
        BitmapFactory.Options bounds = new BitmapFactory.Options();
        bounds.inJustDecodeBounds = true;
        try (InputStream in = getContentResolver().openInputStream(uri)) { BitmapFactory.decodeStream(in, null, bounds); }
        if (bounds.outWidth <= 0) return null;
        int sample = 1;
        while (Math.max(bounds.outWidth, bounds.outHeight) / (sample * 2) >= MAX_SIDE) sample *= 2;
        BitmapFactory.Options opts = new BitmapFactory.Options();
        opts.inSampleSize = sample;
        Bitmap bitmap;
        try (InputStream in = getContentResolver().openInputStream(uri)) { bitmap = BitmapFactory.decodeStream(in, null, opts); }
        if (bitmap == null) return null;
        float rotation = 0;
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            int o = new ExifInterface(in).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL);
            rotation = o == ExifInterface.ORIENTATION_ROTATE_90 ? 90 : o == ExifInterface.ORIENTATION_ROTATE_180 ? 180
                    : o == ExifInterface.ORIENTATION_ROTATE_270 ? 270 : 0;
        }
        if (rotation == 0) return bitmap;
        Matrix m = new Matrix();
        m.postRotate(rotation);
        Bitmap upright = Bitmap.createBitmap(bitmap, 0, 0, bitmap.getWidth(), bitmap.getHeight(), m, true);
        if (upright != bitmap) bitmap.recycle();
        return upright;
    }

    /** Scanned lines -> paragraphs (= the Kotlin Markdown.tidyOcr): hyphenated words joined, lists kept. */
    static String tidy(String raw) {
        if (raw == null) return null;
        List<String> paragraphs = new ArrayList<>();
        for (String p : raw.replace("\r", "").split("\n\\s*\n")) {
            StringBuilder out = new StringBuilder();
            for (String l : p.split("\n")) {
                String line = l.trim();
                if (line.isEmpty()) continue;
                boolean listy = LISTY.matcher(line).find();
                if (out.length() == 0) out.append(line);
                else if (out.charAt(out.length() - 1) == '-' && Character.isLowerCase(line.charAt(0))) {
                    out.setLength(out.length() - 1);
                    out.append(line);
                } else if (listy || (".:;!?".indexOf(out.charAt(out.length() - 1)) >= 0 && Character.isUpperCase(line.charAt(0)))) {
                    out.append('\n').append(line);
                } else out.append(' ').append(line);
            }
            String text = out.toString().replace("•", "-").replaceAll(" {2,}", " ");
            if (!text.isBlank()) paragraphs.add(text);
        }
        return String.join("\n\n", paragraphs);
    }
}
