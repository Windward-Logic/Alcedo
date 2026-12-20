# Releasing Alcedo Desktop

This is for the owner. The release workflow is `.github/workflows/desktop-release.yml`.
It publishes nothing: it only builds files and uploads them as workflow artifacts. You publish
by hand. Releases are **Linux only** for now: the Windows and macOS files are built, but do not
publish them, as neither has been tried on a clean machine.

What the workflow does:

| Job | Runs on | What |
| --- | --- | --- |
| `test` | Windows, macOS, Ubuntu | engine tests, desktop tests and clippy, `npm run check`, both translation checks, the `desktop/scripts` Python tests; on Ubuntu also the tray tests and clippy and the `scripts/tests` Python tests |
| `bundle` | Ubuntu 22.04, Windows, macOS | Linux `.deb`, `.rpm`, AppImage; Windows NSIS installer; macOS universal `.dmg` |
| `checksums` | Ubuntu | one `SHA256SUMS` file for every installer |

It starts only by hand (Actions tab, "desktop-release", "Run workflow") or when a tag named
`desktop-v*` is pushed. Other `v*` tags do not start it, so a release tagged `vX.Y.Z` is started
by hand on that tag. `check_workflow.py` guards these rules. The `bundle` job waits for every
`test` job, so one failing system stops all the files.

## One-time setup

1. In the repository settings add the variable `ALCEDO_MICROSOFT_CLIENT_ID` (Settings, Secrets and
   variables, Actions, Variables). It is the Entra app's client ID. Leave it unset to use the
   engine's built-in public ID. The ID is never written into a file in the repository.
2. `bundle.publisher` in `desktop/src-tauri/tauri.windows.conf.json` is set to "Windward Logic
   LLC". Windows shows it as the publisher, and it is also part of the registry key the installer
   uses to remember the install folder. **Do not change it after the first public Windows
   installer**: with a new name an update loses the remembered install folder and installer
   language, and leaves the old key behind. It still finds the earlier install by product name.

## Make a release

1. **Bump the version** in step with the workspace. These must all say the same `X.Y.Z`:
   - `Cargo.toml` (root, `[workspace.package] version`);
   - `desktop/src-tauri/tauri.conf.json` (`version`);
   - `desktop/src-tauri/Cargo.toml` and its member crates `app`, `native-desktop`,
     `native-secrets`, `tray-features` (each `version`);
   - `desktop/package.json` and `desktop/package-lock.json` (`version`);
   - `desktop/packaging/alcedo-desktop.profile.json` (`version`). This is the profile: the file
     that says what the Linux packages must hold. `check_packages.py` fails if a package says
     another version.
   Then run `cargo check` for the root and for `desktop/src-tauri` so both `Cargo.lock` files
   follow.
2. **Release notes.** The desktop app has no changelog file yet. Write what is new, what is
   fixed, what is gone and the known problems, for the GitHub release text.
3. **Check locally** (Linux): the engine and desktop tests and clippy, `npm run check` in
   `desktop/`, `cd desktop && python3 -I -m unittest discover -s scripts -p 'test_*.py'`,
   `python3 -I scripts/check_workflow.py ../.github/workflows/desktop-release.yml`,
   `python3 ../scripts/i18n.py check`, `python3 ../scripts/i18n.py --domain alcedo-desktop check`.
4. **Try the workflow before tagging.** Commit, push the branch (you do this; nothing here
   pushes), then `gh workflow run desktop-release.yml --ref <branch>`. A fault found now costs a
   commit; one found after the tag costs a new version.
5. **Tag.** `git tag -a vX.Y.Z -m "Alcedo X.Y.Z"`, push `main` and the tag, then
   `gh workflow run desktop-release.yml --ref vX.Y.Z`. Use a `v` tag, not a `desktop-v` one: Pro
   pins `v` tags. Never move a pushed tag. GitHub shows the "Run workflow" button only for a
   workflow that is on the default branch.
6. **Get the files.** When the run is green, download `alcedo-desktop-linux` and
   `alcedo-desktop-SHA256SUMS` into one folder and run `sha256sum -c --ignore-missing SHA256SUMS`
   (the list also names the Windows and macOS files). Artifact zips drop the executable bit:
   `chmod +x` the AppImage before a test. Check the packages with
   `python3 -I scripts/check_packages.py <folder with deb/, rpm/ and appimage/>`.
7. **Publish** by hand, after the smoke tests below and Pro's `desktop/RELEASING.md`: one GitHub
   release `vX.Y.Z` with both apps' Linux files and one `SHA256SUMS`
   (`sha256sum alcedo-* > SHA256SUMS` in the folder that holds them). Do not publish a file you
   did not try.

The Linux job builds the AppImage only on a clean GitHub runner. A local AppImage carries the
build computer's GLib schemas (for example another app's), so do not ship one built on your
own machine. To build the three Linux packages locally anyway (for testing, never to ship the
AppImage): `cd desktop && bash scripts/bundle-linux.sh`, then
`python3 -I scripts/check_packages.py --profile packaging/alcedo-desktop.profile.json src-tauri/target/release/bundle`.
Without `--profile` the script uses that same public profile. Another product built from this code
keeps its own profile file and passes it with `--profile`.

`desktop/test-extension` (the `alcedo-desktop-test-ext` test binary and its `dist-test-ext` web build) is for end-to-end runs only: it is never a default workspace member, never bundled and never shipped. `e2e/check-release.sh` builds a release binary and fails if it holds a test-only switch or the test extension's names (`Alcedo Test Extension`, `alcedo_test_extension`, `dist-test-ext`); `check_packages.py` runs the same search on the binary inside each Linux package. Neither looks for the names in the packages' other files.

The Windows and macOS steps are the commands the workflow runs, from `desktop/`:
`cargo fetch --locked --manifest-path src-tauri/Cargo.toml` (the licence notice reads the
fetched crates), `python scripts/bundle_inputs.py`, then
`npx tauri build --bundles nsis --config src-tauri/tauri.bundle.conf.json` (Windows) or
`npx tauri build --target universal-apple-darwin --bundles app,dmg --config src-tauri/tauri.bundle.conf.json` (macOS).
Tauri adds `tauri.windows.conf.json` or `tauri.macos.conf.json` by itself on that system.

## What people will see (tell them in the release notes)

- **No auto-update.** The app has no updater. To update, download the new installer from the
  release page and install it over the old one. Settings, mail and sign-ins stay.
- **Windows** (installer is per-user and unsigned): SmartScreen says "Windows protected your PC".
  Click "More info", then "Run anyway". No admin prompt is expected.
- **macOS** (read from docs, not run; no Apple Developer ID): the app is ad-hoc signed (`-`) and
  not notarised, so Gatekeeper blocks the first start. Open System Settings, Privacy & Security,
  scroll down to the message about Alcedo Desktop and click "Open Anyway". (Right-click, Open also
  works on older macOS.) `tauri.macos.conf.json` and `Info.plist` have never been built.
- **mailto links.** Every install only *declares* that it can open `mailto:`. It never makes
  itself the default. People choose it themselves: Windows Settings, Default apps; Mail, Settings
  on macOS; their desktop's settings on Linux.

## Smoke tests (by hand, before publishing)

Use the CI files, not a local build.

1. **Clean Windows VM** (no developer tools): run the `-setup.exe`; add an account; send and
   receive a message; in a browser click a `mailto:` link after choosing Alcedo Desktop in
   Settings, Default apps; check the German UI on a German Windows; install the same or a newer
   build over it (settings and sign-in stay); uninstall once with "Delete app data" unticked
   (data and sign-in stay) and once ticked (data and the saved credential are gone).
2. **KDE, or another non-GNOME Linux:** install the `.deb` (or `.rpm`) and start it; run the
   AppImage on a second account or machine; check the tray icon, a `mailto:` link, and German
   text without any `ALCEDO_LOCALEDIR` set.
3. **A clean Mac**, if the macOS job produced a `.dmg`: drag the app to Applications, use
   "Open Anyway", add an account, send and receive, click a `mailto:` link after choosing the app
   in Mail, Settings.
4. First run only: read the whole workflow log. Windows `hooks.nsh` has never been compiled by
   `makensis`, and the Windows and macOS parts of the desktop crate have never been built.
