// Example report used only when the page is opened outside the desktop app
// (for example in a browser while working on the design). The app itself always
// shows a real scan of this PC.
"use strict";

window.BEGONE_DEMO = (() => {
  const now = Math.floor(Date.now() / 1000);
  const day = 86400;
  const GB = 1024 ** 3;
  const MB = 1024 ** 2;
  const home = "C:\\Users\\you";

  const findings = [
    {
      id: "2de32619c744", kind: "Leftover", path: `${home}\\AppData\\Local\\OldGame`,
      size_bytes: 2.3 * GB, file_count: 412, confidence: 0.85, owner: "OldGame",
      last_modified: now - 501 * day,
      reason: "No installed app matches “OldGame”. Nothing inside has changed in 1 year 4 months (last change 2025-07-31). 2.3 GB in 412 files.",
      action: "Quarantine",
    },
    {
      id: "a91f0e22c3d1", kind: "UnusedApp", path: "D:\\SteamLibrary\\steamapps\\common\\Hollow Tide",
      size_bytes: 38 * GB, file_count: 9120, confidence: 0.74, owner: "Hollow Tide",
      last_used: now - 438 * day, last_modified: now - 430 * day,
      reason: "You last opened “Hollow Tide” 1 year 2 months ago (from Steam's last-played record). It takes 38.0 GB, including 1.2 GB of its data in AppData and similar folders.",
      warnings: ["Uninstall it from Steam. Saves synced to Steam Cloud stay online if the game supports it."],
      action: "Uninstall",
    },
    {
      id: "7c74b74d36e9", kind: "Cache", category: "Cache", path: `${home}\\AppData\\Roaming\\discord\\Cache`,
      size_bytes: 1.1 * GB, file_count: 9214, confidence: 0.93, owner: "Discord",
      last_modified: now - 2 * day,
      reason: "Cache for “Discord”: 1.1 GB in 9214 files, newest change 2 days ago. The app rebuilds it when needed, so the first launch afterwards may be a little slower.",
      action: "Quarantine",
    },
    {
      id: "b3e0c1a2f004", kind: "Cache", category: "ShaderCache", path: `${home}\\AppData\\Local\\NVIDIA\\DXCache`,
      size_bytes: 3.4 * GB, file_count: 1873, confidence: 0.9, owner: "NVIDIA Graphics Driver",
      last_modified: now - 1 * day,
      reason: "Shader cache for “NVIDIA Graphics Driver”: 3.4 GB in 1873 files. Games rebuild shaders the next time they start, which can make the first few minutes stutter.",
      action: "Quarantine",
    },
    {
      id: "c88d41e0aa17", kind: "Leftover", path: "C:\\ProgramData\\Ubisoft Game Launcher\\cache",
      size_bytes: 1.8 * GB, file_count: 640, confidence: 0.71, owner: "Ubisoft Game Launcher",
      last_modified: now - 260 * day,
      reason: "“Ubisoft Game Launcher” is no longer installed. This folder still holds 1.8 GB of its downloads cache, last changed 8 months ago.",
      warnings: ["Needs administrator rights to move, because it is in ProgramData."],
      action: "Quarantine",
    },
    {
      id: "d10f9a3b2c55", kind: "UnusedApp", path: "C:\\Program Files\\Blender Foundation\\Blender 3.6",
      size_bytes: 1.2 * GB, file_count: 5210, confidence: 0.66, owner: "Blender 3.6",
      last_used: now - 395 * day, last_modified: now - 400 * day,
      reason: "You last opened “Blender 3.6” 1 year 1 month ago (from Windows launch history). A newer Blender 4.2 is also installed.",
      action: "Uninstall",
    },
    {
      id: "e2a6b7c8d901", kind: "Cache", category: "CrashDumps", path: `${home}\\AppData\\Local\\CrashDumps`,
      size_bytes: 940 * MB, file_count: 37, confidence: 0.95,
      last_modified: now - 19 * day,
      reason: "Crash dumps: 940 MB in 37 files. Windows writes these when a program crashes; they are only useful if you are sending a crash report.",
      action: "Quarantine",
    },
    {
      id: "f3b7c8d9e012", kind: "Leftover", path: `${home}\\AppData\\LocalLow\\Moonfall Studio\\Lantern`,
      size_bytes: 610 * MB, file_count: 88, confidence: 0.48, owner: "Lantern",
      last_modified: now - 720 * day,
      reason: "No installed app matches “Lantern” by “Moonfall Studio”. Nothing inside has changed in 2 years.",
      warnings: ["It holds files that look like game saves. Keep it if you might play again."],
      action: "ReviewOnly",
    },
    {
      id: "0a1b2c3d4e5f", kind: "Cache", category: "Temp", path: `${home}\\AppData\\Local\\Temp`,
      size_bytes: 2.6 * GB, file_count: 14022, confidence: 0.82,
      last_modified: now - 600,
      reason: "Temporary files: 2.6 GB in 14022 files, some from 2 years ago. Programs are meant to remove these themselves, and many don't.",
      warnings: ["Something wrote here minutes ago. Close open programs before moving it."],
      action: "Quarantine",
    },
    {
      id: "1b2c3d4e5f60", kind: "Cache", category: "Logs", path: `${home}\\AppData\\Roaming\\Code\\logs`,
      size_bytes: 210 * MB, file_count: 1302, confidence: 0.88, owner: "Visual Studio Code",
      last_modified: now - 3600,
      reason: "Logs for “Visual Studio Code”: 210 MB in 1302 files. They are only read when something goes wrong.",
      action: "Quarantine",
    },
    {
      id: "2c3d4e5f6071", kind: "Leftover", path: `${home}\\Documents\\My Games\\Skyreach`,
      size_bytes: 120 * MB, file_count: 41, confidence: 0.52, owner: "Skyreach",
      last_modified: now - 900 * day,
      reason: "No installed app matches “Skyreach”. Nothing inside has changed in 2 years 5 months.",
      warnings: ["It holds files that look like game saves. Keep it if you might play again."],
      action: "ReviewOnly",
    },
    {
      id: "3d4e5f607182", kind: "UnknownActive", path: `${home}\\AppData\\Local\\pyenv-cache`,
      size_bytes: 480 * MB, file_count: 3100, confidence: 0.3,
      last_modified: now - 5 * day,
      reason: "No installed app explains “pyenv-cache”, but something changed it 5 days ago, so a program is probably still using it.",
      action: "ReviewOnly",
    },
  ].map((f) => ({ ...f, size_bytes: Math.round(f.size_bytes), warnings: f.warnings || [] }));

  const report = {
    begone_version: "0.1.0",
    generated_at: now,
    apps_found: 213,
    usage_records: 1840,
    apps_with_usage: 167,
    folders_examined: 1284,
    notes: ["Windows Prefetch needs administrator rights, so launch dates come from Explorer's history and Steam only. Run Begone as administrator for a fuller picture."],
    totals: {},
    findings,
  };
  report.totals = {
    leftover_bytes: findings.filter((f) => f.kind === "Leftover").reduce((a, f) => a + f.size_bytes, 0),
    cache_bytes: findings.filter((f) => f.kind === "Cache").reduce((a, f) => a + f.size_bytes, 0),
    unused_app_bytes: findings.filter((f) => f.kind === "UnusedApp").reduce((a, f) => a + f.size_bytes, 0),
    findings: findings.length,
  };

  const held = {
    folder: `${home}\\AppData\\Local\\Begone\\Quarantine`,
    items: [
      {
        id: "9f8e7d6c5b4a", original: `${home}\\AppData\\Local\\Packages\\OldPhotoEditor`,
        stored: `${home}\\AppData\\Local\\Begone\\Quarantine\\items\\9f8e7d6c5b4a\\OldPhotoEditor`,
        size_bytes: Math.round(1.4 * GB), moved_at: now - 3 * day, reason: "leftover from an app I removed",
      },
    ],
  };

  // Drives and a space tree, for the Space screen.
  const drives = [
    { root: "C:\\", label: "Windows", total: Math.round(243 * GB), free: Math.round(32.1 * GB), removable: false, system: true },
    { root: "D:\\", label: "Data", total: Math.round(931 * GB), free: Math.round(402 * GB), removable: false, system: false },
  ];

  // F: a file; D: a folder whose size is what's inside it. Sizes in GB.
  const F = (n, gb) => ({ n, s: Math.round(gb * GB), f: 1, file: true });
  function D(n, kids, opts = {}) {
    const k = kids.slice().sort((a, b) => b.s - a.s);
    const l = Math.round((opts.l || 0) * GB);
    const r = Math.round((opts.r || 0) * GB);
    const files = opts.files || 0;
    return {
      n, k,
      s: k.reduce((a, c) => a + c.s, 0) + l + r,
      f: k.reduce((a, c) => a + c.f, 0) + files,
      ...(l ? { l, lc: opts.lc || 120 } : {}),
      ...(r ? { r, rc: opts.rc || 300 } : {}),
    };
  }
  const leafDir = (n, gb, files) => ({ n, s: Math.round(gb * GB), f: files || Math.round(gb * 900) });
  const locked = (n) => ({ n, s: 0, f: 0, x: true });

  function cTree() {
    return D("C:\\", [
      D("Windows", [leafDir("WinSxS", 11.8), leafDir("System32", 6.1), leafDir("Installer", 4.4), leafDir("SoftwareDistribution", 2.2), leafDir("SysWOW64", 1.6), leafDir("Fonts", 0.9)], { r: 1.9, rc: 88 }),
      D("Program Files", [
        D("Steam", [D("steamapps", [D("common", [leafDir("Hollow Tide", 38), leafDir("Counter Ops", 31.4), leafDir("Skyline Racer", 12.2)], { r: 0.4 }), leafDir("shadercache", 2.1)]), leafDir("bin", 0.6)], { r: 0.3 }),
        leafDir("Adobe", 7.6), leafDir("Microsoft Office", 4.1), leafDir("NVIDIA Corporation", 2.3), leafDir("Blender Foundation", 1.2),
      ], { r: 3.4, rc: 64 }),
      D("Program Files (x86)", [leafDir("Microsoft", 2.8), leafDir("Ubisoft", 1.4)], { r: 1.1 }),
      D("ProgramData", [leafDir("Package Cache", 3.2), leafDir("Microsoft", 2.4), leafDir("Ubisoft Game Launcher", 1.8)], { r: 0.9 }),
      D("Users", [
        D("you", [
          D("AppData", [
            D("Local", [leafDir("Temp", 2.6), leafDir("NVIDIA", 3.4), leafDir("Google", 4.8), leafDir("Packages", 5.2), leafDir("OldGame", 2.3), leafDir("CrashDumps", 0.94)], { r: 3.1 }),
            D("Roaming", [leafDir("discord", 1.6), leafDir("Code", 0.7)], { r: 1.2 }),
            leafDir("LocalLow", 0.9),
          ]),
          D("Downloads", [F("ubuntu-24.04-desktop-amd64.iso", 5.8), F("Setup.exe", 0.4)], { l: 2.2, lc: 341 }),
          D("Videos", [leafDir("Captures", 9.3)], { l: 1.1, lc: 12 }),
          leafDir("Documents", 4.9), leafDir("Pictures", 3.7), leafDir("OneDrive", 0.6), leafDir("Desktop", 0.8),
        ], { l: 0.2, lc: 14 }),
        locked("Default User"),
        leafDir("Public", 0.3),
      ]),
      F("pagefile.sys", 9.5),
      F("hiberfil.sys", 6.4),
      F("swapfile.sys", 0.25),
      leafDir("$Recycle.Bin", 1.7),
      leafDir("Windows.old", 0),
      locked("System Volume Information"),
      leafDir("Recovery", 0.6),
      leafDir("XboxGames", 0),
    ].filter((x) => x.s > 0 || x.x));
  }

  function dTree() {
    return D("D:\\", [
      D("SteamLibrary", [leafDir("steamapps", 210)]),
      leafDir("Photos", 96),
      leafDir("Projects", 41.5),
      leafDir("Backups", 120),
      leafDir("Movies", 58),
    ], { l: 1.3, lc: 40 });
  }

  function space(target) {
    const drive = drives.find((d) => target.toUpperCase().startsWith(d.root.slice(0, 2))) || drives[0];
    const isRoot = /^[A-Za-z]:\\?$/.test(target);
    const tree = isRoot ? (drive.root.startsWith("C") ? cTree() : dTree())
      : D(target, [leafDir("Installers", 3.2), leafDir("Old projects", 1.4)], { l: 2.2, lc: 341 });
    return {
      target, driveTotal: drive.total, driveFree: drive.free, isDriveRoot: isRoot,
      tree, elapsedMs: 21400, cancelled: false,
    };
  }

  return { report, held, drives, space };
})();
