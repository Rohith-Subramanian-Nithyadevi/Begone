<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/logo-dark.svg">
    <img alt="Begone" src="docs/assets/logo-light.svg" width="420">
  </picture>
</p>

🧹 **Begone** is a Windows storage cleaner that knows *why* something can go, plus a fast
search bar (Ctrl + Space) for your files, folders and apps.

[![Latest release](https://img.shields.io/github/v/release/Rohith-Subramanian-Nithyadevi/Begone?label=release&color=2ea44f)](https://github.com/Rohith-Subramanian-Nithyadevi/Begone/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Rohith-Subramanian-Nithyadevi/Begone/total?label=downloads)](https://github.com/Rohith-Subramanian-Nithyadevi/Begone/releases)
[![Windows 10 | 11](https://img.shields.io/badge/windows-10%20%7C%2011-0078d4)](https://begone.vercel.app)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri-b7410e)](https://github.com/Rohith-Subramanian-Nithyadevi/Begone)
[![CI](https://github.com/Rohith-Subramanian-Nithyadevi/Begone/actions/workflows/ci.yml/badge.svg)](https://github.com/Rohith-Subramanian-Nithyadevi/Begone/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

See screenshots and try it in your browser on **[begone.vercel.app](https://begone.vercel.app)**.

Begone is free and open source, **built in the open and shaped by your feedback**. Found a bug
or have an idea? [Open an issue](https://github.com/Rohith-Subramanian-Nithyadevi/Begone/issues/new/choose),
and if it helps you, [give it a star](https://github.com/Rohith-Subramanian-Nithyadevi/Begone/stargazers).

> **Nothing is deleted on its own.** Everything you remove goes to a holding area first and can be
> put back with one click. [How Begone decides →](#how-it-works)

## ⚙️ Installation

Download **[Begone-setup.exe](https://github.com/Rohith-Subramanian-Nithyadevi/Begone/releases/latest/download/Begone-setup.exe)**
and run it. It installs for your account only (no administrator needed), adds Begone to the
Start menu, and updates itself from Settings → Updates.

Windows may show *“Windows protected your PC”* because the app isn't code-signed yet: choose
**More info → Run anyway**. Every release lists SHA-256 checksums, and the source is all here.

<p align="center"><img alt="Begone's overview screen in the dark theme" src="site/assets/screens/overview.jpg" width="760"></p>

## Why Begone

Most cleaners do one slice of the job. WizTree shows what is big. Revo Uninstaller
finds leftovers, but only for apps you uninstall through it. Storage Sense and
BleachBit clear a fixed list of known caches. None of them can look at a folder in
`AppData` and say *"this belongs to a game you uninstalled last year"*.

Begone puts the pieces together:

| Question | How Begone answers it |
|---|---|
| Which apps are installed? | Windows Uninstall registry keys, Steam, Epic, GOG and Ubisoft libraries, and Microsoft Store packages, merged so a game is counted once |
| When was each app last used? | Explorer's UserAssist launch history, Windows Prefetch (run counts and last runs from the files' contents), Windows activity records (BAM), Steam's last-played record |
| Who owns this folder in AppData / ProgramData / My Games? | Prefetch shows which program touched which folder, so ownership comes from what programs actually did; an owner-matching engine (install paths, names, executables, publisher layout, rarity-weighted word overlap) covers the rest. Store package folders are matched exactly by package family. |
| Is this a cache? | A small classifier over folder names, file types, machine-generated file names, folder shape, and whether the folder **came back after being removed** |
| Is it safe? | Every finding has a plain-language reason, a confidence, and warnings (saves, portable apps, near-miss owners) |

And it **never deletes on its own**. You choose an item, Begone moves it to a holding area, and
`begone restore` puts it back exactly where it was. Space comes back only when you delete a held
item for good with `begone discard <id>`.

```
[2de32619c744] Leftover     2.3 GB   85%  C:\Users\you\AppData\Local\OldGame
    No installed app matches “OldGame”. Nothing inside has changed in 1 year 4 months (last change 2025-07-31). 2.3 GB in 412 files.
[7c74b74d36e9] Cache        1.1 GB   93%  C:\Users\you\AppData\Roaming\discord\Cache
    Cache for “Discord”: 1.1 GB in 9214 files, newest change 2 days ago. The app rebuilds it when needed, so the first launch afterwards may be a little slower.
[a91f0e22c3d1] Unused app  38.0 GB   74%  D:\SteamLibrary\steamapps\common\SomeGame
    You last opened “SomeGame” 1 year 2 months ago (2025-10-02, from Steam's last-played record). It takes 38.0 GB, including 1.2 GB of its data in AppData and similar folders.
    ! Uninstall it from Steam. Saves synced to Steam Cloud stay online if the game supports it.
```

## Status

**Desktop app 0.5.0** (scanner 0.2): drive overview, a Storage screen that opens folder by
folder, clean-up with a holding area, memory, startup apps, microphone, camera and location
use, pen drives, and the Fetch search bar with drag-out to any app. The scanner reads Prefetch file contents (Windows 10/11 compressed format),
Windows activity records, Microsoft Store packages and Epic, GOG and Ubisoft libraries.
It is still early. Treat its findings as suggestions and read the reasons.

## Using it

There is a desktop app with scan, findings and the holding area: see
[app/README.md](app/README.md). The command line works on its own too.

Build (Windows, Rust 1.85+):

```
cargo build --release
```

Then, from `target\release`:

```
begone scan                        # read-only; prints the top findings
begone scan --json report.json     # full report as JSON
begone scan --all --min-size 1MB   # include folders still in use, smaller items
begone quarantine "C:\Users\you\AppData\Local\OldGame"   # asks first, then moves it
begone held                        # what is in the holding area
begone restore <id>                # put it back
begone collect --out snap.json     # save what Begone saw, for debugging on another machine
```

Run as administrator to include Windows Prefetch (more complete launch history) and to
move leftovers out of `Program Files` or `ProgramData`.

The holding area is `%LOCALAPPDATA%\Begone\Quarantine` (set `BEGONE_HOME` to change it).
Emptying it for good is intentionally not in v0.1.

## Safety rules the code enforces

- `scan` only reads. It never changes a file, setting or registry value.
- The only operation that moves anything is `quarantine`, on one path you name, after a yes.
- Only items **inside** the scanned folders can be moved. Never a scan root itself,
  never a link or junction, never a path with `..`, never something already held.
- Windows, Microsoft, driver-vendor and installer-cache folders are never reported (`protect.rs`).
- Moving across drives copies, verifies the byte count, and only then removes the original.
- `restore` refuses to overwrite anything that now exists at the original path.

## How it works

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). In short:

```
collectors (Windows only)            begone-core (any OS, fully tested)
─────────────────────────            ──────────────────────────────────
registry Uninstall keys ─┐           Inventory merge ─ one entry per install folder
Steam/Epic/GOG/Ubisoft ──┤           OwnerIndex  ─ who owns each folder (by name)
Store packages ──────────┼─► Snapshot ─► ActivityIndex ─ who owns it (by behaviour)
UserAssist, BAM ─────────┤           Cache model ─ is it disposable
Prefetch (Xpress+SCCA) ──┤           Usage resolver ─ when was each app used
scan roots ──────────────┘           Analyzer ─ findings, reasons, confidence
                                     Quarantine ─ move / restore with a manifest
```

## Roadmap

**v0.2: better evidence (done)**
- Prefetch file contents (Windows 10/11 compressed format): run counts, last eight runs
  and the folders each program touched, a direct program → data-folder link.
- Windows activity records (BAM) as a second launch history.
- Microsoft Store (`Packages\*`) folders mapped through package family names.
- Epic, GOG and Ubisoft Connect libraries; duplicate entries merged.

**v0.2.x**
- EA app and Battle.net libraries; GOG Galaxy and Epic play times.
- Clear old temp files file by file instead of reporting the whole folder.

**v0.3: learning instead of hand-set weights**
- A labelled dataset from opt-in, anonymised scans (folder features + what users kept or removed).
- Fit the cache model and the leftover confidence on that data (logistic regression or
  gradient-boosted trees), and report calibration.
- Learn owner links from co-occurrence: folders whose write times line up with an app's
  launches belong to that app, even when the names share nothing.
- Track folders across scans: those that refill after removal are caches by definition.

**v0.4: an app people actually use**
- A desktop UI (Tauri or WinUI) with a review list, per-item reasons and one-click undo.
- Scheduled scans and a gentle "you could free 12 GB" notification.
- Empty the holding area after a waiting period the user sets.

**Later**
- "Move to another drive" for big games and caches, with a junction left behind.
- Duplicate detection for installers and downloads.

## Repository layout

```
crates/begone-core   analysis engine (owner matching, cache model, reasons, quarantine)
crates/begone-cli    the begone command and the Windows collectors
app/                 the desktop app (Tauri), see app/README.md
docs/                architecture notes
site/                the landing page (static, deployed on Vercel), see site/README.md
```

## Contributing

Bug reports, ideas and pull requests are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md)
and the [code of conduct](CODE_OF_CONDUCT.md). Report security problems privately, as
[SECURITY.md](SECURITY.md) explains.

If Begone helps you, a star on GitHub helps other people find it.

## License

[MIT](LICENSE). The bundled Poppins font is under the SIL Open Font License
(`app/ui/fonts/Poppins-OFL.txt`, `site/assets/fonts/Poppins-OFL.txt`).
