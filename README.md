# Alcedo

Native GTK4/libadwaita IMAP/SMTP mail client for GNOME (Ubuntu 26.04 / GNOME 50). Alcedo is a free, open-source
email client for GNOME/Linux, written in Rust.

Website: [alcedo.email](https://alcedo.email). Alcedo is free software under the GPL-3.0-or-later. Alcedo Pro is a
paid edition with extra features, sold on the website; its source is not in this repository.

**Install:** [alcedo.email/install](https://alcedo.email/install) (signed apt repository and Flatpak), or see
[Install (Ubuntu 26.04)](#install-ubuntu-2604) below.

![Alcedo showing a unified inbox with the folder pane, message list and reader](data/screenshots/01-mail.png)

More screenshots: [reader](data/screenshots/02-reader.png), [compose](data/screenshots/03-compose.png),
[contacts](data/screenshots/05-contacts.png).

## Features

- **IMAP and SMTP** accounts over TLS (rustls), with a unified inbox across accounts and several From identities
- **Gmail, Yahoo and generic IMAP** accounts with app passwords
- **OAuth2 sign-in for Google and Microsoft** in your browser (PKCE, loopback redirect); see
  [Microsoft sign-in](#microsoft-sign-in) and [OAuth](#oauth-advanced-optional)
- **Secrets in the system keyring** (via `oo7`), never in the SQLite database
- **Privacy defaults:** HTML mail is sanitized and shown in a sandboxed WebKitGTK view, and remote images and
  tracking pixels are blocked until you opt in
- **OpenPGP** signing and encryption built on Sequoia, with Autocrypt
- **Composer** with plain text, HTML (formatting toolbar) and Markdown editing, spell check, signatures, snippets
  and drafts synced over IMAP
- **Search** with `from:`, `has:attachment` and `larger:` style operators, a command palette, and client-side rules
- **Meeting invitations:** ICS invites with Accept, Tentative and Decline, plus a contacts view
- **GNOME integration:** `mailto:` handler, GSettings, light and dark styles, and French, Spanish, German and
  Italian translations
- **Extensible:** the `alcedo` crate can be embedded so another binary can register extensions
  (see [`architecture.md`](architecture.md))

Synced calendars (CalDAV, Google, Microsoft), server-side rules with Sieve, and AI-assisted rewriting with your own
API key are part of [Alcedo Pro](https://alcedo.email), whose source is not in this repository.

## Install (Ubuntu 26.04)

From the signed apt repository (`amd64`):

```bash
sudo install -d -m 0755 /etc/apt/keyrings
sudo curl -fsSLo /etc/apt/keyrings/alcedo-archive-keyring.gpg https://alcedo.email/apt/alcedo-archive-keyring.gpg
sudo tee /etc/apt/sources.list.d/alcedo.sources > /dev/null <<'EOF'
Types: deb
URIs: https://alcedo.email/apt/
Suites: stable
Components: main
Architectures: amd64
Signed-By: /etc/apt/keyrings/alcedo-archive-keyring.gpg
EOF
sudo apt update
sudo apt install alcedo
```

The [install page](https://alcedo.email/install) shows how to check the key's fingerprint first, and covers the
Flatpak install and Alcedo Pro (`sudo apt install alcedo-pro`).

From a source checkout:

```bash
./scripts/install-ubuntu-26.sh
```

This installs GTK4/libadwaita/WebKitGTK build packages, `rustc`/`cargo` from Ubuntu (1.93), builds a release binary, and copies it plus the desktop entry, icon, and GSettings schema to `$HOME/.local`. Use `--prefix /usr/local` for a system install, or `--deps-only` to only install packages.

## Build

Install system dependencies (also done by `scripts/install-ubuntu-26.sh`):

```bash
sudo apt install -y \
  build-essential \
  clang \
  libclang-dev \
  pkg-config \
  cmake \
  nasm \
  rustc \
  cargo \
  libgtk-4-dev \
  libadwaita-1-dev \
  libwebkitgtk-6.0-dev \
  libspelling-1-dev \
  libenchant-2-dev \
  libgtksourceview-5-dev \
  libglib2.0-dev \
  librsvg2-dev \
  nettle-dev \
  desktop-file-utils
```

Install a runtime spell-check dictionary for your locale (for example `hunspell-en-us`).

```bash
cargo check --workspace
cargo test -p alcedo-core
```

If `nettle-sys` fails with `stddef.h` not found during a manual `cargo build`, set the GCC include path (the install script does this automatically):

```bash
export C_INCLUDE_PATH="$(gcc -print-file-name=include)"
```

Release builds read the installed GSettings schema; install it with `./scripts/install-ubuntu-26.sh` or set `GSETTINGS_SCHEMA_DIR`.

Validate the desktop entry (optional):

```bash
desktop-file-validate data/email.alcedo.Mail.desktop
```

## Translations

Alcedo's interface is translated into French, Spanish, German and Italian (gettext domain `alcedo`,
`po/<lang>.po`). The translations were drafted from the English text and are waiting for review by native
speakers; see `po/GLOSSARY.md` for register and fixed terms. The language comes from the desktop locale, and the
machine needs that locale installed (`locale -a`).

| Path | Role |
|---|---|
| `crates/alcedo-i18n` | `tr!`, `trs!`, `trc!`, `trf!`, `ntr!`, `n_!`/`trm!` over glibc gettext, linked dynamically; each crate names its domain in `I18N_DOMAIN` |
| `crates/alcedo-ui/src/local_time.rs` | Day and month names in the user's locale (chrono's `format` is English only) |
| `scripts/i18n.py` | `extract`, `update`, `compile`, `check`; standard library only, no `xgettext` or `msgfmt` needed |
| `po/` | `alcedo.pot`, one `.po` per language, and `GLOSSARY.md` |

Wrap every user-visible string in a macro, write whole sentences with named `{placeholders}` (never join
translated pieces), use `ntr!` for counts, and never compare, match or store translated text: keep an English key or
an enum and translate where the text is shown. Help guides, logs, protocol errors and text that goes into sent mail
(quote headers, `Fwd:`) stay English.

```bash
python3 scripts/i18n.py update    # refresh po/alcedo.pot and po/*.po; translate what is new
python3 scripts/i18n.py check     # fails on untranslated, fuzzy, mismatched-placeholder or bad date-pattern entries
python3 scripts/i18n.py compile   # writes target/locale/<lang>/LC_MESSAGES/alcedo.mo
LANGUAGE=fr ALCEDO_LOCALEDIR=$PWD/target/locale cargo run -p alcedo
python3 -m unittest discover -s scripts/tests
```

Another repository that builds on `alcedo-i18n` can run the same tool on its own text without copying it: load
`scripts/i18n.py` with `importlib` and call `main(sys.argv, Project.for_repository(root, domain, sources, name,
licence))`. Each domain compiles to its own `<domain>.mo`, so several can share one catalogue folder and one
`ALCEDO_LOCALEDIR`.

`build-deb.sh` and the Flatpak manifests run `check` before building and install the catalogues, so a release with
an untranslated string fails. `ALCEDO_LOCALEDIR` points a run at another catalogue folder; packaging sets the
installed location at build time with the separate `ALCEDO_INSTALL_LOCALEDIR` (default `/usr/share/locale`).

## Debian package

Build the free app's `.deb` from a clean clone of this repository:

```bash
./scripts/build-deb.sh
```

The package and its `.sha256` file are written to `dist/`.

## OpenPGP library

By default Alcedo links its OpenPGP code (Sequoia with Nettle) into the binary.

A build made with `cargo build -p alcedo --no-default-features --features pgp-shared` instead loads `libalcedo_pgp_ffi.so` at run time. The desktop app's library (`alcedo-desktop-app`) has the same two features, `pgp-static` (its default) and `pgp-shared`. The library is searched for in this order, always by its full path, never by name alone:

1. The file named by the `ALCEDO_PGP_LIB` environment variable. If it is set, nothing else is tried.
2. On Linux, `../lib/<executable name>/libalcedo_pgp_ffi.so.1`, relative to the executable (for example `/usr/lib/alcedo-desktop/` for `/usr/bin/alcedo-desktop`). An app's own folder comes first, so an app installed beside the GNOME app loads its own copy.
3. On Linux, `../lib/alcedo/libalcedo_pgp_ffi.so.1`, relative to the executable (the GNOME app's folder, which is also its own).
4. Next to the executable: `libalcedo_pgp_ffi.so` on Linux, `alcedo_pgp_ffi.dll` on Windows, `libalcedo_pgp_ffi.dylib` on macOS.
5. For `cargo test` binaries only, the same file one directory above the binary.

To rebuild the library from this source:

```bash
cargo build -p alcedo-pgp-ffi --release
```

To use the rebuilt library with an installed copy of Alcedo, set `ALCEDO_PGP_LIB=/path/to/target/release/libalcedo_pgp_ffi.so`, or replace the installed `libalcedo_pgp_ffi.so.1` with it.

To compile a modified Sequoia into it, add `--config 'patch.crates-io.sequoia-openpgp.path="/path/to/sequoia-openpgp"'`. Set `ALCEDO_PGP_BUILD_ID` while building to bake in an identifier that the client can report.

The interface between the client and the library is versioned. The library exports `alcedo_pgp_ffi_abi_version`, and the client refuses to use a library that reports a different version.

`scripts/pgp-relink-test.sh` rebuilds the library and runs the same, unmodified client test binary against it.

## Mock UI

Run the full 3-pane shell with fake mail and no network:

```bash
ALCEDO_MOCK=1 cargo run -p alcedo
```

The mock accounts (Alice Gmail, Bob Outlook, Carol Yahoo) hold short plain-text emails plus a few HTML messages with a text alternative: a newsletter, an order receipt, a product announcement with an inline `cid:` image, a reservation confirmation and a personal email. They live in `crates/alcedo-app/src/mock/` and load nothing remote.

## Dragging messages

Drag the list handle onto a folder to **move**. Hold **Ctrl** while dragging, or **right-click-drag** the handle, to **copy** (`UID COPY`).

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
ALCEDO_MICROSOFT_CLIENT_ID="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx" cargo build --release -p alcedo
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
RUST_LOG=alcedo=debug cargo run -p alcedo
```

Use `RUST_LOG=alcedo=trace` for verbose sync and protocol detail.

## `mailto:` handler

When installed, Alcedo registers as the `mailto:` scheme handler. Launching
`alcedo mailto:user@example.com?subject=Hello` opens the composer with the
address and subject prefilled.

## Flatpak (development)

```bash
flatpak-builder --user --install flatpak_app build-aux/email.alcedo.Mail.Devel.json
```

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
with GTK, libadwaita, WebKitGTK, or other libraries licensed under LGPL, you
may convey the resulting combination under the terms of GPL-3.0-or-later.
