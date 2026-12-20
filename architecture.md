# Alcedo architecture (locked decisions)

## Product

- **App ID:** `email.alcedo.Mail`
- **Binary:** `alcedo`
- **Target:** Ubuntu 26.04 LTS, GNOME 50, Wayland
- **Edition / MSRV:** Rust 2024, rustc 1.93

## Stack

- **UI:** Relm4 0.11 (`libadwaita`, `gnome_50`), GTK4, libadwaita
- **Mail HTML:** WebKitGTK 6 (widgets + sandboxed mail view in P8)
- **Async:** Tokio multi-thread runtime in the binary; Relm4 on GLib main loop
- **TLS:** rustls 0.23 only — no OpenSSL / native-tls. IMAP (and any extension that needs TLS) shares one `ClientConfig` from `alcedo-tls` (system trust store via rustls-native-certs, plus webpki-roots as a fallback), built once. reqwest (OAuth) uses `rustls-tls-native-roots`; lettre (SMTP) trusts webpki-roots plus the OS root store (`alcedo_tls::native_root_certs_der`), so it accepts the same self-managed CAs as IMAP.
- **Network timeouts:** every HTTP client sets connect (15 s) and request (60 s) timeouts; IMAP TLS handshakes time out after 20 s; the OAuth loopback drops stalled or oversized requests.
- **Transport security:** credentials and tokens are never sent in cleartext. IMAP is implicit TLS only; SMTP is implicit TLS or mandatory STARTTLS.
- **IMAP:** async-imap, two connections per account when the server allows (Inbox IDLE + command); single-session fallback otherwise
- **SMTP:** lettre with tokio1-rustls-tls on a per-account serial Tokio task (not on the IMAP command FIFO)
- **Store:** rusqlite, one writer thread plus one read-only reader thread (WAL, query_only). Not a connection pool.
- **Secrets:** oo7 (keyring / portal) — never SQLite. Outside Linux, `alcedo-oauth` keeps secrets in a session-only in-memory store until the desktop app gets Keychain / Credential Manager back ends.
- **OpenPGP crypto:** Sequoia with Nettle on Linux, CNG on Windows. OpenSSL is allowed for OpenPGP on macOS only (built from source into the app); TLS remains rustls everywhere.
- **OAuth:** PKCE + system browser loopback for Google and Microsoft. Google needs a client in `oauth.toml`; Microsoft uses `oauth.toml` first, then Alcedo's built-in public client, which a build can replace with `ALCEDO_MICROSOFT_CLIENT_ID`. Microsoft SMTP logs in with the account's primary sign-in name from the ID token, because SMTP rejects aliases that IMAP accepts. Gmail, Yahoo and generic IMAP use app passwords. Access tokens live in one in-memory cache per (account, purpose) in `alcedo-sync::oauth_token_cache`, refreshed 60 s before expiry under a per-account async mutex; the OAuth client config is re-read only when `oauth.toml` changes. Token endpoint errors are summarized, never logged raw.

## Crate graph

```
alcedo-core   → (serde, uuid, chrono, thiserror)     # domain types, MailProvider profiles, reply planning, routing, private_fs, byte_lru
alcedo-tls    → rustls + rustls-native-certs + webpki-roots
alcedo-store  → core (rusqlite, bundled SQLite)
alcedo-html   → core (ammonia sanitizer, tracker detection)
alcedo-oauth  → core + oo7 (Linux only) + oauth2 + reqwest
alcedo-imap   → core + html + tls
alcedo-smtp   → core (lettre)
alcedo-pgp    → core + sequoia-openpgp + sequoia-autocrypt (Nettle on Linux, CNG on Windows, vendored OpenSSL on macOS only)
alcedo-sync   → core, store, imap, smtp, oauth, html, pgp
alcedo-widgets → core + gtk/webkit
alcedo-ui     → core, html, oauth, widgets + relm4 (no Sequoia; PGP via UiCommand/SyncEvent only)
alcedo (bin)  → core, store, imap, smtp, oauth, sync, html, widgets, ui
```

OpenPGP: private keys and passphrases in **oo7** only; public keys and `pgp_sign_outgoing` in SQLite (`pgp_keys`, migration 015). Crypto runs on Tokio `spawn_blocking` in `alcedo-sync`, never on the GTK thread.

## Threading

- GTK thread: Relm4 UI, `UiCommand` out, `SyncEvent` in
- Tokio: per-account command IMAP worker, optional Inbox IDLE session, serial SMTP task
- Store: writer std::thread (migrations, writes) and one reader std::thread (autocommit reads, query_only).

## Local data and privacy

- Data dirs are created `0700`; the database (and its WAL/SHM), stored attachments and compose autosaves are `0600` (`alcedo_core::private_fs`). Older stores are tightened on open.
- Compose autosave: one JSON file per open composer under `<data>/alcedo/compose-drafts/`, written off the GTK thread. Attachment bytes are not autosaved (only their names, so the user can re-attach after a crash). All drafts from a previous session are offered back on start.
- "Open attachment" copies go to `$XDG_RUNTIME_DIR/alcedo/opened-attachments` (tmpfs) and are wiped at startup by the primary instance, along with the legacy `~/.cache/alcedo/attachments`.
- In-memory reader caches (text bodies, HTML bodies, attachment/inline bytes) are size-bounded LRUs; an evicted body is reloaded from the store when the message is opened.
- Outbound tracking pixels and read-receipt requests are off by default and disclosed in the composer when on.
- `ALCEDO_MOCK=1` runs on fixture data and never opens the real store.

## Code layout and known debt

The workspace is split by layer. New logic should land in small, testable modules (for example `alcedo-core::reply_planner`, `routing`, `subject`, `message_id`) and be called from the UI and sync layers rather than added to them.

### `alcedo-ui::mail` (mail window component)

`mail/mod.rs` holds `MailModel`, `MailMsg`, `MailInit`/`MailOutput`, the model's state types and the Relm4 `Component` impl (`view`, `init`, and an `update` that only routes each message group to a submodule). Each feature module adds its own `impl MailModel` block with an `update_<feature>` handler:

- `accounts` – add/edit/remove accounts, re-auth, PGP, identities, signatures, snippets
- `compose`, `drafts`, `send`, `reply` – composer lifecycle, local autosave and IMAP Drafts sync, the send pipeline, reply/forward drafting
- `reader`, `reactions` – reader pane and windows, bodies, images, unsubscribe, raw source; reaction chips and sending (`ReactionMsg`)
- `list`, `list_actions`, `delete` – list population and selection; move/copy/archive/spam/flags; delete, expunge and undo toasts
- `search`, `views`, `extension_views` – search, virtual views, and the list views an extension registers
- `folders`, `folder_ops`, `rules` – folder pane and tree; folder create/rename/delete/empty; rules dialog
- `status`, `chrome`, `window_actions`, `notify`, `calendar` – status bar and activity log; preferences/theme/palette/layout; gio actions and drag-and-drop; notification follow-ups; meeting-invite mock
- `sync_events/` – `handle_sync_event`, split into `list`, `reader`, `accounts` and `send` event groups

### `alcedo-sync::worker` (per-account IMAP worker)

`worker/mod.rs` holds `WorkerCommand`, `WorkerHandle`, `spawn_account_worker`, the worker state types (`WorkerImapState`, `ServerRulesSession`, …), the IMAP timeout helpers and `handle_worker_command`, which dispatches each command to a submodule:

- `session`, `idle`, `queue`, `auth` – account loop, SMTP task and connect; Inbox IDLE and poll waits; command ordering/coalescing/retry; IMAP/SMTP auth and OAuth tokens
- `mailbox_sync`, `watched`, `backfill` – folder list and mailbox sync; watched-folder STATUS polling, paging and body prefetch; header backfills
- `bodies`, `reactions`, `pgp` – opening messages, attachments and `BodyReady`; reaction persistence; incoming/outgoing OpenPGP
- `flags`, `flag_copies`, `moves`, `delete`, `folders` – flag changes; mirroring flags onto a Gmail message's copies in other labels; move/copy and UID resolution; delete/expunge/reconcile; folder operations
- `rules`, `search_import` – client-side rules and the server-rules backend hand-off (`server_rules::ServerRulesBackend`); cross-folder IMAP search import for extensions
- `drafts`, `send`, `sent_copy` – IMAP Drafts; SMTP send; Sent copies, Message-ID dedupe and sent attachments

### `alcedo-store::handle` (store request plumbing)

`handle/mod.rs` holds `StoreHandle`, `open_xdg`/`open_path`, the writer and reader thread spawners and the `send_read`/`send_write` helpers. Each request type lives in three places, all grouped by table in the same order (`// --- <table> ---` sections):

- `requests` – the `ReadRequest`/`WriteRequest` enums and their `kind()` labels
- `dispatch` – `dispatch_read`/`dispatch_write`, which call the table modules in `alcedo-store/src/`
- `accounts`, `folders`, `messages`, `attachments`, `search`, `remote_images`, `contacts`, `rules`, `queued_sends`, `extension`, `pgp`, `identities`, `signatures`, `snippets` – one `impl StoreHandle` block per table with that table's async methods

Adding a request means adding a variant, a `kind()` arm, a dispatch arm and a method, each under that table's section or file.

### `alcedo-ui::message_list` (message list view)

`message_list/mod.rs` holds `MessageRow`, `MessageListView`, list construction (`new_list_view`), selection and refresh bookkeeping, and population. Children (each `use super::*;`, with their items `pub(super)`):

- `columns` – column order, visibility, widths, expand column, saved sort and header chrome. The persistence wiring is `#[cfg(not(test))]` because the test build skips list setup
- `column_picker` – the show/hide and reorder popover
- `sort` – row comparators and sort-key change detection
- `cells` – the `RelmColumn` cell factories and per-row visuals
- `drag` – drag payloads and the handle-cell drag source
- `pane` – selection bar, new-mail chip, empty state, view options and `build_messages_pane`

Remaining debt:

1. `mail/mod.rs` still carries the ~700-line `init` (it must stay inside the `#[relm4::component]` impl); child components would shrink it further.
2. `handle/requests.rs` and `handle/dispatch.rs` (≈1k lines each) are still one flat enum and one match per lane. Nesting a per-table enum (`WriteRequest::Messages(MessagesWrite)`) would let each table own its variants and dispatch, but it changes every call site, so only do it if the flat layout becomes a problem.
3. `message_list/mod.rs` (≈2.5k lines, about 1.1k of which are tests) and `message_list/cells.rs` (≈1.4k lines) are the largest UI files left.

## Mail providers

Provider differences live behind two interfaces. `alcedo_core::MailProvider` (`mail_provider/`) holds pure server settings and protocol rules, and `alcedo_oauth::OAuthFlow` holds browser sign-in and token refresh. `OAuthProvider::profile` and `oauth_flow` are the only places that choose an implementation, so shared code asks about behaviour and does not check the vendor.

## Extension points

The `alcedo` crate is also a library: `alcedo::run(Extensions)` starts the app, and the `alcedo` binary calls it
with `Extensions::default()`. Another binary can depend on the public crates and register extensions. Every hook
has a do-nothing default, so the app runs unchanged with none.

- **UI** (`alcedo-ui::extension::UiExtension`, registered on the GTK thread): composer toolbar tools, Composing
  groups and whole preference pages, help sections and help-window header widgets, mail-window views
  (`MailView::Extension`, filled by `EnvelopeListKind::Extension` lists), message and address actions, and
  extension events. `MailContext` lets hooks send commands, open their views and show toasts.
- **Desktop** (Tauri app, `desktop/src-tauri/app`): `alcedo_desktop_app::run_with(context, DesktopExtensions)` starts
  the app from a thin binary that owns its conf, capabilities and web build. `DesktopExtensions` carries an
  extension's three Rust sides: `ExtensionRules` (`alcedo_app::extension_rules`, pure screen decisions: sidebar
  lists, menu actions, Preferences pages, header toggle), `HostExtension` (I/O on the app side, through a
  `HostContext`) and `SyncExtension` (the engine side, as above). Its web side is a `WebExtension` passed to
  `bootstrap` (`desktop/src/extension`, the SDK: `host.send`, `subscribe`, `toast`, `openView`, and the optional
  `onRefused` and `openHelp`). `onRefused` hears that a request this extension's pages sent was refused, with one of
  two reasons and nothing about which request: `too_large` (over the size cap) or `unreadable` (its Rust rules turned
  it down). `openHelp(section)` opens Help at a bundled topic (`overview`, `layout`, `accounts`, `folders`, `search`,
  `reading`, `conversations`, `compose`, `identities`, `snippets`, `openpgp`, `rules`, `contacts`, `privacy`,
  `notifications`, `appearance`, `keyboard`, `shortcuts`) or at a section an extension added to the guide (an id of 1
  to 64 lower-case ASCII letters, digits, `-` or `_`); any other text opens nothing. On the Rust side,
  `HostContext::pick_file(FilePick, done)` asks the person for one file with the system's open dialog: `FilePick`
  holds a title, a filter name and 1 to 8 file extensions, and `done` hears a `PickAnswer`: `Chosen(path)`,
  `Cancelled`, or `Busy` when an extension's dialog is already open. The path stays on the host side. Payloads are JSON,
  capped at 64 KB; an unknown extension name is refused. Nothing reaches the page unless the rules forward it.
  Extension code is trusted: it is built into the binary and its web code is bundled at build time, never loaded at
  run time, and it adds no command, capability or CSP entry. `desktop/test-extension` is the public proof: the
  "echo" extension on a separate test binary (`alcedo-desktop-test-ext`, never bundled), driven by `e2e/extension.mjs`.
- **Commands and events** (`alcedo-core::ExtensionMessage`): `UiCommand::Extension` and `SyncEvent::Extension`
  carry a JSON payload addressed to one extension by name.
- **Sync** (`alcedo-sync::extension`): `SyncExtension` handles that extension's commands with a `SyncContext`
  (store, events, a cross-folder IMAP search import, a send that reports its result). `ServerRulesBackend` lets rules run on the server; without
  one, every rule runs client-side. Its `can_publish` says which rules a publish really sends; only those are
  marked `RuleExecution::Server` and skipped by the client-side pass.
- **Store** (`alcedo-store`): an extension keeps its own tables, created with
  `schema::apply_extension_migrations`, and reads or writes them on the store's threads with
  `StoreHandle::extension_read` / `extension_write`.
- **Text** (`alcedo-i18n`): an extension names its own gettext domain in a crate-root `I18N_DOMAIN`, calls
  `alcedo_i18n::init(domain)` before `alcedo::run`, and runs `scripts/i18n.py` with its own `Project`.
- **Shared helpers:** extensions reuse `alcedo_core::redact_url_userinfo`, `alcedo_widgets::css_color`,
  `alcedo_widgets::unparent_popover_on_destroy`, `alcedo_imap::{connect_tcp, upgrade_to_tls}`,
  `alcedo_oauth::http_client`, `alcedo_ui::{toast, local_time, calendar_clock, calendar_day_select}`,
  `alcedo_ui::help::{help_button, attach_group_help, guide_text}`, `alcedo_ui::test_support` (behind the
  `test-support` feature), `scripts/lib/deb-common.sh`, `scripts/i18n.py` and `scripts/flatpak-cargo-sources.py`
  instead of keeping their own copies.

### Supported extension surface

Most modules are `pub` only because the app is split into crates, so `pub` alone does not make something part of
the extension API. **Stable** items keep their meaning and signatures across 1.x releases: additions come as new
items or as trait methods with a default, and a removal or breaking change is called out in the release notes.
**Incidental** items may change in any release; an extension that uses one pins the exact tag, and the need is a
reason to add a stable hook instead.

| Area | Stable | Incidental |
|---|---|---|
| Start-up | `alcedo::{run, Extensions}` | everything else in `alcedo` |
| UI | `alcedo_ui::extension` (`UiExtension`, `MailContext`, `AppContext`, help and view types); the shared helpers above | `add_account::{launch_auth_url, oauth_provider_config}`, `reader::open_attachment_file`, `composer::{build_composer_page, ComposerHooks, ComposerWidgets}`, `compose_html`, `menu` (`build_primary_menu_button`, action names), `settings` (`wire_paned_persist`, `reader_font_size`), `activity_log`, `notifications`, `recipient_row`, and every other module |
| Desktop | `alcedo_desktop_app::{run_with, DesktopExtensions, HostExtension, HostContext, FilePick, BadFilePick, PickAnswer, PickAnswerDone}`, `alcedo_app::extension_rules::ExtensionRules` (with `ExtOutcome`, `ExtActionSpec`, `ExtensionPageSpec`, `ExtensionGroupSpec`, `ViewLeave`, `SearchSaveContext`, `SelectedMessage`, `SentFacts`, `UndoToast`, `DateTimeQuestion`, `DateTimePreset`, `DateTimeChip`, `DateTimeSummary`, `DateTimeAnswer`, `ComposerSend`, `ComposerToolSpec`, `ComposerFacts`, `ComposerBodyChange`, `SpaceSpec`, `ExtDocument`, `InviteFacts`, `InviteFile`, `InviteFileRef`, `ExtensionPageTarget`, `ExtToastButton`, `ExtActivity`, `ExtActivityKind`), `alcedo_app::extension_views::MailViewSpec`, `alcedo_app::help_sections::HelpSectionSpec`, the three contract variants (`Intent::Extension`, `PatchKind::Extension`, `Effect::Extension`), the web `bootstrap` and the SDK in `desktop/src/extension` (`ExtensionHost`, `ExtensionRefusalReason`, `PreferencesPageProps`, and `WebExtension` with its slots `preferencesPages`, `preferencesGroups`, `overlays`, `readerBars`, `composerTools`, `spaces`, `spaceArt` and `onPatch`; the `ExtensionFrame` component) | the rest of `alcedo_desktop_app`, and every other file in `desktop/src` |
| Messages | `alcedo_core::ExtensionMessage`, `UiCommand::Extension`, `SyncEvent::Extension`, and the domain types they carry | |
| Sync | `alcedo_sync::extension`, `alcedo_sync::server_rules`, `alcedo_sync::oauth_token_cache` | `alcedo_sync::pgp` and the worker |
| Store | `StoreHandle` and its typed methods, `extension_read` / `extension_write`, `schema::apply_extension_migrations`; `schema::{open_connection, migrate}` for tests that need the app's schema | the per-table functions on a `Connection` (`messages`, `search`, `accounts`, `folders`, ...), `schema::{apply_pragmas, migrate_to_version}`, and table layouts |
| Protocols | `alcedo_imap::{connect_tcp, upgrade_to_tls}`, `alcedo_oauth::http_client` | other `alcedo_imap` and `alcedo_oauth` items (for example `imap_quoted_astring`) |
| Text | `alcedo_i18n`, `alcedo_ui::local_time`, `scripts/i18n.py` (`Project`, `main`) | |

The per-table store functions are the most likely to break an extension, because they follow the app's schema:
an extension that calls them inside `extension_read` / `extension_write` must be rebuilt and retested against
every new tag.

The desktop hooks in `ExtensionRules` cover:

- **Views and lists:** views (opened, left, header toggle), sidebar sections and reordering, row and search-save
  menus, and in an extension's own view Delete (`delete_in_view`) and a double click (`activate_in_view`). A view with
  `handles_delete` has no Delete Permanently.
- **Messages:** message actions, with `message_action_enabled` and `run_message_action_with` (it gets the same
  `SelectedMessage` facts as the enabled check; `run_message_action` is the older form, which gets ids only), address
  actions, changed mail and contacts, the message in the main reader, approving a contact on reply, and holding back
  a notification.
- **Sending:** the sent toast's button (`sent_toast_action`, `run_sent_toast_action`; `SentFacts` has the account, the
  Message-ID and the thread of the message a reply or forward answers, `None` for a new message), toasts with Undo
  (`ExtOutcome.undo_toast`, `undo`), toasts with a button of the extension's own words (`ExtOutcome.toast_button`,
  `toast_button_pressed`: the label is cut to 32 bytes, shown as text, and the payload goes back to the same
  extension only), and date and time questions (`ExtOutcome.ask_date_time`, `answered`). The
  composer's Send menu offers other ways to send (`send_menu`, `run_send_action`). A message is handed over with
  `ExtOutcome.send_composer`: the app runs Send's checks and questions first, then calls `send_with_draft`, or
  `send_cancelled` when a check or an answer stops it.
- **Composer:** composer tools, which are buttons in every composer (`composer_tools`, `run_composer_tool`, which
  gets `ComposerFacts` with the body as the app holds it). A tool changes the body only through
  `ExtOutcome.set_composer_body`; an HTML body is made safe first, as one from the HTML source view is.
- **Host side and help:** `HostContext::tell_rules` hands a payload from the host side to the same extension's
  `ExtensionRules::host_replied`; `HostContext::help_guide_text` returns the plain text of the guide the app serves.
  Main-menu items after "Help" come from `help_actions` and `run_help_action`.
- **Preferences:** pages and groups. A group names the built-in tab it goes under (`ExtensionGroupSpec.tab`:
  General or Composing). `ExtOutcome.open_preferences` opens Preferences on a built-in tab, and
  `ExtOutcome.open_extension_page` (`ExtensionPageTarget`) at one of the extension's own pages, with an opaque
  `focus` (at most 256 bytes) that the page's component gets as `PreferencesPageProps.focus` with a number that grows
  per opening; the focus goes when the person changes tab.
- **The person and the system:** `own_addresses_changed` gets every account's address and every From address,
  lower-cased, sorted, each once; `network_changed` gets whether the system has a network (the status bar's state; not
  known yet counts as online). Each is told once after start-up and again only on a change.
- **Invitations:** "Add to Calendar" on an invite banner, and Accept or Tentative (as GNOME), first offer the meeting
  to each extension in order (`add_invite_to_calendar` with `InviteFacts`: the message, its events, their iCalendar
  text up to 1 MiB, and the file, `None` on a reply). The first `Some` takes it; otherwise the file opens in the
  system's calendar app as before, and a larger file is never offered. `ExtOutcome.open_invite_file`
  (`InviteFileRef`) opens the invitation file of a message still in a reader later, through the same Open path.
- **Spaces:** a space is a whole-window area beside Mail and Contacts (`ExtensionRules::spaces`, `SpaceSpec`). The
  app gives it a rail button after Contacts (with the picture in `WebExtension.spaceArt`, or else the line icon the
  `SpaceSpec` names) and an entry in the command palette, and mounts the web component
  registered under its id in `WebExtension.spaces` in place of the mail while it is shown. `space_shown` and
  `space_left` tell the rules, and `ExtOutcome.show_space` lets them show their own space. Patches are not replayed,
  so the component asks its Rust side for its state when it mounts.
- **Documents:** `ExtOutcome.documents` hands the app an HTML document (`ExtDocument`: an id of `A-Z a-z 0-9 _ -`,
  up to 64 characters, and at most 256 KiB of HTML; the app keeps the latest 16 of each extension). The page shows
  it with the SDK's `ExtensionFrame` in a frame with the mail frame's sandbox (no script, no same-origin rights),
  served from `/ext/<extension>/<id>?k=…` on the mail origin under a policy that loads nothing and runs nothing
  (`default-src 'none'`, no pictures or fonts). The address changes with the document's bytes. The app puts
  `<base target="_blank">` first, so a link asks for a new window and leaves only through the app's link rules (web
  and mail links). The app does not sanitise the markup, and it does not check what a link's text says against its
  address: an extension that shows untrusted text must sanitise it and vet every link itself. The webview does not say
  which frame a click came from, so while a space is on screen (the mail is hidden) a click is taken as a document
  link: it skips the "link text names another address" question and never reads the open mail's links.
  An extension's name must follow the same pattern as an id for it to have documents.
- **Outcomes:** `ExtOutcome` also carries toasts, notifications (`notify`), rows for the Activity Log
  (`activity`: `ExtActivity` rows, each text redacted of address user names and then cut, at most 32 rows per
  outcome; `repeat_key` keeps a repeat of the last row for the same account from being written again), a draft to
  open (`open_draft`), and payloads to the extension's engine, web and host sides. The web slots are `preferencesPages`, `preferencesGroups`,
  `overlays`, `readerBars`, `composerTools` (with `ComposerToolHost`, whose `runComposerTool` sends the composer's
  body first) and `onPatch`.

Two extensions may not share a name, and a name may not hold `:`; the desktop app stops at start-up otherwise. A list
the extension sends keeps its shape (flat or grouped) in either list mode, and a notification's click that waits for
such a list takes it as the list it waited for. `alcedo_sync::extension` lets an extension ask an account's
server for a search (refused while the account is offline) and send a draft and await the result
(`SyncContext::send_draft`, `SendOutcome`). The incidental UI items above are candidates for stable hooks: OAuth sign-in for non-mail
accounts (`launch_auth_url`, `oauth_provider_config`) belongs in `alcedo-oauth`, and opening an attachment, the
activity log and desktop notifications fit on `AppContext` / `MailContext`.

## v1 non-goals

Yahoo OAuth, SQLCipher, connection pools, embedded OAuth WebView, Windows/macOS, vendor telemetry.
