# Begone desktop app

A Windows app on top of the `begone` scanner: see where every gigabyte on a drive goes,
read why each item can go, remove what you choose to the holding area, and put
anything back with one click.

## Screens

- **Overview**: an info card on how Begone decides, then the drive or folder to look
  at (each drive with its free space, or *Choose a folder…*), scan settings, and
  *Scan*. Scanning only reads. Two jobs run side by side: a parallel walk that adds up
  every folder on the target, and the `begone` scanner that matches app folders to
  installed apps. Afterwards:
  - a bar of the whole drive split into Windows and system, apps and app data, games,
    your files, memory and sleep files, the Recycle Bin, other folders, and the part
    Begone couldn't look inside (used space minus what was counted),
  - what you could clean up, by category, and the folders where the space sits,
  - the scanner's own counts and notes, and earlier scans.
- **Space**: the target's folders, biggest first, with friendly names and a line of
  explanation for well-known places (WinSxS, page file, restore points, Recycle Bin…).
  Open any folder to go deeper; the summed rest shows as "other files" and "smaller
  folders", so every byte has a row. A chip shows what can be cleaned up inside a
  folder, and each row opens in File Explorer.
- **Clean up**: Leftovers, Caches, Logs and crash reports, Temporary files, Apps you
  haven't opened in a while, and (if turned on) Folders Begone can't explain. Each
  category has select-all and *Remove all*; each item has *Remove* (with Undo), its
  reason, warnings, how sure Begone is, *Open in File Explorer* and *Copy path*. Apps
  open Windows' Apps settings so their own uninstaller runs.
- **Holding area**: everything you removed, with *Put back* and *Delete for good* on
  each item, and *Delete all for good*. Removing frees no space by itself (the holding
  area is on the same drive); deleting from here does.

The last scan and a short history are saved next to the holding area
(`%LOCALAPPDATA%\Begone\App`), so they show again after the app is reopened. When you
come back to the window, it re-reads the drives and the holding area and drops items
that were removed some other way.

Without administrator rights some Windows folders (restore points, other users'
folders) can't be opened. The app says how much that is and offers *Restart as
administrator*.

The safety rules are the scanner's: every remove, put back and delete is done by the
`begone` program, which re-checks that the path is inside the scanned folders, isn't a
link or a scan root, and that putting back won't overwrite anything. The only delete is
`begone discard`, for an item already in the holding area, after you confirm.

## Why Tauri

The scanner is Rust, so the app is a [Tauri 2](https://tauri.app) shell: a small Rust
program that uses Windows' built-in WebView2 for the window. The app is a few MB instead
of the 100+ MB an Electron app would be, starts quickly, and its Rust side can use
`begone-core` directly. WinUI 3 would look more native but would put a C# or C++ layer
between the UI and the Rust core. The interface itself is plain HTML, CSS and
JavaScript with no build step and no npm packages, so there is nothing to install to
work on it.

The app calls the `begone` command-line program for scanning, moving and restoring
(`begone scan --json`, `begone quarantine --yes`, `begone restore`, `begone discard --yes`) and reads the
holding area's list through `begone-core`. That keeps one code path for anything that
moves files, and lets the scanner change without the app following its internals.

## Look

- Near-black (#050608) with one colour per part of the drive and per kind of finding,
  and cobalt for the one action you'd take next.
- Type: Segoe UI Variable for the interface and Sitka, Windows' own serif, for the
  reasons. Both come with Windows.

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
the app it uses the example report in `ui/demo-data.js`; add `?view=space`,
`?view=cleanup` or `?view=holding` to scan the example data and open that screen.

## Layout

```
app/ui/            index.html, styles.css, app.js, demo-data.js
app/src-tauri/     the Rust side (its own Cargo workspace and lock file)
```
