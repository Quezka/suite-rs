//! Tray icon (linux: StatusNotifierItem via `ksni`, gnome needs appindicator ext = ubuntu default).
//! App polls `Tray::events` each frame (also while hidden: runner ticks unseen) -> show window | quit.
//! windows: `tray-icon` (notification area; left click = show, menu = status | show | quit); made on the main
//! thread before the runner starts, whose winit loop pumps its messages. Other OS: `spawn` -> None.

use std::sync::mpsc::{channel, Receiver};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    Show,
    Quit,
}

pub struct Tray {
    rx: Receiver<TrayEvent>,
    #[cfg(target_os = "linux")]
    handle: ksni::blocking::Handle<imp::Item>,
    #[cfg(windows)]
    win: win::Parts,
}

impl Tray {
    /// Clicks since last call.
    pub fn events(&self) -> Vec<TrayEvent> {
        #[allow(unused_mut)]
        let mut out: Vec<TrayEvent> = self.rx.try_iter().collect();
        #[cfg(windows)]
        out.extend(self.win.events());
        out
    }

    /// Tooltip / status line under the title (e.g. "Connected to Redmi").
    pub fn set_status(&self, status: &str) {
        #[cfg(target_os = "linux")]
        {
            let s = status.to_string();
            self.handle.update(move |t| t.status = s);
        }
        #[cfg(windows)]
        self.win.set_status(status);
        #[cfg(not(any(target_os = "linux", windows)))]
        let _ = status;
    }
}

/// `icon`: RGBA pixels + side. Labels already translated. None = no tray here (or no D-Bus).
pub fn spawn(id: &str, title: &str, icon: Option<(Vec<u8>, u32)>, show: &str, quit: &str) -> Option<Tray> {
    let (tx, rx) = channel::<TrayEvent>();
    #[cfg(target_os = "linux")]
    {
        use ksni::blocking::TrayMethods;
        let item = imp::Item {
            id: id.into(),
            title: title.into(),
            status: String::new(),
            icon: icon.map(|(rgba, side)| imp::argb(&rgba, side)),
            show: show.into(),
            quit: quit.into(),
            tx,
        };
        let handle = item.spawn().ok()?;
        Some(Tray { rx, handle })
    }
    #[cfg(windows)]
    {
        let _ = (id, tx);
        let win = win::Parts::new(title, icon?, show, quit)?;
        Some(Tray { rx, win })
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (id, title, icon, show, quit, tx, rx);
        None
    }
}

#[cfg(windows)]
mod win {
    use super::TrayEvent;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    pub struct Parts {
        icon: TrayIcon,
        title: String,
        status: MenuItem,
        show: MenuItem,
        quit: MenuItem,
    }

    impl Parts {
        pub fn new(title: &str, (rgba, side): (Vec<u8>, u32), show: &str, quit: &str) -> Option<Self> {
            let status = MenuItem::new("", false, None);
            let show = MenuItem::new(show, true, None);
            let quit = MenuItem::new(quit, true, None);
            let menu = Menu::new();
            menu.append_items(&[&status, &PredefinedMenuItem::separator(), &show, &quit]).ok()?;
            let icon = TrayIconBuilder::new().with_tooltip(title).with_menu(Box::new(menu))
                .with_menu_on_left_click(false) // left click = show the window
                .with_icon(Icon::from_rgba(rgba, side, side).ok()?).build().ok()?;
            Some(Self { icon, title: title.into(), status, show, quit })
        }

        pub fn events(&self) -> Vec<TrayEvent> {
            let mut out = Vec::new();
            while let Ok(e) = TrayIconEvent::receiver().try_recv() {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    out.push(TrayEvent::Show);
                }
            }
            while let Ok(e) = MenuEvent::receiver().try_recv() {
                if e.id == *self.show.id() { out.push(TrayEvent::Show) }
                if e.id == *self.quit.id() { out.push(TrayEvent::Quit) }
            }
            out
        }

        pub fn set_status(&self, status: &str) {
            self.status.set_text(status);
            let tip = if status.is_empty() { self.title.clone() } else { format!("{} · {status}", self.title) };
            let _ = self.icon.set_tooltip(Some(tip));
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::TrayEvent;
    use std::sync::mpsc::Sender;

    pub struct Item {
        pub id: String,
        pub title: String,
        pub status: String,
        pub icon: Option<ksni::Icon>,
        pub show: String,
        pub quit: String,
        pub tx: Sender<TrayEvent>,
    }

    /// RGBA -> ARGB32 network order (SNI wants it).
    pub fn argb(rgba: &[u8], side: u32) -> ksni::Icon {
        let data = rgba.chunks_exact(4).flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
        ksni::Icon { width: side as i32, height: side as i32, data }
    }

    impl ksni::Tray for Item {
        fn id(&self) -> String {
            self.id.clone()
        }
        fn title(&self) -> String {
            self.title.clone()
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            self.icon.iter().map(|i| ksni::Icon { width: i.width, height: i.height, data: i.data.clone() }).collect()
        }
        fn icon_name(&self) -> String {
            if self.icon.is_some() { String::new() } else { self.id.clone() }
        }
        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip { title: self.title.clone(), description: self.status.clone(), ..Default::default() }
        }
        fn activate(&mut self, _x: i32, _y: i32) {
            let _ = self.tx.send(TrayEvent::Show);
        }
        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            use ksni::menu::StandardItem;
            let mut items: Vec<ksni::MenuItem<Self>> = Vec::new();
            if !self.status.is_empty() {
                items.push(StandardItem { label: self.status.clone(), enabled: false, ..Default::default() }.into());
                items.push(ksni::MenuItem::Separator);
            }
            items.push(StandardItem { label: self.show.clone(), activate: Box::new(|t: &mut Self| { let _ = t.tx.send(TrayEvent::Show); }), ..Default::default() }.into());
            items.push(StandardItem { label: self.quit.clone(), activate: Box::new(|t: &mut Self| { let _ = t.tx.send(TrayEvent::Quit); }), ..Default::default() }.into());
            items
        }
    }
}
