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

  return { report, held };
})();
