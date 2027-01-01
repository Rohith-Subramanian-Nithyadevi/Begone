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
      id: "a91f0e22c3d1", kind: "UnusedApp", path: "C:\\Program Files\\Steam\\steamapps\\common\\Hollow Tide",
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

  // Drives and a space tree, for the Storage screen.
  const drives = [
    { root: "C:\\", label: "Windows", total: Math.round(243 * GB), free: Math.round(32.1 * GB), removable: false, system: true },
    { root: "D:\\", label: "Data", total: Math.round(931 * GB), free: Math.round(402 * GB), removable: false, system: false },
  ];

  // F: a file; D: a folder whose size is what's inside it. Sizes in GB.
  // Days since each last changed, made up from its name so it stays the same.
  const when = (n) => now - ([...n].reduce((a, c) => (a * 31 + c.charCodeAt(0)) % 997, 7) % 420) * day;
  const F = (n, gb) => ({ n, s: Math.round(gb * GB), f: 1, file: true, m: when(n) });
  function D(n, kids, opts = {}) {
    const k = kids.slice().sort((a, b) => b.s - a.s);
    const l = Math.round((opts.l || 0) * GB);
    const r = Math.round((opts.r || 0) * GB);
    const files = opts.files || 0;
    return {
      n, k,
      s: k.reduce((a, c) => a + c.s, 0) + l + r,
      f: k.reduce((a, c) => a + c.f, 0) + files,
      m: Math.max(...k.map((c) => c.m || 0)),
      ...(l ? { l, lc: opts.lc || 120 } : {}),
      ...(r ? { r, rc: opts.rc || 300 } : {}),
    };
  }
  const leafDir = (n, gb, files) => ({ n, s: Math.round(gb * GB), f: files || Math.round(gb * 900), m: when(n) });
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

// Example data for Fetch, Memory, Startup, Mic and camera, Pen drives and Settings.
window.BEGONE_DEMO_TOOLS = (() => {
  const now = Math.floor(Date.now() / 1000);
  const day = 86400;
  const MB = 1024 ** 2;
  const GB = 1024 ** 3;
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const home = "C:\\Users\\you";

  const files = [
    ["Resume 2026.pdf", `${home}\\Documents`, "document", 182000, 3],
    ["resume-old.docx", `${home}\\Documents\\Old`, "document", 41000, 400],
    ["Notes", `${home}\\Documents`, "folder", null, 2],
    ["notepad.exe", "C:\\Windows\\System32", "program", 360000, 90],
    ["notepad++.exe", "C:\\Program Files\\Notepad++", "program", 6400000, 40],
    ["notes-gate-maths.md", `${home}\\Documents\\GATE`, "code", 12000, 1],
    ["Begone", `${home}\\Projects`, "folder", null, 0],
    ["main.rs", `${home}\\Projects\\Begone\\crates\\begone-cli\\src`, "code", 9100, 0],
    ["IMG_2041.jpg", `${home}\\Pictures\\Goa`, "picture", 4200000, 120],
    ["Interstellar (2014).mkv", "D:\\Movies", "video", 4.1 * GB, 300],
    ["setup.exe", `${home}\\Downloads`, "program", 88 * MB, 60],
    ["NER paper draft.docx", `${home}\\Documents\\NER`, "document", 380000, 2],
  ].map(([name, folder, kind, size, d]) => ({ name, folder, path: `${folder}\\${name}`, dir: kind === "folder", kind, size, modified: now - d * day }));
  const apps = [
    { name: "Notepad", id: "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App" },
    { name: "Notepad++", id: "{6D809377}\\Notepad++\\notepad++.exe" },
    { name: "Visual Studio Code", id: "Microsoft.VisualStudioCode" },
    { name: "Spotify", id: "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify" },
    { name: "Steam", id: "Valve.Steam" },
  ];
  const KIND = { folders: "folder", documents: "document", pictures: "picture", media: "media", videos: "video", audio: "audio", programs: "program", code: "code" };
  let status = { state: "building", method: "fileTable", files: 0, drives: ["C:", "D:"], apps: 0, buildMs: 0, live: false, builtAt: 0, error: null };

  const demoEfficient = new Set();
  const mem = () => {
    const j = () => 0.9 + Math.random() * 0.2;
    const a = (key, name, path, b, cpu, windows, group, usage, flag, extra = {}) => {
      const pids = extra.pids || [1000 + key.length];
      const size = Math.round(b * MB * j());
      const parts = pids.map((_, i) => 1 / (i + 1.4));
      const sum = parts.reduce((x, y) => x + y, 0);
      return {
      procs: pids.map((pid, i) => ({ pid: pid + 4000, name: path.split("\\").pop(), bytes: Math.round((size * parts[i]) / sum), cpu: i ? 0 : cpu })),
      key, name, path, pids: pids.map((p) => p + 4000), bytes: size, cpu: cpu * j(), windows, group, usage, flag, protected: group === "windows", hiddenInfo: false,
      cpuAvg: cpu, hog: extra.hog || null, efficient: demoEfficient.has(key),
      };
    };
    const apps = [
      a("chrome", "Google Chrome", "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", 2140, 3.2, 2, "app", { runs: 900, focusCount: 2000, focusMs: 9e8, lastRun: now - 60 }, null, { pids: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] }),
      a("code", "Visual Studio Code", `${home}\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe`, 980, 1.1, 1, "app", { runs: 300, focusCount: 500, focusMs: 4e8, lastRun: now - 600 }, null, { pids: [21, 22, 23, 24, 25] }),
      a("discord", "Discord", `${home}\\AppData\\Local\\Discord\\app-1.0.9180\\Discord.exe`, 420, 0.4, 1, "app", { runs: 80, focusCount: 90, focusMs: 4e7, lastRun: now - 3 * 3600 }, null),
      a("ccx", "Creative Cloud", "C:\\Program Files\\Adobe\\Adobe Creative Cloud Experience\\CCXProcess.exe", 310, 0.0, 0, "background", { runs: 2, focusCount: 1, focusMs: 9e4, lastRun: now - 74 * day }, "Running in the background. You last opened it 74 days ago."),
      a("armoury", "ArmouryCrate", "C:\\Program Files\\ASUS\\ARMOURY CRATE Service\\ArmouryCrate.Service.exe", 190, 0.2, 0, "background", null, "Running in the background. Windows has no record of you opening it."),
      a("edgeupd", "Microsoft Edge (in the background)", "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe", 240, 0.0, 0, "background", { runs: 3, focusCount: 0, focusMs: 0, lastRun: null }, "Running in the background. You've never had it open."),
      a("onedrive", "OneDrive", `${home}\\AppData\\Local\\Microsoft\\OneDrive\\OneDrive.exe`, 160, 0.3, 0, "background", { runs: 40, focusCount: 12, focusMs: 2e6, lastRun: now - 2 * day }, null),
      a("indexer", "Backup Helper", "C:\\Program Files\\BackupHelper\\bhsync.exe", 140, 14.2, 0, "background", { runs: 12, focusCount: 4, focusMs: 1e6, lastRun: now - 9 * day }, null, { hog: demoEfficient.has("indexer") ? null : "Keeping the processor busy in the background, about 14% of it on average. That costs battery and makes the fan run." }),
      a("nvcontainer", "NVIDIA Container", "C:\\Program Files\\NVIDIA Corporation\\NvContainer\\nvcontainer.exe", 90, 0.1, 0, "background", null, "Running in the background. Windows has no record of you opening it."),
      a("dwm", "Desktop Window Manager", "C:\\Windows\\System32\\dwm.exe", 140, 1.2, 0, "windows", null, null),
      a("explorer", "Windows Explorer", "C:\\Windows\\explorer.exe", 180, 0.4, 3, "windows", null, null),
      a("defender", "Microsoft Defender", "C:\\ProgramData\\Microsoft\\Windows Defender\\Platform\\MsMpEng.exe", 260, 0.6, 0, "windows", null, null),
    ];
    const total = 16 * GB;
    const used = 11.2 * GB * j();
    return { total, available: total - used, load: Math.round((100 * used) / total), apps, processes: 241, micros: 9100, onBattery: true, battery: 46 };
  };

  const startup = [
    { id: "run|HKCU|Run|Discord", name: "Discord", command: `"${home}\\AppData\\Local\\Discord\\Update.exe" --processStart Discord.exe`, exe: `${home}\\AppData\\Local\\Discord\\Update.exe`, kind: "run", inSettings: true, allUsers: false, enabled: true, canChange: true, location: "Your sign-in list (Run)", missing: false },
    { id: "run|HKCU|Run|Spotify", name: "Spotify", command: `"${home}\\AppData\\Roaming\\Spotify\\Spotify.exe" --autostart --minimized`, exe: `${home}\\AppData\\Roaming\\Spotify\\Spotify.exe`, kind: "run", inSettings: true, allUsers: false, enabled: false, canChange: true, location: "Your sign-in list (Run)", missing: false },
    { id: "run|HKCU|Run|OneDrive", name: "OneDrive", command: `"${home}\\AppData\\Local\\Microsoft\\OneDrive\\OneDrive.exe" /background`, exe: `${home}\\AppData\\Local\\Microsoft\\OneDrive\\OneDrive.exe`, kind: "run", inSettings: true, allUsers: false, enabled: true, canChange: true, location: "Your sign-in list (Run)", missing: false },
    { id: "folder|user|OldTool.lnk", name: "OldTool", command: "C:\\Program Files\\OldTool\\tool.exe", exe: "C:\\Program Files\\OldTool\\tool.exe", kind: "folder", inSettings: true, allUsers: false, enabled: true, canChange: true, location: "Just for you", missing: true },
    { id: "task|\\|AdobeGCInvoker-1.0", name: "AdobeGCInvoker-1.0", command: "\"C:\\Program Files (x86)\\Common Files\\Adobe\\AdobeGCClient\\AGCInvokerUtility.exe\"", exe: "C:\\Program Files (x86)\\Common Files\\Adobe\\AdobeGCClient\\AGCInvokerUtility.exe", kind: "task", inSettings: false, allUsers: true, enabled: true, canChange: true, location: "Runs when you sign in", missing: false },
    { id: "task|\\|MicrosoftEdgeUpdateTaskMachineCore", name: "Microsoft Edge Update", command: "\"C:\\Program Files (x86)\\Microsoft\\EdgeUpdate\\MicrosoftEdgeUpdate.exe\" /c", exe: "C:\\Program Files (x86)\\Microsoft\\EdgeUpdate\\MicrosoftEdgeUpdate.exe", kind: "task", inSettings: false, allUsers: true, enabled: true, canChange: true, location: "Runs when Windows starts", missing: false },
    { id: "service|ArmouryCrateService", name: "ARMOURY CRATE Service", command: "\"C:\\Program Files\\ASUS\\ARMOURY CRATE Service\\ArmouryCrate.Service.exe\"", exe: "C:\\Program Files\\ASUS\\ARMOURY CRATE Service\\ArmouryCrate.Service.exe", kind: "service", inSettings: false, allUsers: true, enabled: true, canChange: true, location: "Service, starts with Windows", missing: false },
    { id: "service|NVDisplay.ContainerLocalSystem", name: "NVIDIA Display Container LS", command: "\"C:\\Program Files\\NVIDIA Corporation\\Display.NvContainer\\NVDisplay.Container.exe\"", exe: "C:\\Program Files\\NVIDIA Corporation\\NvContainer\\nvcontainer.exe", kind: "service", inSettings: false, allUsers: true, enabled: true, canChange: true, location: "Service, starts with Windows", missing: false },
    { id: "run|HKLM|Run|SecurityHealth", name: "Windows Security notification icon", command: "%windir%\\system32\\SecurityHealthSystray.exe", exe: "C:\\Windows\\System32\\SecurityHealthSystray.exe", kind: "run", inSettings: true, allUsers: true, enabled: true, canChange: false, location: "Everyone's sign-in list (Run)", missing: false },
  ];

  let devices = [
    { id: "microphone", name: "Microphone", allowed: true, machineBlocked: false, desktopAllowed: true, apps: [
      { id: "Microsoft.WindowsSoundRecorder_8wekyb3d8bbwe", name: "Sound Recorder", path: null, appId: null, gone: false, desktop: false, allowed: true, inUse: false, lastStart: now - 9 * day, lastStop: now - 9 * day },
      { id: "MicrosoftTeams_8wekyb3d8bbwe", name: "Microsoft Teams", path: null, appId: null, gone: false, desktop: false, allowed: false, inUse: false, lastStart: now - 40 * day, lastStop: now - 40 * day },
      { id: "C:#Users#you#AppData#Local#Discord#app-1.0.9180#Discord.exe", name: "Discord", path: `${home}\\AppData\\Local\\Discord\\app-1.0.9180\\Discord.exe`, appId: null, gone: false, desktop: true, allowed: true, inUse: true, lastStart: now - 600, lastStop: null },
      { id: "C:#Program Files#Google#Chrome#Application#chrome.exe", name: "Chrome", path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", appId: null, gone: false, desktop: true, allowed: true, inUse: false, lastStart: now - 2 * day, lastStop: now - 2 * day },
      { id: "C:#Users#you#AppData#Roaming#Zoom#bin#Zoom.exe", name: "Zoom", path: `${home}\\AppData\\Roaming\\Zoom\\bin\\Zoom.exe`, appId: null, gone: false, desktop: true, allowed: true, inUse: false, lastStart: now - 21 * day, lastStop: now - 21 * day },
    ] },
    { id: "webcam", name: "Camera", allowed: true, machineBlocked: false, desktopAllowed: true, apps: [
      { id: "Microsoft.WindowsCamera_8wekyb3d8bbwe", name: "Windows Camera", path: null, appId: null, gone: false, desktop: false, allowed: true, inUse: false, lastStart: now - 30 * day, lastStop: now - 30 * day },
      { id: "C:#Users#you#AppData#Roaming#Zoom#bin#Zoom.exe", name: "Zoom", path: `${home}\\AppData\\Roaming\\Zoom\\bin\\Zoom.exe`, appId: null, gone: false, desktop: true, allowed: true, inUse: false, lastStart: now - 21 * day, lastStop: now - 21 * day },
    ] },
    { id: "location", name: "Location", allowed: true, machineBlocked: false, desktopAllowed: true, apps: [
      { id: "Microsoft.WindowsMaps_8wekyb3d8bbwe", name: "Windows Maps", path: null, appId: null, gone: false, desktop: false, allowed: true, inUse: false, lastStart: now - 3 * day, lastStop: now - 3 * day },
      { id: "Microsoft.BingWeather_8wekyb3d8bbwe", name: "Weather", path: null, appId: null, gone: false, desktop: false, allowed: true, inUse: false, lastStart: now - 5 * 3600, lastStop: now - 5 * 3600 },
      { id: "C:#Program Files#Google#Chrome#Application#chrome.exe", name: "Chrome", path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", appId: null, gone: false, desktop: true, allowed: true, inUse: true, lastStart: now - 300, lastStop: null },
    ] },
  ];

  let disks = [
    { number: 1, name: "SanDisk Ultra", uniqueId: "USB1", size: 31037849600, bus: "USB", style: "MBR", health: "Healthy", readOnly: false, offline: false, volumes: [{ letter: "E", label: "SANDISK", fs: "FAT32", size: 31000000000, free: 21400000000 }], allowed: true, refused: null, needsRepair: false },
    { number: 2, name: "Generic Mass Storage", uniqueId: "USB2", size: 15728640000, bus: "USB", style: "RAW", health: "Healthy", readOnly: false, offline: false, volumes: [], allowed: true, refused: null, needsRepair: true },
  ];

  const calls = {
    search_start: async () => {
      if (status.state !== "building") return status;
      (async () => {
        for (let i = 1; i <= 8; i += 1) { await wait(150); status = { ...status, files: 180000 * i }; }
        status = { ...status, state: "ready", files: 1483211, apps: apps.length, buildMs: 2140, live: true, builtAt: now };
      })();
      return status;
    },
    search_status: async () => status,
    search_query: async ({ query, kind }) => {
      const q = query.toLowerCase();
      const hits = files.filter((f) => f.name.toLowerCase().includes(q) && (kind === "all" || f.kind === KIND[kind]));
      return { query, apps: kind === "all" ? apps.filter((a) => a.name.toLowerCase().includes(q)).slice(0, 6) : [], hits, total: hits.length, micros: 2400 + Math.round(Math.random() * 900) };
    },
    search_inside: async ({ folder, query }) => {
      const q = query.toLowerCase();
      const here = files.filter((f) => f.folder === folder)
        .concat(["Archive", "Shared"].map((n) => ({ name: n, folder, path: `${folder}\\${n}`, dir: true, kind: "folder", size: null, modified: now - 9 * day })))
        .filter((f) => f.name.toLowerCase().includes(q)).sort((a, b) => b.dir - a.dir);
      return { query, apps: [], hits: here, total: here.length, micros: 700 };
    },
    open_web: async () => { throw new Error("The browser opens from the Begone app on Windows."); },
    open_path: async () => { throw new Error("Files open from the Begone app on Windows."); },
    open_app: async () => { throw new Error("Apps open from the Begone app on Windows."); },
    memory_snapshot: async () => mem(),
    memory_end: async () => { await wait(300); return 1; },
    memory_efficiency: async ({ key, on }) => { await wait(200); if (on) demoEfficient.add(key); else demoEfficient.delete(key); return 1; },
    start_program: async () => {},
    startup_list: async () => { await wait(300); return structuredClone(startup); },
    startup_set: async ({ id, enabled }) => { const i = startup.find((x) => x.id === id); i.enabled = enabled; return structuredClone(i); },
    privacy_list: async () => structuredClone(devices),
    privacy_set: async ({ switch: s }) => {
      const d = devices.find((x) => x.id === s.device);
      if (s.target === "device") d.allowed = s.allow;
      else if (s.target === "desktop") d.desktopAllowed = s.allow;
      else d.apps.find((a) => a.id === s.target).allowed = s.allow;
      return structuredClone(devices);
    },
    usb_list: async () => { await wait(400); return structuredClone(disks); },
    usb_format: async () => { throw new Error("Formatting works in the Begone app on Windows, as administrator."); },
    storage_info: async () => [
      { id: "scans", bytes: 2.4 * MB }, { id: "search", bytes: 96 * MB }, { id: "webview", bytes: 18.3 * MB }, { id: "changes", bytes: 3100 }, { id: "prefs", bytes: 214 },
    ],
    storage_clear: async () => {},
    update_check: async () => {
      await wait(700);
      return { current: "0.3.0", latest: "0.4.0", newer: true, notes: "Fetch finds apps by their short names.\nMemory groups an app's helpers together.\nPen drives: faster repair.", published: now - 2 * day, size: 9.6 * MB, page: "https://github.com" };
    },
    update_install: async () => { throw new Error("Updates install in the Begone app on Windows."); },
  };
  return { calls };
})();
