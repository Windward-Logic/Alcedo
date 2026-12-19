//! Linux system tray via StatusNotifierItem: the shared ksni item
//! (`alcedo_app::tray`), with GNOME's look and its hop to the main loop.

#[cfg(target_os = "linux")]
mod imp {
    use std::sync::Arc;

    use alcedo_app::tray::{AlcedoTray, OnTrayClick, TrayEvent, TrayLabels, TrayLook, TrayPixmap};
    use relm4::gtk::glib;

    use crate::settings;

    /// GNOME's id and icon name.
    const APP_ID: &str = "email.alcedo.Mail";

    fn tray_look() -> TrayLook {
        TrayLook {
            id: APP_ID.into(),
            icon_name: APP_ID.into(),
            icon_theme_path: crate::theme::tray_icon_theme_path(),
            pixmaps: crate::theme::app_icon_argb_pixmaps()
                .into_iter()
                .map(|icon| TrayPixmap {
                    width: icon.width,
                    height: icon.height,
                    argb32: icon.argb32,
                })
                .collect(),
        }
    }

    /// ksni calls from its own thread; GTK is reached on the main loop.
    fn on_main_loop(
        show: Arc<dyn Fn() + Send + Sync>,
        quit: Arc<dyn Fn() + Send + Sync>,
    ) -> OnTrayClick {
        Arc::new(move |event| {
            let callback = match event {
                TrayEvent::Activate | TrayEvent::ShowWindow => show.clone(),
                TrayEvent::Quit => quit.clone(),
            };
            glib::MainContext::default().invoke(move || callback());
        })
    }

    pub struct TrayHandle {
        inner: Option<alcedo_app::tray::TrayHandle>,
    }

    impl TrayHandle {
        fn inactive() -> Self {
            Self { inner: None }
        }
    }

    pub fn start_tray(
        show_fn: impl Fn() + Send + Sync + 'static,
        quit_fn: impl Fn() + Send + Sync + 'static,
    ) -> TrayHandle {
        if !settings::close_to_tray() {
            return TrayHandle::inactive();
        }

        let tray = AlcedoTray::new(
            tray_look(),
            TrayLabels::translated(),
            0,
            on_main_loop(Arc::new(show_fn), Arc::new(quit_fn)),
        );
        TrayHandle {
            inner: alcedo_app::tray::spawn(tray),
        }
    }

    pub fn set_tray_unread(handle: &TrayHandle, unread: u32) {
        if let Some(inner) = &handle.inner {
            inner.set_unread(unread);
        }
    }

    pub fn stop_tray(handle: &mut Option<TrayHandle>) {
        if let Some(tray) = handle.take()
            && let Some(inner) = tray.inner
        {
            inner.stop();
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    pub struct TrayHandle;

    pub fn start_tray(
        _show_fn: impl Fn() + Send + Sync + 'static,
        _quit_fn: impl Fn() + Send + Sync + 'static,
    ) -> TrayHandle {
        TrayHandle
    }

    pub fn set_tray_unread(_handle: &TrayHandle, _unread: u32) {}

    pub fn stop_tray(_handle: &mut Option<TrayHandle>) {}
}

pub use imp::{TrayHandle, set_tray_unread, start_tray, stop_tray};
