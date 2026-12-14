# Begone architecture

## Goals

1. **Explain every finding.** A user should be able to read one sentence and agree.
2. **Never destroy data.** Moves are opt-in, one item at a time, and reversible.
3. **Context over lists.** Decide from evidence about *this* machine (what is installed,
   what was used, what refills) rather than a fixed list of known junk paths.
4. **Testable without Windows.** All judgement lives in `begone-core`, which takes a
   snapshot as input and runs on any OS. Windows code only collects facts.

## Data flow

```
Windows collectors ──► SystemSnapshot ──► analyze() ──► Report ──► CLI / JSON
                                                         │
                         Quarantine (move / restore) ◄───┘  (only on user request)
```

### SystemSnapshot (`model.rs`)

- `apps`: installed apps from the Uninstall registry keys (HKLM, HKLM WOW6432Node, HKCU)
  and Steam `appmanifest_*.acf` files. Name, publisher, install folder, program files
  found in it, recorded size.
- `usage`: "last run" observations, each keyed by a full program path, a program file
  name, a display name, or a Steam app id.
- `roots`: folders to scan, each with a kind (LocalAppData, LocalLow, Roaming,
  ProgramData, Program Files, My Games, Saved Games, Temp). The kind matters: roots that
  usually hold saves lower leftover confidence.
- `quarantined_originals`: paths currently in the holding area. If one exists again,
  something rebuilt it.

## Owner matching (`owner.rs`)

For each folder we find the installed app that best explains it. Evidence and scores:

| evidence | score |
|---|---|
| folder is the app's install folder, or inside it | 1.00 |
| folder contains the app's install folder (`Program Files\Ubisoft`) | 0.97 |
| normalised folder name equals the app name or install folder name | 0.95 |
| folder name equals one of the app's program files | 0.90 |
| one name is a prefix of the other | 0.60 to 0.85 by length ratio |
| rarity-weighted word overlap | up to 0.75 |
| parent folder equals the app's publisher | +0.10 |

Names are normalised first (`normalize.rs`): bracketed parts and version numbers
removed, camelCase split, legal suffixes (Inc, GmbH, Corporation...) and bitness (x64)
dropped. "7-Zip 23.01 (x64)" and "7-Zip" both become `7zip`.

Word overlap uses an IDF weight, `1 / (1 + ln(df))`, where `df` is how many installed
apps share the word, so common words like "studio" or "launcher" barely count.

A folder is **owned** at 0.75 or above. Unowned top-level folders are checked for the
`Publisher\Product` layout (common in LocalLow and ProgramData): if the folder name is
a known publisher, or any child folder is owned, Begone judges each child separately.

## Leftover confidence (`analyze.rs`)

Unowned folders untouched for `stale_days` (90 by default) are leftover candidates.

```
confidence = 0.55 + 0.30 * clamp((age - stale) / (365 - stale))
           + 0.05 if larger than 100 MB
           - 0.40 * score of the best (sub-threshold) owner match
           - 0.15 if it contains .exe files      (may be a portable app)
           - 0.10 if it looks like saves, or sits in a saves-type root
```

Findings at 0.5 or above are suggested for the holding area; below that, review only.
These are hand-set and are the first thing v0.3 replaces with fitted weights.

## Cache model (`cache.rs`)

Four features in [0, 1]:

- `name`: GPUCache, ShaderCache, DXCache, Code Cache, logs, CrashDumps, temp...
  ("Package Cache" is excluded: installers need it.)
- `content`: share of bytes in throwaway formats (.tmp, .log, .dmp, .etl) or share of
  files with machine-generated names (hex hashes, `f_00ab12`, `data_3`).
- `shape`: many small files.
- `refill`: the folder reappeared after Begone moved it away.

`p = sigmoid(-2.2 + 3.2·name + 1.6·content + 0.8·shape + 3.0·refill)`, reported at 0.6+.

The refill signal is the behavioural definition of a cache: if an app rebuilds a folder
on its own, removing it costs only a rebuild. Begone gets this signal for free from the
holding area's manifest.

## Usage (`userassist.rs`, `steam.rs`, `analyze::resolve_usage`)

- **UserAssist** (`HKCU\...\Explorer\UserAssist\{GUID}\Count`): ROT13 value names,
  72-byte values with run count, focus time and a last-run FILETIME. Paths starting
  with known-folder GUIDs are resolved; Start-menu shortcuts become name hints.
- **Prefetch** (`C:\Windows\Prefetch\*.pf`, needs admin, `prefetch.rs`, `xpress.rs`):
  Windows 10/11 files start with `MAM\x04` and an uncompressed size, then LZ77+Huffman
  data ([MS-XCA] 2.2.4: per 64 KB block a 256-byte table of 4-bit code lengths for 512
  symbols, then a 16-bit little-endian bit stream). The decoder is tested against
  Windows' own `RtlCompressBuffer` on CI. The SCCA body (versions 23, 26, 30, 31) gives
  the program name, run count, up to eight last-run times and the list of files the
  program touched, as `\VOLUME{...}\path`. Files that fail to parse fall back to their
  modification time.
- **BAM** (`HKLM\SYSTEM\CurrentControlSet\Services\bam\State\UserSettings\<SID>`,
  `bam.rs`): per-program last-run FILETIME for about a week. Value names are device
  paths or Store package families. The current user's SID is found through
  `HKEY_USERS\<SID>\Volatile Environment\USERPROFILE`.
- **Steam**: `userdata\<id>\config\localconfig.vdf` → `LastPlayed` per app id.

Prefetch and BAM name paths by volume, not drive letter, so they are matched as
volume-relative keys (`UsageKey::VolumePath`) against install folders with the drive
removed.

## Program activity (`activity.rs`)

Each parsed Prefetch file also becomes a `ProgramActivity`: the program's path and the
directories it touched. When a folder in a scan root was touched by a program inside an
installed app's install folder, that app owns the folder (score 0.92), whatever the
folder is called. When the only program that touched it is not installed and ran within
`stale_days`, the folder is in use (a portable tool) and is not a leftover. When it ran
long ago, the leftover reason names it.

Programs that touch everything carry no ownership signal and are ignored: anything in
`\Windows`, a list of known system tools (Explorer, Defender, indexers, archivers,
disk-usage tools), and any program that touched more than 12 distinct data folders
(the first folder under `AppData\{Local,Roaming,LocalLow}`, `ProgramData`,
`My Games` or `Saved Games`).

## Inventory (`inventory.rs`, `launchers.rs`)

Apps come from Windows' Uninstall keys, Steam manifests, Epic `.item` manifests
(`ProgramData\Epic\EpicGamesLauncher\Data\Manifests`), GOG and Ubisoft registry
keys, and the Store package repository
(`HKCU\Software\Classes\Local Settings\...\AppModel\Repository\Packages`).
Entries that share an install folder are merged; the launcher's entry keeps its id so
launcher usage records still resolve, and missing fields are filled from the others.

## Store packages

`%LOCALAPPDATA%\Packages\<family>` folders are owned exactly by package family.
For an installed package only `TempState`, `AC\INetCache` and `AC\Temp` are checked
as caches; `LocalCache` is not, since apps keep real data there. A package folder with no
installed package is a leftover candidate only when the package list was read
(`SystemSnapshot::store_inventory`), and Windows' own packages are never reported.

A usage record maps to an app by install-folder containment, then by a program file name
that only one app has, then by a high-confidence name match. Apps without any usage data
are never called unused.

## Quarantine (`quarantine.rs`)

```
%LOCALAPPDATA%\Begone\Quarantine\
  manifest.json            [{id, original, stored, size_bytes, moved_at, reason}]
  items\<id>\<name>        the moved item
```

- `check_movable`: absolute, no `.`/`..`, not a link or junction, strictly inside a scan
  root, not inside the holding area.
- Same drive: a rename. Across drives: copy, compare byte totals, then remove the source.
- The manifest is written to a temp file and renamed into place.
- `restore` refuses if anything exists at the original path.

## Testing

- Unit tests for every parser and scoring function.
- `crates/begone-core/tests/end_to_end.rs` builds a fake profile on disk (sparse files,
  set modification times) and checks the full report: leftovers, Discord cache, a
  missing game's saves (reported with a warning), an installed game's saves (left alone),
  Windows folders (never reported), old vs new temp files, a refilled folder and an
  unused app.
- `end_to_end.rs::v02_activity_store_packages_and_launchers` covers ownership through
  Prefetch activity, a portable tool in use, a removed tool named in a leftover reason,
  Store package caches and leftovers, and the merge of a game listed twice.
- `tests/windows_xpress.rs` (Windows only) compresses data with `RtlCompressBuffer`
  (Xpress Huffman, standard and maximum engines) and checks the decoder returns it
  unchanged, including across 64 KB blocks.
- CI runs the tests and clippy on `windows-latest` and `ubuntu-latest` on every branch,
  turns Prefetch on for the Windows machine, parses its Prefetch files
  (`begone prefetch --strict`), collects a snapshot and runs a real scan.

## Known limits (v0.2)

- Weights are hand-set, not fitted.
- Prefetch keeps only the files a program touches in its first seconds, and only for
  the 1,024 most recent programs. Data written later in a session is not seen.
- Epic, GOG and Ubisoft give no last-played time yet; their games are only called
  unused when UserAssist, Prefetch or BAM saw them.
- Folder sizes are logical sizes, not size on disk.
