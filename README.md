# Alcedo

Alcedo is a free, open-source IMAP/SMTP email client for Linux. The mail engine is written in Rust, and the
desktop app (**Alcedo Desktop**) is built with [Tauri](https://tauri.app): a Rust program that shows its screens
in the system's web view.

Website: [alcedo.email](https://alcedo.email). Alcedo is free software under the GPL-3.0-or-later. Alcedo Pro is a
paid edition with extra features, sold on the website; its source is not in this repository.

**Download:** `.deb`, `.rpm` and AppImage files are on the
[releases page](https://github.com/Windward-Logic/Alcedo/releases). See [Install (Linux)](#install-linux).

![Alcedo showing a unified inbox with the folder pane, message list and reader](data/screenshots/01-mail.png)

More screenshots: [reader](data/screenshots/02-reader.png), [compose](data/screenshots/03-compose.png),
[contacts](data/screenshots/05-contacts.png). All of them show made-up demo data.

## Features

- **IMAP and SMTP** accounts over TLS (rustls), with a unified inbox across accounts and several From identities
- **Gmail, Yahoo and generic IMAP** accounts with app passwords
- **OAuth2 sign-in for Google and Microsoft** in your browser (PKCE, loopback redirect); see
  [Microsoft sign-in](#microsoft-sign-in) and [OAuth](#oauth-advanced-optional)
- **Secrets in the system keyring** (via `oo7`), never in the SQLite database
- **Privacy defaults:** HTML mail is sanitized and shown in a sandboxed frame, and remote images and
  tracking pixels are blocked until you opt in
- **OpenPGP** signing and encryption built on Sequoia, with Autocrypt
- **Composer** with plain text, HTML (formatting toolbar) and Markdown editing, spell check, signatures, snippets
  and drafts synced over IMAP
- **Search** with `from:`, `has:attachment` and `larger:` style operators, a command palette, and client-side rules
- **Meeting invitations:** ICS invites with Accept, Tentative and Decline, plus a contacts view
- **Desktop integration:** tray icon, notifications, `mailto:` links, light and dark styles, and French, Spanish,
  German and Italian translations
- **Extensible:** another binary can run the desktop app with its own extensions
  (see [`architecture.md`](architecture.md))

Synced calendars (CalDAV, Google, Microsoft), server-side rules with Sieve, and AI-assisted rewriting with your own
API key are part of [Alcedo Pro](https://alcedo.email), whose source is not in this repository.

## Install (Linux)

Download one file from the [releases page](https://github.com/Windward-Logic/Alcedo/releases):

```bash
sudo apt install ./<file>.deb     # systems that use .deb packages
sudo dnf install ./<file>.rpm     # systems that use .rpm packages
chmod +x <file>.AppImage && ./<file>.AppImage
```

The app has no automatic updates. To update, download the new file and install it over the old one. Your mail,
accounts and settings stay.

## Build

You need the Rust toolchain named in [`rust-toolchain.toml`](rust-toolchain.toml) (`rustup` picks it up), Node 22
and these packages (Ubuntu and Debian names):

```bash
sudo apt install -y build-essential clang libclang-dev pkg-config cmake nasm nettle-dev \
  libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev libssl-dev libxdo-dev \
  desktop-file-utils squashfs-tools
```

For spell checking, install a dictionary for your language (for example `hunspell-en-us`).

```bash
scripts/run-desktop.sh --demo   # build and run on demo accounts, no network
scripts/run-desktop.sh          # build and run on your own accounts and mail store

cargo test --workspace                                    # the mail engine
cargo test --manifest-path desktop/src-tauri/Cargo.toml   # the desktop app
(cd desktop && npm ci && npm run check)                   # the web front end
```

If `nettle-sys` fails with `stddef.h` not found during a manual `cargo build`, set the GCC include path
(`scripts/run-desktop.sh` does this itself):

```bash
export C_INCLUDE_PATH="$(gcc -print-file-name=include)"
```

[`desktop/RELEASING.md`](desktop/RELEASING.md) covers building the release packages.

## Translations

Alcedo's interface is translated into French, Spanish, German and Italian. There are two sets of text (gettext
"domains"): `alcedo` for text written in Rust (`po/<lang>.po`) and `alcedo-desktop` for text in the web front end
(`po/alcedo-desktop/`). The translations were drafted from the English text and are waiting for review by native
speakers; see `po/GLOSSARY.md` for register and fixed terms. The language comes from the desktop locale.

| Path | Role |
|---|---|
| `crates/alcedo-i18n` | `tr!`, `trs!`, `trc!`, `trf!`, `ntr!`, `n_!`/`trm!` over gettext; each crate names its domain in `I18N_DOMAIN` |
| `desktop/src/i18n` | `t()` and `tm()` for the web front end, and its compiled catalogues |
| `scripts/i18n.py` | `extract`, `update`, `compile`, `compile-json`, `check`; standard library only, no `xgettext` or `msgfmt` needed |
| `po/` | the `.pot` and `.po` files, and `GLOSSARY.md` |

Wrap every user-visible string in a macro, write whole sentences with named `{placeholders}` (never join
translated pieces), use `ntr!` for counts, and never compare, match or store translated text: keep an English key or
an enum and translate where the text is shown. Help guides, logs, protocol errors and text that goes into sent mail
(quote headers, `Fwd:`) stay English.

```bash
python3 scripts/i18n.py update    # refresh po/alcedo.pot and po/*.po; translate what is new
python3 scripts/i18n.py check     # fails on untranslated, fuzzy, mismatched-placeholder or bad date-pattern entries
python3 scripts/i18n.py --domain alcedo-desktop update
python3 scripts/i18n.py --domain alcedo-desktop check
python3 scripts/i18n.py compile   # writes target/locale/<lang>/LC_MESSAGES/alcedo.mo
LANGUAGE=de ALCEDO_LOCALEDIR=$PWD/target/locale scripts/run-desktop.sh --demo
python3 -m unittest discover -s scripts/tests
```

Another repository that builds on `alcedo-i18n` can run the same tool on its own text without copying it: load
`scripts/i18n.py` with `importlib` and call `main(sys.argv, Project.for_repository(root, domain, sources, name,
licence))`. Each domain compiles to its own `<domain>.mo`, so several can share one catalogue folder and one
`ALCEDO_LOCALEDIR`.

The release workflow runs `check`, so a release with an untranslated string fails. `ALCEDO_LOCALEDIR` points a run
at another catalogue folder; packaging sets the installed location at build time with the separate
`ALCEDO_INSTALL_LOCALEDIR` (default `/usr/share/locale`).

## OpenPGP library

By default Alcedo links its OpenPGP code (Sequoia with Nettle) into the binary.

The desktop app's library (`alcedo-desktop-app`) has two features for this, `pgp-static` (its default) and `pgp-shared`. A `pgp-shared` build loads `libalcedo_pgp_ffi.so` at run time instead. The library is searched for in this order, always by its full path, never by name alone:

1. The file named by the `ALCEDO_PGP_LIB` environment variable. If it is set, nothing else is tried.
2. On Linux, `../lib/<executable name>/libalcedo_pgp_ffi.so.1`, relative to the executable (for example `/usr/lib/alcedo-desktop/` for `/usr/bin/alcedo-desktop`). An app's own folder comes first, so each installed app loads its own copy.
3. On Linux, `../lib/alcedo/libalcedo_pgp_ffi.so.1`, relative to the executable.
4. Next to the executable: `libalcedo_pgp_ffi.so` on Linux, `alcedo_pgp_ffi.dll` on Windows, `libalcedo_pgp_ffi.dylib` on macOS.
5. For `cargo test` binaries only, the same file one directory above the binary.

To rebuild the library from this source:

```bash
cargo build -p alcedo-pgp-ffi --release
```

The free app has OpenPGP built in, so this applies to a `pgp-shared` build and to products that ship the library, such as Alcedo Pro. To use the rebuilt library with one, set `ALCEDO_PGP_LIB=/path/to/target/release/libalcedo_pgp_ffi.so`, or replace the installed `libalcedo_pgp_ffi.so.1` with it.

To compile a modified Sequoia into it, add `--config 'patch.crates-io.sequoia-openpgp.path="/path/to/sequoia-openpgp"'`. Set `ALCEDO_PGP_BUILD_ID` while building to bake in an identifier that the client can report.

The interface between the client and the library is versioned. The library exports `alcedo_pgp_ffi_abi_version`, and the client refuses to use a library that reports a different version.

`scripts/pgp-relink-test.sh` rebuilds the library and runs the same, unmodified client test binary against it.

## Demo mode

Run the app with made-up mail and no network:

```bash
scripts/run-desktop.sh --demo
```

The demo accounts (Alice Gmail, Bob Outlook, Carol Yahoo) hold short plain-text emails plus a few HTML messages with a text alternative: a newsletter, an order receipt, a product announcement with an inline `cid:` image, a reservation confirmation and a personal email. They live in `crates/alcedo-app/src/mock/` and load nothing remote.

## Dragging messages

Drag the list handle onto a folder to **move**. Hold **Ctrl** from the start of the drag to **copy** (`UID COPY`). Hold the message over a closed folder or account for a moment to open it.

Some IMAP servers treat `COPY` as a move (the message leaves the source folder). Gmail copies as expected. Alcedo does not fake a copy with `APPEND`.

## Gmail and other mail accounts

Gmail works with an app password and needs no configuration file:

1. Turn on 2-Step Verification for your Google account.
2. Create an app password under Google Account > Security > App passwords.
3. In Add account, enter your Gmail address, then set **Provider** to **Other email**. Alcedo fills in `imap.gmail.com` (port 993) and `smtp.gmail.com` (port 465, SSL/TLS). Enter the app password as the password.

Google Workspace admins can turn app passwords off. Yahoo and generic IMAP accounts also use app passwords, stored in the system keyring via `oo7`.

## Microsoft sign-in

Alcedo includes its own Microsoft public client, so personal Outlook.com accounts sign in through the browser with no configuration file. The official packages don't support work or school accounts through this client yet, because its publisher is not verified. Those accounts need a client registered for the organization, set as a `[microsoft]` entry in `oauth.toml`.

If you distribute a fork, please register your own client and build with it:

```bash
cd desktop && npm ci && ALCEDO_MICROSOFT_CLIENT_ID="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx" bash scripts/bundle-linux.sh
```

Register the client for personal and organizational accounts, as a public client with the redirect URI `http://127.0.0.1/`. Add that URI in the app manifest, because the Azure portal's redirect form rejects `http` loopback addresses.

## OAuth (advanced, optional)

Google and Microsoft sign-in can use your own OAuth client IDs instead. For Google this needs a Google Cloud project with a desktop OAuth client. Copy `oauth.toml.example` to `$XDG_CONFIG_HOME/alcedo/oauth.toml` and add your client IDs. A `[microsoft]` entry replaces the built-in client, and accounts signed in with a different client must sign in again. Google Desktop OAuth clients also need `client_secret` (it is not confidential for installed apps):

```toml
[google]
client_id = "xxxxx.apps.googleusercontent.com"
client_secret = "GOCSPX-xxxxx"

[microsoft]
client_id = "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"
```


## Logging

```bash
RUST_LOG=alcedo=debug scripts/run-desktop.sh
```

Use `RUST_LOG=alcedo=trace` for verbose sync and protocol detail.

## `mailto:` links

The installed app declares that it can open `mailto:` links, but never makes itself the default: choose it in your
desktop's settings. Launching `alcedo-desktop 'mailto:user@example.com?subject=Hello'` opens the composer with the
address and subject filled in.

## License

Alcedo — Copyright (C) 2026 Alcedo contributors

This program is free software: you can redistribute it and/or modify it under
the terms of the GNU General Public License as published by the Free Software
Foundation, either version 3 of the License, or (at your option) any later
version.

This program is distributed in the hope that it will be useful, but WITHOUT ANY
WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A
PARTICULAR PURPOSE. See the GNU General Public License for more details.

The full license text is in [LICENSE](LICENSE).

Additional permission under GNU GPL version 3 section 7:

If you modify this Program, or any covered work, by linking or combining it
with GTK, WebKitGTK, or other libraries licensed under LGPL, you may convey
the resulting combination under the terms of GPL-3.0-or-later.
