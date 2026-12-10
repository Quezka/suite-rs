# suite-rs

The Quezka suite rewritten in Rust (decided 2026-11-09): every app, desktop and phone, one by one, on egui + wgpu.
Order: the shared kit (`crates/kit`, quezka-kit) first, then Quire, then the rest. Data files, Quire's sync payloads and
the quire-server protocol must stay compatible with the Python and Kotlin apps they replace.

- Clean Architecture in every app (domain ← application ← infrastructure/presentation), enforced by a test, as in the
  Python apps. The user doesn't see well: big, high-contrast UI by default; high contrast never uses glass.
- Look (2026-11-14, user): Material 3 tonal, NO glass (as Python kit 0.13); headers solid `th.raised` once scrolled; `glass.rs` legacy, no new use. Plain backgrounds, solid content. Never a gradient wash or colour blobs
  (the user called that "AI slop"). Corners nest: `theme::OUTER_RADIUS` 20 for outer surfaces, `GAP` 10 between them
  and from the window edge, `theme::nested(outer, padding)` inside.
- Glass (`crates/kit/src/glass.rs`, `glass.wgsl`): `glass::pane(painter, rect, radius, th, weight, floating)` adds a
  paint callback. `Compositor::render_scene` draws egui's paint list in pieces: what's before a pane into the scene
  texture, a dual-Kawase blur (4 levels), the pane (rounded SDF, tint, saturation, top rim), then the rest. Paint a
  pane's words after the pane. Chrome goes in a Foreground `Area` (with `.fade_in(false)`, or its words fade in while
  the glass doesn't) so it's painted after the content. The pane draws its own shadow (in the shader), so the glass
  never blurs its own shadow. `GlassPane.tint` is a Color32 (stored premultiplied): unmultiply before the shader.
- Kit modules: `theme` (tokens, radii), `fonts` (Manrope, `Weight`), `style` (egui visuals, 16 pt body), `icons`
  (Material Symbols via resvg; add names in `tools/make_symbols.py`), `widgets` (ported from Pillion's `m3.rs`, plus
  `sidebar_item`, `settings_card`, `setting_row`, `switch`), `glass`, `runner`. Examples: `glass_demo`, `settings_demo`
  (`--dark`, `--contrast`, `--scroll N`).
- Run: `cargo run --example glass_demo`. Check without a window: `--screenshot x.png [--dark] [--scroll 140]`
  (offscreen through the same compositor). egui is 0.37 (`run_ui`, panels take `&mut Ui`), wgpu 30
  (`InstanceDescriptor::new_*_display_handle`, `queue.present`).
- Commit as quezka <arsdom15@gmail.com>, never the Claude account's email. Remotes: `origin` github.com/Quezka/suite-rs
  (public, GPL-3.0-only), `lan` git.lan backup. Push both.
- Android: GameActivity (winit `android-game-activity`), because NativeActivity can't carry the keyboard's text.
  The shell is a small Gradle project (`crates/kit-demo-android/android/gradle-shell`: games-activity 4.4.0,
  edge-to-edge theme, the Rust `.so` + `libc++_shared.so` in jniLibs). `kit::android` reads the system bars,
  cutout and keyboard insets over JNI (jni 0.22, `jni_str!`/`jni_sig!`) → `quezka_kit::safe_area(ctx)`; typing
  mirrors GameActivity's text state and `typing::diff` turns changes into egui Backspace/Text events.
  `crates/kit-demo-android` (`android_main` → `quezka_kit::run_android`); build with
  `bash crates/kit-demo-android/android/build.sh` (arm64, throwaway key in ~/.local/share/quezka-kitdemo). It
  scrolls by itself and logs frame times: `adb logcat -s quezka`. On the user's Redmi Note 11 Pro+ (Mali-G68,
  Vulkan, 60 Hz) it holds ~61 fps with two glass panes (2026-11-09). MIUI blocks `adb install` unless "Install via
  USB" is on: push the APK to /sdcard/Download and let the user install it. On the real phone never send gestures
  into the user's own apps (a swipe once deleted notes).
- Quire (`crates/quire`): Clean Architecture (`domain`, `application`, `infrastructure`; `tests/architecture.rs`).
  Done: every domain rule (model, payroll, water, medicine, sleep, focus, register, ical; money removed 2026-11-14); the SQLite
  schema v20 + migrations, identical to the Python app's (either app can open the same file); the sync store
  (triggers, outgoing/apply/mark_sent/pending/mark_all_dirty/clear_all), byte-compatible records. Parity:
  `python3 tools/quire_fixtures.py` (needs ../quire and its venv) writes `crates/quire/tests/fixtures/*`, and
  `payroll_parity`, `rules_parity`, `storage_parity` check the Rust answers against the Python ones. Python's
  `round()` is `round_ties_even` (ints) or `model::round2` (2 places, via formatting); payroll's round2 adds 1e-9.
  Next: repositories, application services, cloud backends (Firebase, quire-server), then the screens.

- Quay (`crates/quay`, 2026-11-09): the suite launcher, rewritten from Python. Same layers (tests/architecture.rs),
  `curl` for HTTP (no TLS stack), `dpkg-query`/`pkexec apt-get` on Linux, `reg` + the Inno setup on Windows, real app
  icons bundled from each repo (`tools/quay_icons.sh`, drawn with `quezka_kit::icons::picture`). `quay --demo`,
  `--screenshot x.png [--dark]`, `--write-icon x.png|x.ico` (packaging), `QUAY_LANG=it|ru`. Released from the
  Quezka/quay repo, whose CI builds this crate at the commit in its `suite-rs.ref`.

- App icons: `tools/make_app_icons.py` -> `icons/apps/` (svg + android fg/bg); one template, plain colour, white Material Symbol; copy into each repo + Quay bundle.
- Quay 0.7 (2026-11-15): filter chips, 2 card columns >= 1180 wide, buttons under text in cards < 560, one header button when narrow.
- Kit runner `Options.close_hides` (2026-11-15): window X hides, app runs on unseen (250 ms tick); `ViewportCommand::Close` quits; `Visible(true)` reopens a window on the same gpu (textures kept).
- Tether 0.2 (2026-11-15): desktop layout (sidebar | section; messages = list | bubbles; < 760 wide -> tabs), single instance via `$XDG_RUNTIME_DIR/tether.sock` (2nd launch -> show), autostart on first run (`tether --background`), drop files -> phone, Ctrl+1..4, `--demo --section N --thread ADDR`.
- Quire port progress (2026-11-16): application layer started: `application/{errors,bus,ports,tasks,ideas,planner,digest,notes,timetable,water,medicine,sleep,focus,work,reminders,quiet,sync,school,school_records,calendar,updates,startup}.rs` (+ focus blocks in `domain/focus.rs`) (planner day agenda = Python, `tests/agenda_parity.rs` + fixture `agenda.json`), repositories `infrastructure/repositories.rs` (Sqlite{Settings,Courses,Tasks,Ideas}, same SQL/order as Python), `domain/ideas.rs`; tests `tests/services.rs`. Services hold `Rc<dyn Port>` (single-threaded, UI thread). Cloud: `infrastructure/{http,firebase,quire_server,cloud}.rs` (ureq + rustls behind the `Http` trait; tests/cloud.rs uses a fake). School: `application/school.rs` + `infrastructure/classeviva.rs` (tests/classeviva.rs = Python canned JSON). school_records = Python (`agenda_parity.rs` school fixture). Calendar: `application/calendar.rs` + `infrastructure/system_calendar.rs` (ics = Python, `agenda_parity.rs`). Updates: `application/updates.rs` (`UpdateWorker` = Send half for worker thread) + `infrastructure/updates.rs` (`Fetch` trait streams, tests/updates.rs = Python tests). Startup: `application/startup.rs` + `infrastructure/login_item.rs` on `kit::autostart` (quay + tether also on it). Application layer = done. Wiring: `src/bootstrap.rs` (`build_services` + `Overrides`, = Python `bootstrap.py`; infra `clock`, `paths`, `quiet`; tests/bootstrap.rs). Todo infra: ligature (diagram editor), demo register. Kit pieces done: `kit::{i18n,autostart,forms}` (fields, dialog, menu, date/time picker, width classes, checkbox). Screens: `presentation/{window,today,ideas,common,format,i18n,messages}.rs`; bin `quire-rs` (`--demo` = copy of `tests/fixtures/python.db` in tmp; `--page ideas`, `--screenshot f.png --width --height`, `QUIRE_LANG`). `messages.rs` = `python3 tools/quire_messages.py` (from Python catalogues). Work on branch `quire-rust-port` (user 2026-11-16: separate branches). Next: today time grid + quick log, week, tasks page, notes (block editor last), settings, tray + notifications, then focus/water/sleep/school/work pages.

## build + test = CI only (user 2026-11-30)
! no `cargo build|test|run` on the laptop <- 14 GB RAM, egui/wgpu test links filled it twice
push branch -> `.github/workflows/test.yml` (linux test + windows check + quire screenshots artifact `quire-screens`)
read result: `gh run watch <id> --exit-status` ; screens: `gh run download <id> -n quire-screens`
parity fixtures: `python3 tools/quire_fixtures.py` (python only, light) after any python quire schema/payload change
## quire rust = python 0.56 plan (user yes 2026-11-30)
python quire = feature freeze; rust gets: today grid + quick log, week, tasks, notes (block editor), school, work, focus, health (sleep/water/medicine), ideas, meals, passwords (vault file `<db>.vault` = scrypt n=2^16 r=8 p=1 + aes-gcm aad `quire-vault`, magic `QVLT1`), settings, sync ui, tray, notifications, digest, splash
schema v22 + sync kinds = python (done 2026-11-30)
done 2026-11-30: week page (`presentation/week.rs`, shared `time_grid.rs` 0..24 h opens at morning, `event_dialog.rs`); rust-only words -> `tools/quire_rust_only_messages.py` then `python3 tools/quire_messages.py`
done 2026-11-30 (2): today = day time grid (wide) + `quick_log.rs`; `tasks.rs` Coursework page + `task_dialog.rs` (Ctrl+T); `timetable.rs` editors (courses + class times, routines with `minutes` [domain/repo/planner now = python v21], jobs name/colour/pay, one-off shifts), opened by clicking items (`week::Open::for_item`) or Week's Add / Timetable strips; `--editor courses|jobs|routine|event|shift` for CI screenshots; parity tests copy the db once per call (parallel race)
todo inside done pages: weekly shift skip/replace menu, job weekly schedule + contract/tax (Work page), class -> notes/homework menu, time picker "to" alignment
done 2026-12-01: `health.rs` (sleep | water | medicine + medicine editor), `focus.rs` (ring, task|project, block, stats, durations; window ticks timer), `work.rs` (week/month totals, upcoming shifts, `JobDetails` = weekly schedule + pay mode + tax model, payslips); `--page sleep|water|medicine|focus|work`
done 2026-12-01 (2): `meals.rs` + `application/meals.rs` + `SqliteMeals` (Topic::Meals, shopping ticks in settings `meals.bought.<monday>`); `passwords.rs` + `domain/vault.rs` + `application/vault.rs` + `infrastructure/vault.rs` (`<db>.vault`, scrypt 2^16 + aes-gcm, `tests/vault_parity.rs` opens `fixtures/python.vault`, master `correct horse battery`); `school.rs` (connect, sync = fetch on thread + apply on ui, overview tiles, grades, agenda, absences, notices, lessons); kit icons meal/key/cart
done 2026-12-02: `notes.rs` (grouped list, notebooks, md editor + format bar, preview, autosave 1.5 s, flush on page leave/quit); todo notes: pictures, ligature, pdf, rename topic, block editor
done 2026-12-02 (2): `settings.rs` (language per device `ui.language`, startup, reminders + digest, dnd + `#quiet` / `marked_only`, calendar, sync = quire server sign-in + sync on worker thread, updates); `alerts.rs` (reminders, water, medicine, bedtime, focus phases, digest -> `Notifier` port, `infrastructure/notify.rs` notify-send | winrt toast); tray + `--background` + close hides; intro splash; digest = python 0.56 (routines, all_day, more, meals, prep) + `digest_text.rs` + Today Digest button; school: books + documents tab, trend chart + what do I need per subject
done 2026-12-02 (3): open notice text, update flow (`updates_ui.rs`), firebase sync setup
done 2026-12-02 (4): note pictures (`note_images.rs`: file | clipboard (arboard) | drop, fit 700 KB = python), rename topic, Edit in Ligature (`DiagramEditor` port, `infrastructure/ligature.rs`, file polled 1 s)
done (5): class menu (class notes -> Notes page via `open_note`, add homework, edit course), weekly shift menu (change this week = `ShiftDialog::replacing`, skip, edit schedule)
done (6): notes pdf export (`note_pdf.rs`, genpdf + manrope, pictures as jpeg)
done (7): time pickers fixed size (rows line up), notes shown -> one pdf
done (8): notes editor formatted as you type (`note_style.rs` layouter, marks faded not hidden)
done 2026-12-03: dialog height (`min_scrolled_height`), settings = appearance/contrast/interface size (`App::ui_scale` in kit), currency (`format::money`), chime (`ui.chime`, `assets/chime.wav`), your data (`Storage` port: backup, open folder), phone QR (`qrcode`), shortcuts list + about; Today Inbox card (replaces Day notes = python); global shortcuts (Ctrl+, D R F N, Ctrl+Shift+W E C); sleep log-a-night + insights; ideas note/copy/bring back/export; notebooks edit/delete, + new note in group; school sync status + What's new, attachments/documents download (`FileOpener` port), unread only
done 2026-12-03 (2): tray New idea (kit `spawn_with_actions`, `TrayEvent::Action`), day grid zoom (`time_grid::zoom`), notes marks hidden off the cursor line (tiny transparent glyphs), task rows details + source
left: small python-only bits (water "Between" hours, focus "Restart the block", week empty hint); not run by hand on a real desktop yet
## quire rust = main desktop app (2026-12-03, user)
merged `quire-rust-port` -> main ; ver `0.57.0` @ `crates/quire/Cargo.toml`
release @ Quezka/quire repo: ci builds `quire-rs` @ `suite-rs.ref` -> `quire_<ver>_amd64.deb` (`/opt/quire/Quire` + `/usr/bin/quire` = python layout) + `Quire-<ver>-windows-x64-setup.exe` (same AppId) => quay + in-app updater see it
new release: bump ver here -> push main -> quire repo: `suite-rs.ref` + CHANGELOG + `quire/__init__.py` ver (android versionName) -> tag `v<ver>`
single instance `infrastructure/single_instance.rs` (`quire.sock` | port `47613`) ; `--water` ; `--write-icon`
## ligature rust (2026-12-04)
`crates/ligature` = python ligature 0.22 port ; parity `tools/ligature_fixtures.py` (run w/ `../ligature/.venv/bin/python`) -> json/sql/tables fixtures ; same sql 4 dialects
scene.rs = shapes for screen (painter.rs) + export (export.rs svg -> resvg png -> genpdf a4)
messages: `python3 tools/app_messages.py <app>` (generic, any python app w/ locales it/ru)
release @ Quezka/ligature (`suite-rs.ref`, `scripts/build_deb.sh` = python layout `/opt/ligature/Ligature`)
`cargo check -j 2 -p <crate>` @ laptop ok (no link) ; build/test/run = ci only
kit: `App::close_requested` (false = ask first), icons redo/zoom/fit/swap/pointer/entity/relationship/inherit/class/align/side-panel/database
## facet / gantry / bivouac rust (2026-12-04)
released: facet `0.11.0`, gantry `0.17.0`, bivouac `0.17.0` ; each repo `suite-rs.ref` + `rust_release.py <app> <App>`
bivouac: fixtures = `tests/fakes.py` made-up manual only (! never real cybearly text) ; poppler: deb dep `poppler-utils`, windows bundle `app/poppler`
next: missive -> folio -> stagno -> natter ; phone apps = ask user first
git.lan unreachable away from home => push `lan` later
## missive rust (2026-12-04)
`crates/missive` = python missive 0.16 port ; own imap client (`infrastructure/imap.rs`) + smtp (`smtp.rs`) over rustls (`tls.rs`) ; mime = `mail-parser`
keyring: linux `SsCredential::new_with_no_target` (python entries: service `Missive`, user `account-<id>`)
reader = cleaned html -> `domain/rich.rs` blocks (no web engine) ; remote pictures only after user asks (`pictures.rs`, no redirects)
parity: `tools/missive_fixtures.py` (python.json + python.db) ; ! demo/fake mail only, never a real mailbox
## folio rust (2026-12-04)
`crates/folio` = python folio 0.12 port ; parity `tools/folio_fixtures.py` (python.db demo + values/criteria/sql/reports)
access: same `FolioAccess.jar` (java helper) ; found @ `<exe dir>/java/` ; windows bundles `jre/` (jlink) ; deb depends `default-jre-headless`
undo = data (`Undo` enum) not closures ; ui reloads when `Workspace.version` moves
done 2026-12-10: quire 0.61.0 calendar = gcal-like (`week.rs` View Day|Week|Month, mini month + Create when >= 1000 wide, `time_grid::{elide,on_color}` solid blocks) ; page label Calendar ; ci `--view day|week|month` -> `view-*.png`
## quire android rust (2026-12-10, user yes)
branch `quire-android-rust` ; crate `crates/quire-android` (cdylib `quire_android`, `android_main`) = `QuireWindow` + `quezka_kit::run_android`
preview id `io.github.quezka.quire.preview` (beside kotlin) ; final id `io.github.quezka.quire` => same data dir -> `phone_import` reads kotlin `databases/quire.db` records once
desktop-only deps (rfd arboard keyring) gated `not(android)` ; `presentation/files.rs` shim ; android creds = json @ data dir mode 600
ci job `android-preview` -> artifact `quire-preview-apk` ; phone screens `phone-*.png` (400x860)
todo: notifications, widgets, bedside provider (vesper), photo picker, share/capture, ocr, focus service, kotlin vault + prefs import, phone layout polish
done 2026-12-10 (2): android notify (kit `android::notify` + permission) ; kotlin vault import (`phone_vault.rs`, port `LegacyVault`, on "make your vault")
done 2026-12-10 (3): event own notifications = gcal (`Event.alerts` "0,60" col `events.alerts` rust-only + sync key `alerts` list only when set ; `ReminderService::due` per alert ; dialog "Notifications") ; kotlin mirrors
done 2026-12-10 (4): android photo picker + share text -> idea = java `ShareActivity` | `PickActivity` -> files `<files>/inbox/{share-*.txt,picked-*}` -> rust `files::take_*` ; kit `start_activity` ; ! no GameActivity subclass <- hung first frame @ emulator ; share verified @ ci (`share.png`)
done 2026-12-10 (5): android reminders w/ app closed = rust `ReminderService::coming(72)` -> `<files>/alarms.json` [{at ms, title, body}] -> java `QuireApplication` (on pause) + `Alarms` (AlarmManager exact|inexact, `Fire` notif, `Boot`) ; in-app event notif off @ android ; ! unverified on device (ci emulator has no events, run-as fails on release apk)
done 2026-12-10 (6): vesper feed = rust `presentation/bedside.rs` -> `<files>/bedside.json` (today/tomorrow items ms, tasks, focus) -> java `BedsideProvider` (`${applicationId}.bedside`, perm `${applicationId}.permission.READ_BEDSIDE`) => preview != kotlin authority ; vesper sees it only after final id switch
done 2026-12-10 (7): android focus phase end -> alarms.json too ; java `QuireApplication` FileObserver on alarms.json => alarms set while open ; in-app focus + event notif off @ android
done 2026-12-10 (8): android home widget = java `NextWidget` (now|next today, tomorrow first, tasks due) <- `BedsideProvider.attachTo` row ; refresh on `bedside.json` change (FileObserver) + 30 min
done 2026-12-10 (9): android text from photo = java `OcrActivity` (mlkit `text-recognition` bundled latin ; ! no tesseract4android <- its libjpeg.so => app never starts ; tidy = kotlin `Markdown.tidyOcr`) ; manifest configChanges = all (relaunch hung GameActivity) -> inbox `ocr-*.txt` -> notes editor at cursor ; button only @ android
done 2026-12-10 (10): phone layout polish = button/chip rows `horizontal_wrapped` ; ! `ui.set_max_width(N)` sets width (widens narrow) -> use `available_width().min(N)` ; focus `stepper_row` ; startup card hidden @ android ; quire 0.62.1
