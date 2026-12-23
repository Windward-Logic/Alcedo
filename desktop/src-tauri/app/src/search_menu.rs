//! "Search the web" on the right-click menu of selected text. Like a link's
//! menu (`link_menu.rs`) it cannot come from the page: mail is shown in a frame
//! that runs no script. WebView2 and WKWebView keep their own menus.
//!
//! WebKitGTK says that the pointer is on selected text, not what the text is;
//! that is read from the primary selection (`platform/linux/`).

use alcedo_app::web_search::{search_query, web_search_url};
use alcedo_i18n::tr;

use crate::bridge::BridgeHandle;
use crate::platform::{browser_search, primary_selection};

/// Put "Search the web" on the menu of selected text in `window`.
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
                if !hit.context_is_selection()
                    || hit.context_is_editable()
                    || !primary_selection::is_ours()
                {
                    return false;
                }
                let search = SimpleAction::new("search-the-web", None);
                let bridge = bridge.clone();
                search.connect_activate(move |_, _| search_for_selection(bridge.clone()));
                let item = ContextMenuItem::from_gaction(&search, &tr!("Search the web"), None);
                // Below "Copy", as in browsers.
                let copy = menu
                    .items()
                    .iter()
                    .position(|item| item.stock_action() == ContextMenuAction::Copy);
                let place = copy.map_or(0, |copy| copy + 1);
                menu.insert(&item, i32::try_from(place).unwrap_or(0));
                // `false`: WebKit shows the menu as changed.
                false
            });
    })
}

/// Search for the selected text with the default browser's own search engine,
/// or, for a browser that cannot be asked, on a search page that opens the
/// same way as a link.
fn search_for_selection(bridge: BridgeHandle) {
    // The text is the mail's: never logged.
    primary_selection::with_text(move |text| {
        let Some(query) = search_query(text) else {
            return;
        };
        if !browser_search::open(&query) {
            bridge.link_clicked(web_search_url(&query));
        }
    });
}
