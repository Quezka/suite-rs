package io.github.quezka.quirers;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.widget.Toast;

import com.google.android.gms.tasks.Tasks;
import com.google.mlkit.vision.common.InputImage;
import com.google.mlkit.vision.text.TextRecognition;
import com.google.mlkit.vision.text.TextRecognizer;
import com.google.mlkit.vision.text.latin.TextRecognizerOptions;


import java.io.File;
import java.io.FileOutputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.regex.Pattern;

/**
 * Text from a photo (= the Kotlin app's ocr/Ocr.kt): pick a picture, read it offline with ML Kit (latin script),
 * tidy the lines into paragraphs, and drop the text in files/inbox/ocr-*.txt for the note editor.
 */
public class OcrActivity extends Activity {
    private static final int PICK = 42;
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

    /** ML Kit, bundled latin model (offline); the picture's EXIF rotation is handled by InputImage. */
    private String read(Uri uri) throws Exception {
        InputImage image = InputImage.fromFilePath(this, uri);
        TextRecognizer reader = TextRecognition.getClient(TextRecognizerOptions.DEFAULT_OPTIONS);
        try {
            return Tasks.await(reader.process(image)).getText();
        } finally {
            reader.close();
        }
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
