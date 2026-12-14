# Begone desktop app

A Windows app on top of the `begone` scanner: scan the PC, read why each item can go,
move what you choose to the holding area, and put anything back with one click.

## Screens

- **Scan**: one button. Scanning only reads. Afterwards, a short summary shows how much
  space is in leftovers, caches and unused apps, plus any notes from the scanner
  (for example, that Prefetch needs administrator rights).
- **Findings**: grouped by kind (Leftovers, Caches, Unused apps, Owner unknown), with a
  filter box and four sort orders. Each item shows its reason in full, its warnings,
  size, file count, last opened, last change, and how sure Begone is. The button
  matches what the scanner suggests:
  - *Move to holding area* (after a confirmation dialog, with an undo in the toast),
  - *Open Apps settings* for apps, so their own uninstaller runs,
  - *Show in File Explorer* only, for items Begone won't suggest moving.
- **Holding area**: everything you moved, where it came from, when, and why, with
  *Put it back* on each item.

The safety rules are the scanner's: the app never deletes anything, and every move or
restore is done by the `begone` program, which re-checks that the path is inside the
scanned folders, isn't a link or a scan root, and that restoring won't overwrite anything.

## Why Tauri

The scanner is Rust, so the app is a [Tauri 2](https://tauri.app) shell: a small Rust
program that uses Windows' built-in WebView2 for the window. The app is a few MB instead
of the 100+ MB an Electron app would be, starts quickly, and its Rust side can use
`begone-core` directly. WinUI 3 would look more native but would put a C# or C++ layer
between the UI and the Rust core. The interface itself is plain HTML, CSS and
JavaScript with no build step and no npm packages, so there is nothing to install to
work on it.

The app calls the `begone` command-line program for scanning, moving and restoring
(`begone scan --json`, `begone quarantine --yes`, `begone restore`) and reads the
holding area's list through `begone-core`. That keeps one code path for anything that
moves files, and lets the scanner change without the app following its internals.

## Look

- Palette: cool mineral greys, cobalt for actions, and one colour per kind of finding
  (ochre leftovers, sea-teal caches, plum unused apps, slate unknowns). Follows the
  Windows light or dark setting.
- Type: Segoe UI Variable for the interface and Sitka, Windows' own serif, for the
  reasons, which get the most room on the Findings screen because they are the point of
  Begone. Both come with Windows.

## Build and run (Windows)

```
cargo build --release -p begone-cli
cargo build --release --manifest-path app/src-tauri/Cargo.toml
copy target\release\begone.exe app\src-tauri\target\release\
app\src-tauri\target\release\begone-app.exe
```

The app looks for `begone.exe` in `BEGONE_CLI`, then next to itself, then on `PATH`.
The app is `begone-app.exe`: Windows ignores case in file names, so naming it
`Begone.exe` would overwrite the scanner in the same folder.

CI (`.github/workflows/app.yml`) builds both, puts them in one folder as the
`Begone-windows` download, opens the app on the runner, lets it scan, and has the
app save a picture of each screen as `app-screenshots`.

To work on the design without Windows, open `app/ui/index.html` in a browser. Outside
the app it uses the example report in `ui/demo-data.js`; add `?view=findings` or
`?view=holding` to open those screens directly.

## Layout

```
app/ui/            index.html, styles.css, app.js, demo-data.js
app/src-tauri/     the Rust side (its own Cargo workspace and lock file)
```
