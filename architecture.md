# Alcedo architecture (locked decisions)

## Product

- **App ID:** `email.alcedo.Desktop`
- **Binary:** `alcedo-desktop`
- **Target:** Linux, as `.deb`, `.rpm` and AppImage. The code also builds for Windows and macOS, which are not released.
- **Edition / MSRV:** Rust 2024, rustc 1.93

## Stack

- **App:** Tauri 2 (Rust host, system web view: WebKitGTK 4.1 on Linux)
- **UI:** React and TypeScript, built with Vite (`desktop/src`)
- **Mail HTML:** sanitized, then shown in a sandboxed frame with no script, served from the app's own `alcedo-mail` scheme
- **Async:** Tokio multi-thread runtime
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
alcedo-core   → i18n                       # domain types, MailProvider profiles, reply planning, routing, private_fs, byte_lru
alcedo-i18n   → (none)                     # translated text through gettext
alcedo-tls    → rustls + rustls-native-certs + webpki-roots
alcedo-store  → core (rusqlite, bundled SQLite)
alcedo-html   → core (ammonia sanitizer, tracker detection)
alcedo-oauth  → core, i18n + oo7 (Linux only) + oauth2 + reqwest
alcedo-imap   → core, html, tls
alcedo-smtp   → core, tls (lettre)
alcedo-pgp    → core, pgp-api + sequoia-openpgp + sequoia-autocrypt (Nettle on Linux, CNG on Windows, vendored OpenSSL on macOS only)
alcedo-pgp-api / -pgp-ffi / -pgp-shared    # the PGP contract, the replaceable shared library and its loader
alcedo-sync   → core, store, imap, smtp, oauth, html, pgp
alcedo-app    → core, html, i18n, store    # screen rules and mock engine; no toolkit, no Tauri

desktop/src-tauri (its own workspace)
alcedo-desktop-app → app, sync and the crates above + native-desktop, native-secrets, tray-features
alcedo-desktop     → alcedo-desktop-app (the thin binary)
desktop/src        → the web front end; talks to Rust only through `desktop/src/ipc`
```

OpenPGP: private keys and passphrases in **oo7** only; public keys and `pgp_sign_outgoing` in SQLite (`pgp_keys`, migration 015). Crypto runs on Tokio `spawn_blocking` in `alcedo-sync`, never on the app's main thread.

## Threading

- Main thread: Tauri and the web view (the GTK main loop on Linux). Nothing blocks it.
- Bridge: one Tokio task owns the screen state (`AppState` in `alcedo-app`). Commands from the web page, engine events and system events reach it on channels, one at a time, so it needs no lock.
- Tokio: per-account command IMAP worker, optional Inbox IDLE session, serial SMTP task
- Store: writer std::thread (migrations, writes) and one reader std::thread (autocommit reads, query_only).

## Local data and privacy

- Data dirs are created `0700`; the database (and its WAL/SHM), stored attachments and compose autosaves are `0600` (`alcedo_core::private_fs`). Older stores are tightened on open.
- Compose autosave: one JSON file per open composer under `<data>/alcedo/compose-drafts/`, written by a writer thread of its own. Attachment bytes are not autosaved (only their names, so the user can re-attach after a crash). All drafts from a previous session are offered back on start.
- "Open attachment" copies go to `$XDG_RUNTIME_DIR/email.alcedo.Desktop/opened-attachments` (tmpfs) and are wiped at startup by the primary instance.
- In-memory reader caches (text bodies, HTML bodies, attachment/inline bytes) are size-bounded LRUs; an evicted body is reloaded from the store when the message is opened.
- Outbound tracking pixels and read-receipt requests are off by default and disclosed in the composer when on.
- `ALCEDO_MOCK=1` runs on fixture data and never opens the real store.

## Code layout and known debt

The workspace is split by layer. New logic should land in small, testable modules (for example `alcedo-core::reply_planner`, `routing`, `subject`, `message_id`) and be called from the screen rules and sync layers rather than added to them.

Screen rules live in `alcedo-app`: `state/` holds what is on screen and what each action does to it, `contract/` the data that crosses to the web page. The web page (`desktop/src/components`) only draws that data and sends intents back.

### `alcedo-sync::worker` (per-account IMAP worker)

`worker/mod.rs` holds `WorkerCommand`, `WorkerHandle`, `spawn_account_worker`, the worker state types (`WorkerImapState`, `ServerRulesSession`, …), the IMAP timeout helpers and `handle_worker_command`, which dispatches each command to a submodule:

- `session`, `idle`, `queue`, `auth` – account loop, SMTP task and connect; Inbox IDLE and poll waits; command ordering/coalescing/retry; IMAP/SMTP auth and OAuth tokens
- `mailbox_sync`, `watched`, `backfill` – folder list and mailbox sync; watched-folder STATUS polling, paging and body prefetch; header backfills
- `bodies`, `reactions`, `pgp` – opening messages, attachments and `BodyReady`; reaction persistence; incoming/outgoing OpenPGP
- `flags`, `flag_copies`, `moves`, `delete`, `folders` – flag changes; mirroring flags onto a Gmail message's copies in other labels; move/copy and UID resolution; delete/expunge/reconcile; folder operations. Every move to Trash stores `\Seen` on the source first (`flags::mark_read_for_trash`) unless the `mark_trash_read` setting is off (given to `SyncRuntime::start`, changed with `UiCommand::SetMarkTrashRead`); the app's Undo makes that mail unread again. Mail that reached Trash without the app (another device, a server rule) is marked when Trash syncs, from the last UIDNEXT up (`flags::mark_trash_arrivals_read`)
- `rules`, `search_import` – client-side rules and the server-rules backend hand-off (`server_rules::ServerRulesBackend`); cross-folder IMAP search import for extensions
- `drafts`, `send`, `sent_copy` – IMAP Drafts; SMTP send; Sent copies, Message-ID dedupe and sent attachments

### `alcedo-store::handle` (store request plumbing)

`handle/mod.rs` holds `StoreHandle`, `open_xdg`/`open_path`, the writer and reader thread spawners and the `send_read`/`send_write` helpers. Each request type lives in three places, all grouped by table in the same order (`// --- <table> ---` sections):

- `requests` – the `ReadRequest`/`WriteRequest` enums and their `kind()` labels
- `dispatch` – `dispatch_read`/`dispatch_write`, which call the table modules in `alcedo-store/src/`
- `accounts`, `folders`, `messages`, `attachments`, `search`, `remote_images`, `contacts`, `rules`, `queued_sends`, `extension`, `pgp`, `identities`, `signatures`, `snippets` – one `impl StoreHandle` block per table with that table's async methods

Adding a request means adding a variant, a `kind()` arm, a dispatch arm and a method, each under that table's section or file.

### Function size

A function may have 60 lines of code; tests are exempt. `clippy.toml` sets it for Rust and `desktop/eslint.rules.js` for the web page. `cargo clippy --workspace` (again with `--manifest-path desktop/src-tauri/Cargo.toml`) and `npm run check` in `desktop` fail on a longer one.

Functions that were longer when the limit came carry an exemption: `#[expect(clippy::too_many_lines)]` or `eslint-disable-next-line max-lines-per-function`. Those marks are the list of what is left to split. The linters report a mark that is no longer needed, but not an exempt function that grows, so add no new job to one. Give a new function a mark only if it does one thing, such as a flat `match`.

Remaining debt:

1. `handle/requests.rs` and `handle/dispatch.rs` (≈1k lines each) are still one flat enum and one match per lane. Nesting a per-table enum (`WriteRequest::Messages(MessagesWrite)`) would let each table own its variants and dispatch, but it changes every call site, so only do it if the flat layout becomes a problem.

## Mail providers

Provider differences live behind two interfaces. `alcedo_core::MailProvider` (`mail_provider/`) holds pure server settings and protocol rules, and `alcedo_oauth::OAuthFlow` holds browser sign-in and token refresh. `OAuthProvider::profile` and `oauth_flow` are the only places that choose an implementation, so shared code asks about behaviour and does not check the vendor.

## Extension points

Another binary can depend on the public crates and register extensions. Every hook has a do-nothing default, so the
app runs unchanged with none.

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
  `alcedo_i18n::init(domain)` before `alcedo_desktop_app::run_with`, and runs `scripts/i18n.py` with its own `Project`.
- **Shared helpers:** extensions reuse `alcedo_core::redact_url_userinfo`, `alcedo_imap::{connect_tcp,
  upgrade_to_tls}`, `alcedo_oauth::http_client` and `scripts/i18n.py` instead of keeping their own copies.

### Supported extension surface

Most modules are `pub` only because the app is split into crates, so `pub` alone does not make something part of
the extension API. **Stable** items keep their meaning and signatures across 1.x releases: additions come as new
items or as trait methods with a default, and a removal or breaking change is called out in the release notes.
**Incidental** items may change in any release; an extension that uses one pins the exact tag, and the need is a
reason to add a stable hook instead.

| Area | Stable | Incidental |
|---|---|---|
| Desktop | `alcedo_desktop_app::{run_with, DesktopExtensions, HostExtension, HostContext, FilePick, BadFilePick, PickAnswer, PickAnswerDone}`, `alcedo_app::extension_rules::ExtensionRules` (with `ExtOutcome`, `ExtActionSpec`, `ExtensionPageSpec`, `ExtensionGroupSpec`, `ViewLeave`, `SearchSaveContext`, `SelectedMessage`, `SentFacts`, `UndoToast`, `DateTimeQuestion`, `DateTimePreset`, `DateTimeChip`, `DateTimeSummary`, `DateTimeAnswer`, `ComposerSend`, `ComposerToolSpec`, `ComposerFacts`, `ComposerBodyChange`, `SpaceSpec`, `ExtDocument`, `InviteFacts`, `InviteFile`, `InviteFileRef`, `ExtensionPageTarget`, `ExtToastButton`, `ExtActivity`, `ExtActivityKind`), `alcedo_app::extension_views::MailViewSpec`, `alcedo_app::help_sections::HelpSectionSpec`, the three contract variants (`Intent::Extension`, `PatchKind::Extension`, `Effect::Extension`), the web `bootstrap` and the SDK in `desktop/src/extension` (`ExtensionHost`, `ExtensionRefusalReason`, `PreferencesPageProps`, and `WebExtension` with its slots `preferencesPages`, `preferencesGroups`, `overlays`, `readerBars`, `composerTools`, `spaces`, `spaceArt` and `onPatch`; the `ExtensionFrame` component) | the rest of `alcedo_desktop_app`, and every other file in `desktop/src` |
| Messages | `alcedo_core::ExtensionMessage`, `UiCommand::Extension`, `SyncEvent::Extension`, and the domain types they carry | |
| Sync | `alcedo_sync::extension`, `alcedo_sync::server_rules`, `alcedo_sync::oauth_token_cache` | `alcedo_sync::pgp` and the worker |
| Store | `StoreHandle` and its typed methods, `extension_read` / `extension_write`, `schema::apply_extension_migrations`; `schema::{open_connection, migrate}` for tests that need the app's schema | the per-table functions on a `Connection` (`messages`, `search`, `accounts`, `folders`, ...), `schema::{apply_pragmas, migrate_to_version}`, and table layouts |
| Protocols | `alcedo_imap::{connect_tcp, upgrade_to_tls}`, `alcedo_oauth::http_client` | other `alcedo_imap` and `alcedo_oauth` items (for example `imap_quoted_astring`) |
| Text | `alcedo_i18n`, `scripts/i18n.py` (`Project`, `main`) | |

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
- **Invitations:** "Add to Calendar" on an invite banner, and Accept or Tentative, first offer the meeting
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
(`SyncContext::send_draft`, `SendOutcome`).

## v1 non-goals

Yahoo OAuth, SQLCipher, connection pools, embedded OAuth WebView, Windows/macOS releases, vendor telemetry.
