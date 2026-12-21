//! The right-click menu of a web link. The page cannot offer it: mail is shown
//! in a frame that runs no script, so only WebKitGTK knows a link was there.
//! WebView2 and WKWebView keep their own menus.
//!
//! "Open Website" takes the same way out as a click (`OpenLink`), so a link
//! whose text names another address is asked about first.

use alcedo_app::state::is_website_link;
use alcedo_i18n::tr;

use crate::bridge::BridgeHandle;

/// Put "Open Website" on the menu of every web link in `window`.
pub fn install(window: &tauri::WebviewWindow, bridge: BridgeHandle) -> tauri::Result<()> {
    use gtk::gio::SimpleAction;
    use webkit2gtk::{
        ContextMenuAction, ContextMenuExt, ContextMenuItem, ContextMenuItemExt, HitTestResultExt,
        WebViewExt,
    };

    window.with_webview(move |webview| {
        webview
            .inner()
            .connect_context_menu(move |_, menu, _, hit| {
                // In the editor the menu stays the editing one.
                let link = hit
                    .link_uri()
                    .filter(|url| !hit.context_is_editable() && is_website_link(url));
                let Some(url) = link else {
                    return false;
                };
                // WebKit's own ways to open it do nothing here (the frame may not
                // leave the mail) or say less than ours; copying the link stays.
                for item in menu.items() {
                    if matches!(
                        item.stock_action(),
                        ContextMenuAction::OpenLink
                            | ContextMenuAction::OpenLinkInNewWindow
                            | ContextMenuAction::DownloadLinkToDisk
                    ) {
                        menu.remove(&item);
                    }
                }
                let open = SimpleAction::new("open-website", None);
                let bridge = bridge.clone();
                open.connect_activate(move |_, _| bridge.link_clicked(url.to_string()));
                menu.prepend(&ContextMenuItem::from_gaction(
                    &open,
                    &tr!("Open Website"),
                    None,
                ));
                // `false`: WebKit shows the menu as changed.
                false
            });
    })
}
