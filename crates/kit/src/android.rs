//! What a phone needs beyond a window: where the system bars and the keyboard cover the screen (so words stay clear
//! of them while glass runs under them), and typing through the keyboard (GameActivity's text input, turned into
//! egui's text and backspace events).

use egui::Margin;
use jni::objects::{JObject, JValue};
use jni::{jni_sig, jni_str, JavaVM};
use winit::platform::android::activity::input::{TextInputState, TextSpan};
use winit::platform::android::activity::AndroidApp;

/// Pixels covered at each edge: left, top, right, bottom (the bottom includes the keyboard when it's up).
pub fn insets(app: &AndroidApp) -> Option<[i32; 4]> {
    // SAFETY: android-activity hands out the process's JavaVM and the activity's global reference; both outlive this.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| -> jni::errors::Result<[i32; 4]> {
        let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
        let window = env.call_method(&activity, jni_str!("getWindow"), jni_sig!("()Landroid/view/Window;"), &[])?.l()?;
        let decor = env.call_method(&window, jni_str!("getDecorView"), jni_sig!("()Landroid/view/View;"), &[])?.l()?;
        let insets = env
            .call_method(&decor, jni_str!("getRootWindowInsets"), jni_sig!("()Landroid/view/WindowInsets;"), &[])?
            .l()?;
        if insets.is_null() {
            return Ok([0; 4]);
        }
        let kind = |env: &mut jni::Env, name: &'static jni::strings::JNIStr| -> jni::errors::Result<i32> {
            env.call_static_method(jni_str!("android/view/WindowInsets$Type"), name, jni_sig!("()I"), &[])?.i()
        };
        let mask = kind(env, jni_str!("systemBars"))? | kind(env, jni_str!("displayCutout"))? | kind(env, jni_str!("ime"))?;
        let edges = env
            .call_method(&insets, jni_str!("getInsets"), jni_sig!("(I)Landroid/graphics/Insets;"), &[JValue::Int(mask)])?
            .l()?;
        let mut out = [0; 4];
        for (slot, name) in out.iter_mut().zip([jni_str!("left"), jni_str!("top"), jni_str!("right"), jni_str!("bottom")]) {
            *slot = env.get_field(&edges, name, jni_sig!("I"))?.i()?;
        }
        Ok(out)
    })
    .ok()
}

/// The safe area as egui margins, in points.
pub fn margins(pixels: [i32; 4], pixels_per_point: f32) -> Margin {
    let p = |v: i32| (v as f32 / pixels_per_point).round().clamp(0.0, 127.0) as i8;
    Margin { left: p(pixels[0]), top: p(pixels[1]), right: p(pixels[2]), bottom: p(pixels[3]) }
}

/// Keeps the phone keyboard and the focused field in step. The keyboard starts from the field's real text and cursor;
/// what it changes becomes egui events (`typing::diff`); a cursor it moves (sliding on the space bar) moves the
/// field's cursor; a cursor moved on the field (by touch) is told to the keyboard.
#[derive(Default)]
pub struct Typing {
    field: Option<egui::Id>,
    last_text: String,
    last_cursor: (usize, usize),
}

fn span(cursor: (usize, usize)) -> TextSpan {
    TextSpan { start: cursor.0, end: cursor.1 }
}

impl Typing {
    /// Call once a frame, after it's drawn; returns the events to feed egui on the next frame.
    pub fn update(&mut self, app: &AndroidApp, ctx: &egui::Context) -> Vec<egui::Event> {
        let Some(field) = crate::typing::focused(ctx) else {
            if self.field.take().is_some() {
                app.hide_soft_input(true);
            }
            return Vec::new();
        };
        if self.field != Some(field.id) {
            self.field = Some(field.id);
            self.tell_keyboard(app, &field.text, field.cursor);
            app.show_soft_input(true);
            return Vec::new();
        }
        let keyboard = app.text_input_state();
        let keyboard_cursor = (keyboard.selection.start.min(keyboard.selection.end), keyboard.selection.start.max(keyboard.selection.end));
        if keyboard.text != self.last_text {
            let events = crate::typing::diff(&self.last_text, &keyboard.text);
            self.last_text = keyboard.text;
            self.last_cursor = keyboard_cursor;
            return events;
        }
        if keyboard_cursor != self.last_cursor {
            // The keyboard moved the cursor (the space-bar slide).
            self.last_cursor = keyboard_cursor;
            crate::typing::move_cursor(ctx, field.id, keyboard_cursor.0, keyboard_cursor.1);
            return Vec::new();
        }
        if field.text != self.last_text || field.cursor != self.last_cursor {
            // Changed on the field itself (a touch moved the cursor, a key on a hardware keyboard).
            self.tell_keyboard(app, &field.text, field.cursor);
        }
        Vec::new()
    }

    fn tell_keyboard(&mut self, app: &AndroidApp, text: &str, cursor: (usize, usize)) {
        self.last_text = text.to_string();
        self.last_cursor = cursor;
        app.set_text_input_state(TextInputState { text: text.to_string(), selection: span(cursor), compose_region: None });
    }
}

/// Runs `work` with the app's activity (ndk-context, set by android-activity): for calls that have no `AndroidApp`.
fn with_activity<T>(work: impl FnOnce(&mut jni::Env, &JObject) -> jni::errors::Result<T>) -> Option<T> {
    let ctx = ndk_context::android_context();
    // SAFETY: the process's JavaVM and the activity's global reference, kept alive by android-activity.
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) };
    vm.attach_current_thread(|env| -> jni::errors::Result<T> {
        let activity = unsafe { JObject::from_raw(env, ctx.context().cast()) };
        work(env, &activity)
    })
    .ok()
}

/// Asks once for leave to post notifications (Android 13+; earlier versions allow it already).
pub fn ask_notification_permission() {
    with_activity(|env, activity| {
        let sdk = env.get_static_field(jni_str!("android/os/Build$VERSION"), jni_str!("SDK_INT"), jni_sig!("I"))?.i()?;
        if sdk < 33 {
            return Ok(());
        }
        let name = env.new_string("android.permission.POST_NOTIFICATIONS")?;
        let granted = env.call_method(activity, jni_str!("checkSelfPermission"), jni_sig!("(Ljava/lang/String;)I"),
            &[JValue::Object(&name)])?.i()?;
        if granted == 0 {
            return Ok(());
        }
        let list = env.new_object_array(1, jni_str!("java/lang/String"), JObject::null())?;
        env.set_object_array_element(&list, 0, &name)?;
        env.call_method(activity, jni_str!("requestPermissions"), jni_sig!("([Ljava/lang/String;I)V"),
            &[JValue::Object(&list), JValue::Int(7)])?;
        Ok(())
    });
}

/// Posts a notification on the app's own channel (`channel` = its id and name). Tapping it opens the app.
pub fn notify(channel: &str, title: &str, body: &str) -> bool {
    with_activity(|env, activity| {
        let service = env.new_string("notification")?;
        let manager = env.call_method(activity, jni_str!("getSystemService"), jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
            &[JValue::Object(&service)])?.l()?;
        let id = env.new_string(channel)?;
        // 3 = IMPORTANCE_DEFAULT (sound + shade, no pop-over)
        let ch = env.new_object(jni_str!("android/app/NotificationChannel"), jni_sig!("(Ljava/lang/String;Ljava/lang/CharSequence;I)V"),
            &[JValue::Object(&id), JValue::Object(&id), JValue::Int(3)])?;
        env.call_method(&manager, jni_str!("createNotificationChannel"), jni_sig!("(Landroid/app/NotificationChannel;)V"), &[JValue::Object(&ch)])?;
        let builder = env.new_object(jni_str!("android/app/Notification$Builder"), jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
            &[JValue::Object(activity), JValue::Object(&id)])?;
        let info = env.call_method(activity, jni_str!("getApplicationInfo"), jni_sig!("()Landroid/content/pm/ApplicationInfo;"), &[])?.l()?;
        let mut icon = env.get_field(&info, jni_str!("icon"), jni_sig!("I"))?.i()?;
        if icon == 0 {
            icon = env.get_static_field(jni_str!("android/R$drawable"), jni_str!("ic_dialog_info"), jni_sig!("I"))?.i()?;
        }
        env.call_method(&builder, jni_str!("setSmallIcon"), jni_sig!("(I)Landroid/app/Notification$Builder;"), &[JValue::Int(icon)])?;
        let t = env.new_string(title)?;
        let b = env.new_string(body)?;
        env.call_method(&builder, jni_str!("setContentTitle"), jni_sig!("(Ljava/lang/CharSequence;)Landroid/app/Notification$Builder;"), &[JValue::Object(&t)])?;
        env.call_method(&builder, jni_str!("setContentText"), jni_sig!("(Ljava/lang/CharSequence;)Landroid/app/Notification$Builder;"), &[JValue::Object(&b)])?;
        env.call_method(&builder, jni_str!("setAutoCancel"), jni_sig!("(Z)Landroid/app/Notification$Builder;"), &[JValue::Bool(true)])?;
        // tap = back to the app: the launcher intent as a pending intent (FLAG_IMMUTABLE = 1 << 26)
        let pm = env.call_method(activity, jni_str!("getPackageManager"), jni_sig!("()Landroid/content/pm/PackageManager;"), &[])?.l()?;
        let pkg = env.call_method(activity, jni_str!("getPackageName"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
        let launch = env.call_method(&pm, jni_str!("getLaunchIntentForPackage"), jni_sig!("(Ljava/lang/String;)Landroid/content/Intent;"),
            &[JValue::Object(&pkg)])?.l()?;
        if !launch.is_null() {
            let pending = env.call_static_method(jni_str!("android/app/PendingIntent"), jni_str!("getActivity"),
                jni_sig!("(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;"),
                &[JValue::Object(activity), JValue::Int(0), JValue::Object(&launch), JValue::Int(1 << 26)])?.l()?;
            env.call_method(&builder, jni_str!("setContentIntent"), jni_sig!("(Landroid/app/PendingIntent;)Landroid/app/Notification$Builder;"),
                &[JValue::Object(&pending)])?;
        }
        let note = env.call_method(&builder, jni_str!("build"), jni_sig!("()Landroid/app/Notification;"), &[])?.l()?;
        let tag = (title.len() as i32).wrapping_mul(31).wrapping_add(body.len() as i32);
        env.call_method(&manager, jni_str!("notify"), jni_sig!("(ILandroid/app/Notification;)V"), &[JValue::Int(tag), JValue::Object(&note)])?;
        Ok(())
    })
    .is_some()
}

/// Calls a no-argument method of the app's own activity (a `GameActivity` subclass with extra methods).
pub fn activity_call(method: &str) -> bool {
    with_activity(|env, activity| {
        let name = jni::strings::JNIString::from(method);
        env.call_method(activity, &name, jni_sig!("()V"), &[])?;
        Ok(())
    })
    .is_some()
}

/// Calls a no-argument activity method that returns a String (`None` = null | no such method).
pub fn activity_string(method: &str) -> Option<String> {
    with_activity(|env, activity| {
        let name = jni::strings::JNIString::from(method);
        let value = env.call_method(activity, &name, jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
        if value.is_null() {
            return Ok(None);
        }
        let s = jni::objects::JString::cast_local(env, value)?;
        Ok(Some(s.try_to_string(env)?))
    })
    .flatten()
}
