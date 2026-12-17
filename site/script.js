// Begone landing page. Plain script, no libraries.
// Every folder, file and number in here is an example for the page, written in
// the same words the app uses. Nothing on the visitor's PC is read or touched.
(() => {
  const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  const $ = (s, el = document) => el.querySelector(s);
  const $$ = (s, el = document) => [...el.querySelectorAll(s)];
  const el = (tag, cls, text) => {
    const n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = text;
    return n;
  };

  const KINDS = {
    leftover: { name: 'Leftover', c: 'var(--leftover)' },
    cache: { name: 'Cache', c: 'var(--cache)' },
    shader: { name: 'Shader cache', c: 'var(--cache)' },
    logs: { name: 'Logs', c: 'var(--logs)' },
    crash: { name: 'Crash reports', c: 'var(--logs)' },
    temp: { name: 'Temporary files', c: 'var(--temp)' },
    unused: { name: 'Unused app', c: 'var(--unused)' },
    never: { name: 'Never suggested', c: 'var(--never)' },
  };

  const U = 'C:\\Users\\you\\';
  const FOLDERS = {
    oldgame: { label: 'OldGame', path: U + 'AppData\\Local\\OldGame', kind: 'leftover', gb: 2.3, conf: 85,
      reason: 'No installed app matches “OldGame”. Nothing inside has changed in 1 year 4 months. 2.3 GB in 412 files.' },
    discord: { label: 'discord\\Cache', path: U + 'AppData\\Roaming\\discord\\Cache', kind: 'cache', gb: 1.1, conf: 93,
      reason: 'Cache for “Discord”: 1.1 GB in 9,214 files, newest change 2 days ago. The app rebuilds it when needed, so the first launch afterwards may be a little slower.' },
    dx: { label: 'NVIDIA\\DXCache', path: U + 'AppData\\Local\\NVIDIA\\DXCache', kind: 'shader', gb: 0.84, conf: 90,
      reason: 'Shader cache for “NVIDIA”: 840 MB in 312 files, newest change 3 days ago. Games and drivers rebuild shaders on the next launch; expect a short stutter the first time.' },
    installer: { label: 'Windows\\Installer', path: 'C:\\Windows\\Installer', kind: 'never',
      reason: 'Installer folders are never suggested, whatever their size.' },
    oldshooter: { label: 'My Games\\OldShooter', path: U + 'Documents\\My Games\\OldShooter', kind: 'leftover', gb: 0.096, conf: 75,
      reason: 'No installed app matches “OldShooter”. Nothing inside has changed in 2 years 1 month. 96 MB in 40 files.',
      warn: 'It may hold saved games or other files you made. Look inside before moving it.' },
    logs: { label: 'SomeLauncher\\logs', path: U + 'AppData\\Roaming\\SomeLauncher\\logs', kind: 'logs', gb: 0.22, conf: 88,
      reason: 'Log files for “SomeLauncher”: 220 MB in 1,140 files, newest change 1 day ago. Logs only matter when you are troubleshooting this app.' },
    somegame: { label: 'common\\SomeGame', path: 'C:\\Program Files (x86)\\Steam\\steamapps\\common\\SomeGame', kind: 'unused', gb: 38, conf: 74,
      reason: 'You last opened “SomeGame” 1 year 2 months ago, from Steam’s last-played record. It takes 38.0 GB, including 1.2 GB of its data in AppData and similar folders.',
      warn: 'Uninstall it from Steam. Saves synced to Steam Cloud stay online if the game supports it.',
      hint: 'Begone suggests uninstalling it from Steam.' },
    temp: { label: 'Local\\Temp', path: U + 'AppData\\Local\\Temp', kind: 'temp', gb: 3.6, conf: 90,
      reason: 'Temporary files older than a week: 3.6 GB in 18,402 files. Windows Storage Sense can clear these now; Begone will clear them file by file in a later version.',
      hint: 'Clear these with Storage Sense for now.' },
    store: { label: 'Packages\\SomeStoreApp', path: U + 'AppData\\Local\\Packages\\SomeStoreApp_8wekyb3d8bbwe', kind: 'leftover', gb: 0.31, conf: 80,
      reason: 'No installed app matches “SomeStoreApp”. Nothing inside has changed in 8 months. 310 MB in 1,204 files. It belongs to the Store package “SomeStoreApp”, which is not installed for you any more.' },
    pip: { label: 'pip\\cache', path: U + 'AppData\\Local\\pip\\cache', kind: 'cache', gb: 1.6, conf: 91,
      reason: 'Cache for “pip”: 1.6 GB in 3,120 files, newest change 6 days ago. The app rebuilds it when needed, so the first launch afterwards may be a little slower.' },
    crash: { label: 'SomeEditor\\crashpad', path: U + 'AppData\\Local\\SomeEditor\\crashpad', kind: 'crash', gb: 0.46, conf: 89,
      reason: 'Crash reports for “SomeEditor”: 460 MB in 58 files, newest change 5 months ago. Crash reports only matter if you plan to send them to the developer.' },
    office: { label: 'Microsoft Office', path: 'C:\\Program Files\\Microsoft Office', kind: 'never',
      reason: 'Microsoft folders are never suggested, whatever their size.' },
    code: { label: 'Code\\CachedData', path: U + 'AppData\\Roaming\\Code\\CachedData', kind: 'cache', gb: 0.54, conf: 92,
      reason: 'Cache for “Visual Studio Code”: 540 MB in 2,310 files, newest change 1 day ago. The app rebuilds it when needed, so the first launch afterwards may be a little slower.' },
    driverstore: { label: 'System32\\DriverStore', path: 'C:\\Windows\\System32\\DriverStore', kind: 'never',
      reason: 'Windows and driver folders are never suggested, whatever their size.' },
  };

  const gbText = gb => gb >= 1 ? gb.toFixed(1) + ' GB' : Math.round(gb * 1000) + ' MB';

  /* ---------------- Hero: interactive Begone desktop app window ---------------- */
  (() => {
    const appWin = $('#app-window');
    const folderListEl = $('#aw-folder-list');
    if (!appWin || !folderListEl) return;

    const INITIAL_FOLDERS = [
      {
        id: 'oldgame',
        name: 'OldGame',
        path: 'C:\\Users\\you\\AppData\\Local\\OldGame',
        category: 'Leftover',
        tone: 'amber',
        sizeMB: 2300,
        sizeLabel: '2.30 GB',
        confidence: 85,
        verdict: 'No installed app matches “OldGame”. Nothing inside has changed in 1 year 4 months. 2.30 GB across 412 files.'
      },
      {
        id: 'dxcache',
        name: 'NVIDIA\\DXCache',
        path: 'C:\\Users\\you\\AppData\\Local\\NVIDIA\\DXCache',
        category: 'Cache',
        tone: 'teal',
        sizeMB: 840,
        sizeLabel: '840 MB',
        confidence: 98,
        verdict: 'Compiled DirectX shader cache. NVIDIA automatically rebuilds shaders on next launch.'
      },
      {
        id: 'codedata',
        name: 'Code\\CachedData',
        path: 'C:\\Users\\you\\AppData\\Roaming\\Code\\CachedData',
        category: 'Cache',
        tone: 'teal',
        sizeMB: 540,
        sizeLabel: '540 MB',
        confidence: 96,
        verdict: 'Old VS Code V8 bytecode caches from previous versions that are no longer loaded.'
      },
      {
        id: 'crashpad',
        name: 'SomeEditor\\crashpad',
        path: 'C:\\Users\\you\\AppData\\Local\\SomeEditor\\crashpad',
        category: 'Crash logs',
        tone: 'teal',
        sizeMB: 460,
        sizeLabel: '460 MB',
        confidence: 99,
        verdict: '19 crash dump reports from older sessions. Safe to clear; does not affect projects.'
      },
      {
        id: 'storeapp',
        name: 'Packages\\SomeStoreApp',
        path: 'C:\\Users\\you\\AppData\\Local\\Packages\\SomeStoreApp',
        category: 'Leftover',
        tone: 'amber',
        sizeMB: 310,
        sizeLabel: '310 MB',
        confidence: 88,
        verdict: 'Store package data left behind after the app was removed 9 months ago.'
      },
      {
        id: 'steamshader',
        name: 'Steam\\steamapps\\shadercache',
        path: 'C:\\Program Files (x86)\\Steam\\steamapps\\shadercache',
        category: 'Cache',
        tone: 'teal',
        sizeMB: 1420,
        sizeLabel: '1.42 GB',
        confidence: 97,
        verdict: 'Pre-compiled Vulkan and DirectX shaders for uninstalled or updated Steam titles.'
      },
      {
        id: 'chromecache',
        name: 'Google\\Chrome\\User Data\\Default\\Cache',
        path: 'C:\\Users\\you\\AppData\\Local\\Google\\Chrome\\User Data\\Default\\Cache',
        category: 'Cache',
        tone: 'teal',
        sizeMB: 690,
        sizeLabel: '690 MB',
        confidence: 99,
        verdict: 'Temporary web images and scripts cached by Chrome. Rebuilds automatically.'
      },
      {
        id: 'discordcache',
        name: 'Discord\\Cache\\Cache_Data',
        path: 'C:\\Users\\you\\AppData\\Roaming\\Discord\\Cache\\Cache_Data',
        category: 'Cache',
        tone: 'teal',
        sizeMB: 415,
        sizeLabel: '415 MB',
        confidence: 99,
        verdict: 'Cached images, avatars, and media previews from Discord channels.'
      },
      {
        id: 'installercache',
        name: 'Temp\\InstallerCache',
        path: 'C:\\Users\\you\\AppData\\Local\\Temp\\InstallerCache',
        category: 'Temp',
        tone: 'amber',
        sizeMB: 1180,
        sizeLabel: '1.18 GB',
        confidence: 95,
        verdict: 'Extracted MSI and setup files left behind by completed software installers.'
      },
      {
        id: 'npmcache',
        name: 'npm-cache\\_cacache',
        path: 'C:\\Users\\you\\AppData\\Local\\npm-cache\\_cacache',
        category: 'Build cache',
        tone: 'teal',
        sizeMB: 920,
        sizeLabel: '920 MB',
        confidence: 97,
        verdict: 'Downloaded Node.js package tarballs cached locally by npm.'
      },
      {
        id: 'cargocache',
        name: 'cargo\\registry\\cache',
        path: 'C:\\Users\\you\\.cargo\\registry\\cache',
        category: 'Build cache',
        tone: 'teal',
        sizeMB: 640,
        sizeLabel: '640 MB',
        confidence: 94,
        verdict: 'Compressed Rust crate archives. Cargo re-downloads any needed crate on build.'
      },
      {
        id: 'adobecache',
        name: 'Adobe\\Common\\Media Cache Files',
        path: 'C:\\Users\\you\\AppData\\Roaming\\Adobe\\Common\\Media Cache Files',
        category: 'Cache',
        tone: 'teal',
        sizeMB: 1850,
        sizeLabel: '1.85 GB',
        confidence: 96,
        verdict: 'Peak files and conformed audio previews from closed video timelines.'
      },
      {
        id: 'spotifydata',
        name: 'Spotify\\Data',
        path: 'C:\\Users\\you\\AppData\\Local\\Spotify\\Data',
        category: 'Cache',
        tone: 'teal',
        sizeMB: 510,
        sizeLabel: '510 MB',
        confidence: 98,
        verdict: 'Offline stream cache for recently played tracks. Does not remove playlists.'
      },
      {
        id: 'crashdumps',
        name: 'Local\\Temp\\CrashDumps',
        path: 'C:\\Users\\you\\AppData\\Local\\Temp\\CrashDumps',
        category: 'Crash logs',
        tone: 'teal',
        sizeMB: 380,
        sizeLabel: '380 MB',
        confidence: 99,
        verdict: 'Windows application crash memory dumps older than 60 days.'
      }
    ];

    let activeIds = INITIAL_FOLDERS.map(f => f.id);
    let heldIds = [];
    let selectedId = null;
    let searchQuery = '';
    let showAllDefault = false;
    let isScanning = false;
    let isSweepingAll = false;

    const indexHintEl = $('#aw-index-hint');
    const indexHintTextEl = $('#aw-index-hint-text');
    const showAllBtn = $('#aw-show-all');
    const emptySearchEl = $('#aw-empty-search');
    const emptyQueryEl = $('#aw-empty-query');
    const clearDriveEl = $('#aw-clear-drive');
    const clearGbEl = $('#aw-clear-gb');
    const searchInput = $('#aw-search-input');
    const inputClearBtn = $('#aw-input-clear');
    const searchCountEl = $('#aw-search-count');
    const searchLatencyEl = $('#aw-search-latency');
    const scanBeamEl = $('#aw-scan-beam');
    const metricSpeedEl = $('#metric-speed');
    const metricFilesEl = $('#metric-files');
    const rescanBtn = $('#rescan-btn');
    const rescanIcon = $('#rescan-icon');
    const holdSummaryEl = $('#aw-hold-summary');
    const restoreAllBtn = $('#aw-restore-all');
    const restoreExampleBtn = $('#aw-restore-example');
    const sweepAllBtn = $('#aw-sweep-all');
    const clearSearchBtn = $('#aw-clear-search');
    const heroTryBtn = $('#hero-try-btn');

    function escapeHtml(str) {
      return str
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;');
    }

    function escapeRegex(str) {
      return str.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    }

    function highlightMatches(text, tokens) {
      const safe = escapeHtml(text);
      if (!tokens || !tokens.length) return safe;
      const pattern = tokens.map(escapeRegex).join('|');
      if (!pattern) return safe;
      return safe.replace(new RegExp(`(${pattern})`, 'gi'), '<mark class="aw-search-match">$1</mark>');
    }

    function formatSize(totalMB) {
      if (totalMB <= 0) return '0 B';
      if (totalMB >= 1000) return `${(totalMB / 1000).toFixed(2)} GB`;
      return `${totalMB} MB`;
    }

    function updateFooterMetrics() {
      const remainingMB = INITIAL_FOLDERS
        .filter(f => activeIds.includes(f.id))
        .reduce((sum, f) => sum + f.sizeMB, 0);

      const heldMB = INITIAL_FOLDERS
        .filter(f => heldIds.includes(f.id))
        .reduce((sum, f) => sum + f.sizeMB, 0);

      if (!heldIds.length) {
        holdSummaryEl.textContent = '0 B · Reversible';
        restoreAllBtn.hidden = true;
      } else {
        holdSummaryEl.textContent = `${formatSize(heldMB)} · Reversible`;
        restoreAllBtn.hidden = false;
      }

      clearGbEl.textContent = formatSize(heldMB);

      if (!activeIds.length) {
        sweepAllBtn.disabled = true;
        sweepAllBtn.textContent = 'All clear';
      } else {
        sweepAllBtn.disabled = false;
        sweepAllBtn.textContent = `Sweep all safe (${formatSize(remainingMB)})`;
      }
    }

    function renderList() {
      const t0 = performance.now();
      const rawQuery = searchQuery.trim();
      const tokens = rawQuery ? rawQuery.toLowerCase().split(/\s+/).filter(Boolean) : [];

      inputClearBtn.hidden = rawQuery.length === 0;

      const activeFolders = INITIAL_FOLDERS.filter(f => activeIds.includes(f.id));
      const matchedFolders = activeFolders.filter(f => {
        if (!tokens.length) return true;
        const haystack = `${f.name} ${f.path} ${f.category} ${f.verdict}`.toLowerCase();
        return tokens.every(tok => haystack.includes(tok));
      });

      const elapsedMs = Math.max(0.1, performance.now() - t0);
      searchLatencyEl.textContent = `${elapsedMs.toFixed(1)} ms`;

      if (tokens.length) {
        searchCountEl.textContent = matchedFolders.length === 1 ? '1 match' : `${matchedFolders.length} matches`;
      } else {
        searchCountEl.textContent = `${activeFolders.length} indexed`;
      }

      folderListEl.innerHTML = '';

      if (!activeIds.length) {
        emptySearchEl.hidden = true;
        indexHintEl.hidden = true;
        clearDriveEl.hidden = false;
        updateFooterMetrics();
        return;
      }

      clearDriveEl.hidden = true;

      if (!matchedFolders.length) {
        emptyQueryEl.textContent = `“${rawQuery}”`;
        emptySearchEl.hidden = false;
        indexHintEl.hidden = true;
        updateFooterMetrics();
        return;
      }

      emptySearchEl.hidden = true;

      const limitDefault = !tokens.length && !showAllDefault && matchedFolders.length > 4;
      const visibleFolders = limitDefault ? matchedFolders.slice(0, 4) : matchedFolders;

      if (!tokens.length && matchedFolders.length > 4) {
        indexHintEl.hidden = false;
        if (showAllDefault) {
          indexHintTextEl.textContent = `Showing all ${matchedFolders.length} indexed folders`;
          showAllBtn.textContent = 'Show top 4';
        } else {
          indexHintTextEl.textContent = `Showing 4 of ${matchedFolders.length} indexed · Search to filter all`;
          showAllBtn.textContent = 'Show all';
        }
      } else {
        indexHintEl.hidden = true;
      }

      visibleFolders.forEach(folder => {
        const isSelected = selectedId === folder.id;
        const isAmber = folder.tone === 'amber';
        const toneClass = isAmber ? 'is-amber' : 'is-teal';

        const itemEl = document.createElement('div');
        itemEl.className = `aw-folder-item${isSelected ? ' is-selected' : ''}`;
        itemEl.dataset.id = folder.id;

        const displayName = highlightMatches(folder.name, tokens);
        const displayPath = highlightMatches(folder.path, tokens);

        itemEl.innerHTML = `
          <button type="button" class="aw-folder-trigger" aria-expanded="${isSelected}">
            <div class="aw-row-left">
              <span class="aw-row-dot ${toneClass}" aria-hidden="true"></span>
              <div class="aw-row-info">
                <div class="aw-row-title-line">
                  <span class="aw-row-name">${displayName}</span>
                  <span class="aw-row-cat ${isAmber ? 'is-amber' : ''}">${escapeHtml(folder.category)}</span>
                </div>
                <div class="aw-row-path">${displayPath}</div>
              </div>
            </div>
            <div class="aw-row-right">
              <span class="aw-row-size">${folder.sizeLabel}</span>
              <svg class="aw-row-chevron" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <polyline points="6 9 12 15 18 9"></polyline>
              </svg>
            </div>
          </button>
          <div class="aw-verdict-panel">
            <div class="aw-verdict-inner">
              <div class="aw-verdict-content">
                <p class="aw-verdict-text">${escapeHtml(folder.verdict)}</p>
                <div class="aw-verdict-foot">
                  <div class="aw-conf">
                    <span class="aw-conf-label">How sure: <strong>${folder.confidence}%</strong></span>
                    <div class="aw-conf-track">
                      <div class="aw-conf-fill ${isAmber ? 'is-amber' : ''}" style="width: ${folder.confidence}%;"></div>
                    </div>
                  </div>
                  <button type="button" class="aw-hold-btn">
                    <span>Move to Safe Hold</span>
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                      <line x1="5" y1="12" x2="19" y2="12"></line>
                      <polyline points="12 5 19 12 12 19"></polyline>
                    </svg>
                  </button>
                </div>
              </div>
            </div>
          </div>
        `;

        itemEl.querySelector('.aw-folder-trigger').addEventListener('click', () => {
          selectedId = selectedId === folder.id ? null : folder.id;
          renderList();
        });

        itemEl.querySelector('.aw-hold-btn').addEventListener('click', e => {
          e.stopPropagation();
          moveToSafeHold(folder.id);
        });

        folderListEl.appendChild(itemEl);
      });

      updateFooterMetrics();
    }

    function moveToSafeHold(id) {
      const rowEl = folderListEl.querySelector(`.aw-folder-item[data-id="${id}"]`);
      const commit = () => {
        activeIds = activeIds.filter(item => item !== id);
        if (!heldIds.includes(id)) heldIds.push(id);
        if (selectedId === id) selectedId = null;
        renderList();
      };
      if (rowEl && !still) {
        rowEl.classList.add('sweeping-out');
        setTimeout(commit, 260);
      } else {
        commit();
      }
    }

    function sweepAllSafe() {
      if (isSweepingAll || !activeIds.length) return;
      isSweepingAll = true;
      selectedId = null;

      const commit = () => {
        activeIds.forEach(id => {
          if (!heldIds.includes(id)) heldIds.push(id);
        });
        activeIds = [];
        isSweepingAll = false;
        renderList();
      };

      const rows = Array.from(folderListEl.querySelectorAll('.aw-folder-item'));
      if (still || !rows.length) {
        commit();
        return;
      }

      rows.forEach((row, idx) => {
        setTimeout(() => row.classList.add('sweeping-out'), idx * 40);
      });
      setTimeout(commit, Math.min(rows.length * 40 + 260, 520));
    }

    function restoreAll(triggerScan = false) {
      activeIds = INITIAL_FOLDERS.map(f => f.id);
      heldIds = [];
      searchQuery = '';
      searchInput.value = '';
      selectedId = 'oldgame';
      renderList();
      if (triggerScan) runRustScan();
    }

    function runRustScan() {
      if (isScanning) return;
      isScanning = true;

      if (!activeIds.length) {
        activeIds = INITIAL_FOLDERS.map(f => f.id);
        heldIds = [];
        renderList();
      }

      if (still) {
        metricSpeedEl.textContent = '0.14s';
        metricFilesEl.textContent = '412,840 files';
        isScanning = false;
        if (!selectedId && activeIds.includes('oldgame') && !searchQuery.trim()) {
          selectedId = 'oldgame';
          renderList();
        }
        return;
      }

      rescanIcon.style.transform = 'rotate(-360deg)';
      setTimeout(() => { rescanIcon.style.transform = 'rotate(0deg)'; }, 500);

      scanBeamEl.classList.remove('scanning');
      void scanBeamEl.offsetWidth;
      scanBeamEl.classList.add('scanning');

      const rows = Array.from(folderListEl.querySelectorAll('.aw-folder-item'));
      rows.forEach((row, i) => {
        setTimeout(() => {
          row.classList.add('scan-flash');
          setTimeout(() => row.classList.remove('scan-flash'), 220);
        }, 90 + i * 75);
      });

      const duration = 620;
      const start = performance.now();

      function tick(now) {
        const p = Math.min((now - start) / duration, 1);
        const eased = 1 - Math.pow(1 - p, 3);
        metricSpeedEl.textContent = `${(eased * 0.14).toFixed(2)}s`;
        metricFilesEl.textContent = `${Math.round(eased * 412840).toLocaleString()} files`;

        if (p < 1) {
          requestAnimationFrame(tick);
        } else {
          metricSpeedEl.textContent = '0.14s';
          metricFilesEl.textContent = '412,840 files';
          isScanning = false;
          if (!selectedId && activeIds.includes('oldgame') && !searchQuery.trim()) {
            selectedId = 'oldgame';
            renderList();
          }
        }
      }

      requestAnimationFrame(tick);
    }

    function clearSearch(focusInput = true) {
      searchQuery = '';
      searchInput.value = '';
      renderList();
      if (focusInput) searchInput.focus();
    }

    searchInput.addEventListener('input', e => {
      searchQuery = e.target.value;
      renderList();
    });
    inputClearBtn.addEventListener('click', () => clearSearch(true));
    clearSearchBtn.addEventListener('click', () => clearSearch(true));

    showAllBtn.addEventListener('click', () => {
      showAllDefault = !showAllDefault;
      renderList();
    });

    $$('.aw-suggest-chip', appWin).forEach(chip => {
      chip.addEventListener('click', () => {
        const term = chip.dataset.suggest || '';
        searchQuery = term;
        searchInput.value = term;
        renderList();
        searchInput.focus();
      });
    });

    window.addEventListener('keydown', e => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        searchInput.focus();
        searchInput.select();
      } else if (e.key === '/' && document.activeElement !== searchInput && document.activeElement.tagName !== 'INPUT' && document.activeElement.tagName !== 'TEXTAREA') {
        e.preventDefault();
        searchInput.focus();
      } else if (e.key === 'Escape' && document.activeElement === searchInput) {
        if (searchInput.value) clearSearch(false);
        searchInput.blur();
      }
    });

    rescanBtn.addEventListener('click', runRustScan);
    sweepAllBtn.addEventListener('click', sweepAllSafe);
    restoreAllBtn.addEventListener('click', () => restoreAll(false));
    restoreExampleBtn.addEventListener('click', () => restoreAll(true));

    if (heroTryBtn) {
      heroTryBtn.addEventListener('click', () => {
        appWin.scrollIntoView({ behavior: still ? 'auto' : 'smooth', block: 'center' });
        runRustScan();
      });
    }

    renderList();
    setTimeout(runRustScan, still ? 0 : 250);
  })();

  /* ---------------- How it decides: the case file follows the steps ---------------- */
  (() => {
    const file = $('#case-file');
    const steps = $$('.steps li');
    if (!file || !steps.length || !('IntersectionObserver' in window)) return;
    file.dataset.step = '0';
    const io = new IntersectionObserver(entries => {
      entries.forEach(e => {
        if (!e.isIntersecting) return;
        steps.forEach(s => s.classList.toggle('on', s === e.target));
        file.dataset.step = e.target.dataset.step;
      });
    }, { rootMargin: '-45% 0px -45% 0px' });
    steps.forEach(s => io.observe(s));
  })();

  /* ---------------- Try it: findings and the holding area ---------------- */
  (() => {
    const list = $('#findings');
    const hold = $('#hold');
    if (!list || !hold) return;
    const holdList = $('#hold-list');
    const holdSum = $('#hold-sum');
    const holdEmpty = $('#hold-empty');
    const holdFoot = $('#hold-foot');
    const holdDone = $('#hold-done');
    const purge = $('#purge');
    const confirm = $('#confirm');
    const freeEl = $('#free-gb');
    const segApps = $('#seg-apps');
    const segHeld = $('#seg-held');
    const dbar = $('#dbar');

    const TOTAL = 476, APPS = 141, FREE = 64;
    const ORDER = ['oldgame', 'discord', 'somegame', 'temp'];
    const state = { held: [], deleted: 0, free: FREE };
    const cards = {};

    function makeCard(id) {
      const f = FOLDERS[id];
      const k = KINDS[f.kind];
      const c = el('article', 'fcard');
      c.style.setProperty('--c', k.c);
      c.dataset.id = id;
      const inner = el('div', 'in');
      const row = el('div', 'fc-row');
      const kind = el('span', 'kind', k.name);
      kind.style.setProperty('--c', k.c);
      row.append(kind, el('span', 'fc-size', gbText(f.gb)));
      inner.append(row, el('p', 'fc-path', f.path), el('p', 'fc-reason', f.reason));
      if (f.warn) inner.append(el('p', 'fc-warn', f.warn));
      const foot = el('div', 'fc-foot');
      const sure = el('span', 'sure', 'How sure ');
      const meter = el('span', 'meter');
      const bar = el('span');
      bar.style.setProperty('--v', f.conf + '%');
      bar.style.setProperty('--c', k.c);
      meter.append(bar);
      sure.append(meter, el('b', null, f.conf + '%'));
      foot.append(sure);
      if (f.hint) {
        foot.append(el('span', 'fc-hint', f.hint));
      } else {
        const b = el('button', 'btn btn-primary fc-remove', 'Remove');
        b.type = 'button';
        b.setAttribute('aria-label', 'Remove ' + f.label + ' to the holding area');
        b.addEventListener('click', () => remove(id));
        foot.append(b);
      }
      inner.append(foot);
      c.append(inner);
      return c;
    }

    function build() {
      list.replaceChildren();
      ORDER.forEach(id => { cards[id] = makeCard(id); list.append(cards[id]); });
    }

    const heldGb = () => state.held.reduce((s, id) => s + FOLDERS[id].gb, 0);

    function paintBar() {
      const held = heldGb();
      segApps.style.setProperty('--w', ((APPS - held - state.deleted) / TOTAL * 100).toFixed(3) + '%');
      segHeld.style.setProperty('--w', (held / TOTAL * 100).toFixed(3) + '%');
      segHeld.style.marginLeft = held ? '' : '0';
      dbar.setAttribute('aria-label', `Example drive, 476 GB, with ${state.free.toFixed(1)} GB free` + (held ? ` and ${gbText(held)} in the holding area.` : '.'));
    }

    function paintHold() {
      const n = state.held.length;
      const held = heldGb();
      holdSum.textContent = n ? `${n} ${n === 1 ? 'item' : 'items'}, ${gbText(held)}` : 'Empty';
      holdEmpty.hidden = n > 0;
      holdFoot.hidden = n === 0;
      purge.textContent = n ? `Delete for good (${gbText(held)})` : 'Delete for good';
      if (!n) { confirm.hidden = true; purge.hidden = false; }
      paintBar();
    }

    function holdRow(id) {
      const f = FOLDERS[id];
      const li = el('li');
      li.dataset.id = id;
      li.append(el('span', 'hl-name', f.label), el('span', 'hl-size', gbText(f.gb)));
      const back = el('button', 'hl-back', 'Put back');
      back.type = 'button';
      back.setAttribute('aria-label', 'Put back ' + f.label);
      back.addEventListener('click', () => restore(id));
      li.append(back);
      return li;
    }

    function fly(from, to, color, done) {
      const a = from.getBoundingClientRect();
      const b = to.getBoundingClientRect();
      const inView = b.top < window.innerHeight && b.bottom > 0;
      if (still || !inView) { done(); return; }
      const f = el('div', 'flyer');
      f.style.cssText = `left:${a.left}px;top:${a.top}px;width:${a.width}px;height:${a.height}px;--c:${color}`;
      document.body.append(f);
      const sx = Math.min(1, b.width / a.width);
      const tx = b.left - a.left;
      const ty = b.top + Math.min(b.height - 40, 60) - a.top;
      requestAnimationFrame(() => requestAnimationFrame(() => {
        f.style.transform = `translate(${tx}px, ${ty}px) scale(${sx}, ${36 / a.height})`;
        f.style.opacity = '0.2';
      }));
      setTimeout(() => { f.remove(); done(); }, 560);
    }

    function remove(id) {
      if (state.held.includes(id)) return;
      holdDone.textContent = '';
      const c = cards[id];
      fly(c, hold, KINDS[FOLDERS[id].kind].c, () => {
        state.held.push(id);
        holdList.append(holdRow(id));
        hold.classList.add('pulse');
        setTimeout(() => hold.classList.remove('pulse'), 500);
        paintHold();
      });
      c.classList.add('gone');
      c.setAttribute('aria-hidden', 'true');
      $$('button', c).forEach(b => b.tabIndex = -1);
      // move focus somewhere sensible
      const next = ORDER.map(x => cards[x]).find(x => !x.classList.contains('gone') && $('.fc-remove', x));
      if (next && document.activeElement && c.contains(document.activeElement)) $('.fc-remove', next).focus();
    }

    function restore(id) {
      state.held = state.held.filter(x => x !== id);
      const li = $(`li[data-id="${id}"]`, holdList);
      if (li) { li.classList.add('leaving'); setTimeout(() => li.remove(), still ? 0 : 340); }
      const c = cards[id];
      c.classList.remove('gone');
      c.removeAttribute('aria-hidden');
      $$('button', c).forEach(b => b.removeAttribute('tabindex'));
      paintHold();
    }

    function countTo(from, to) {
      if (still) { freeEl.textContent = to.toFixed(1) + ' GB'; return; }
      const t0 = performance.now(), dur = 1100;
      freeEl.classList.add('gain');
      const tick = now => {
        const p = Math.min(1, (now - t0) / dur);
        const e = 1 - Math.pow(1 - p, 3);
        freeEl.textContent = (from + (to - from) * e).toFixed(1) + ' GB';
        if (p < 1) requestAnimationFrame(tick);
        else setTimeout(() => freeEl.classList.remove('gain'), 1200);
      };
      requestAnimationFrame(tick);
    }

    purge.addEventListener('click', () => {
      const n = state.held.length;
      $('#confirm-q').textContent = `Delete ${n === 1 ? 'this item' : 'these ' + n + ' items'} for good? You can’t put ${n === 1 ? 'it' : 'them'} back after this.`;
      purge.hidden = true;
      confirm.hidden = false;
      $('#purge-no').focus();
    });
    $('#purge-no').addEventListener('click', () => { confirm.hidden = true; purge.hidden = false; purge.focus(); });
    $('#purge-yes').addEventListener('click', () => {
      const gb = heldGb();
      const before = state.free;
      state.deleted += gb;
      state.free = FREE + state.deleted;
      state.held = [];
      $$('li', holdList).forEach(li => li.classList.add('leaving'));
      setTimeout(() => holdList.replaceChildren(), still ? 0 : 340);
      paintHold();
      countTo(before, state.free);
      holdDone.textContent = `${gbText(gb)} is free again.`;
      $('#demo-reset').focus({ preventScroll: true });
    });
    $('#demo-reset').addEventListener('click', () => {
      state.held = []; state.deleted = 0; state.free = FREE;
      holdList.replaceChildren();
      holdDone.textContent = '';
      freeEl.textContent = FREE.toFixed(1) + ' GB';
      build();
      paintHold();
    });

    build();
    paintHold();
  })();

  /* ---------------- Fetch: search the example files ---------------- */
  (() => {
    const input = $('#fetch-q');
    const out = $('#results');
    if (!input || !out) return;

    const GROUPS = [
      ['app', 'Programs', 'var(--g-system)'],
      ['folder', 'Folders', 'var(--leftover)'],
      ['doc', 'Documents', 'var(--logs)'],
      ['pic', 'Pictures', 'var(--unused)'],
      ['code', 'Code', 'var(--cache)'],
    ];
    const FILES = [
      ['app', 'Notepad', 'Windows'], ['app', 'Visual Studio Code', 'Programs'], ['app', 'Discord', 'Programs'],
      ['app', 'Steam', 'Program Files (x86)'], ['app', 'OBS Studio', 'Program Files'], ['app', 'Spotify', 'Programs'],
      ['app', 'Calculator', 'Windows'], ['app', 'Paint', 'Windows'], ['app', 'Terminal', 'Windows'], ['app', 'Firefox', 'Program Files'],
      ['folder', 'Invoices 2026', 'D:\\Accounts'], ['folder', 'Screenshots', 'Pictures'], ['folder', 'Projects', 'C:\\Users\\you'],
      ['folder', 'Old photos', 'D:\\Backup'], ['folder', 'Notes', 'Documents'], ['folder', 'Steam', 'C:\\Program Files (x86)'],
      ['folder', 'Lecture slides', 'Documents\\College'],
      ['doc', 'invoice_march.pdf', 'Downloads'], ['doc', 'Invoice template.docx', 'Documents\\Work'],
      ['doc', 'Budget 2026.xlsx', 'Documents'], ['doc', 'Lease agreement.pdf', 'Documents\\Home'],
      ['doc', 'Meeting notes.docx', 'Desktop'], ['doc', 'Trip plan.pdf', 'Downloads'], ['doc', 'Tax receipts.pdf', 'Documents\\Home'],
      ['doc', 'Project report final v3.docx', 'Documents\\College'], ['doc', 'Week 4 slides.pptx', 'Downloads'],
      ['doc', 'Notes from the call.txt', 'Desktop'], ['doc', 'Resume.pdf', 'Documents'],
      ['pic', 'Screenshot 2026-12-02.png', 'Pictures\\Screenshots'], ['pic', 'Holiday beach.jpg', 'Pictures\\2025'],
      ['pic', 'Wallpaper aurora.jpg', 'Pictures'], ['pic', 'Profile photo.png', 'Pictures'],
      ['pic', 'Invoice scan.jpg', 'Downloads'], ['pic', 'Diagram draft.png', 'Desktop'], ['pic', 'Steam deck setup.jpg', 'Pictures'],
      ['code', 'app.js', 'Projects\\site'], ['code', 'index.html', 'Projects\\site'], ['code', 'styles.css', 'Projects\\site'],
      ['code', 'invoice_parser.py', 'Projects\\scripts'], ['code', 'notes.md', 'Projects\\site'], ['code', 'Cargo.toml', 'Projects\\tool'],
      ['code', 'main.rs', 'Projects\\tool\\src'],
    ];
    let filter = 'all';
    let typing = null;

    function render() {
      const q = input.value.trim().toLowerCase();
      out.replaceChildren();
      if (!q) {
        out.append(el('p', 'no-hit', 'Type a name, like invoice, notes or steam.'));
        return;
      }
      const hits = FILES
        .filter(([t, name]) => (filter === 'all' || t === filter) && name.toLowerCase().includes(q))
        .map(f => ({ f, starts: f[1].toLowerCase().startsWith(q) || f[1].toLowerCase().includes(' ' + q) }));
      if (!hits.length) {
        out.append(el('p', 'no-hit', `Nothing called “${input.value.trim()}” in the example files.`));
        return;
      }
      let shown = 0, i = 0;
      GROUPS.forEach(([t, title, color]) => {
        const g = hits.filter(h => h.f[0] === t).sort((a, b) => b.starts - a.starts);
        if (!g.length || shown >= 8) return;
        out.append(el('p', 'group', title));
        g.slice(0, Math.max(1, 8 - shown)).forEach(({ f: [type, name, where] }) => {
          const row = el('div', 'hit');
          row.style.setProperty('--i', i++);
          const ico = el('span', 'hit-ico' + (type === 'folder' ? ' folder' : ''));
          ico.style.setProperty('--ic', color);
          const n = el('span', 'hit-name');
          const at = name.toLowerCase().indexOf(q);
          n.append(name.slice(0, at), el('mark', null, name.slice(at, at + q.length)), name.slice(at + q.length));
          row.append(ico, n, el('span', 'hit-where', where));
          out.append(row);
          shown++;
        });
      });
    }

    function stopTyping() { if (typing) { clearInterval(typing); typing = null; } }

    input.addEventListener('input', () => { stopTyping(); render(); });
    input.addEventListener('focus', stopTyping);
    $$('.chip-f').forEach(b => b.addEventListener('click', () => {
      stopTyping();
      filter = b.dataset.f;
      $$('.chip-f').forEach(x => x.setAttribute('aria-pressed', x === b));
      render();
    }));

    render();
    // Type a first search once the section comes into view, until the visitor takes over.
    if ('IntersectionObserver' in window) {
      const io = new IntersectionObserver(([e]) => {
        if (!e.isIntersecting) return;
        io.disconnect();
        if (input.value || document.activeElement === input) return;
        if (still) { input.value = 'invoice'; render(); return; }
        const word = 'invoice';
        let n = 0;
        setTimeout(() => {
          typing = setInterval(() => {
            input.value = word.slice(0, ++n);
            render();
            if (n >= word.length) stopTyping();
          }, 110);
        }, 400);
      }, { threshold: 0.15 });
      io.observe(out);
    }
  })();

  /* ---------------- Screens: a tab list that swaps one screenshot ---------------- */
  (() => {
    const tabs = $$('.tabs [role="tab"]');
    const panel = $('#p-screen');
    const img = $('#screen-img');
    const say = $('#screen-say');
    if (!tabs.length || !img) return;

    window.addEventListener('load', () => {
      setTimeout(() => tabs.forEach(t => { const i = new Image(); i.src = t.dataset.src; }), 1500);
    });

    function pick(tab, focus) {
      tabs.forEach(t => {
        const on = t === tab;
        t.setAttribute('aria-selected', on);
        t.tabIndex = on ? 0 : -1;
      });
      panel.setAttribute('aria-labelledby', tab.id);
      say.textContent = tab.dataset.say;
      if (img.getAttribute('src') !== tab.dataset.src) {
        img.classList.add('swap');
        const next = new Image();
        next.onload = () => {
          img.src = tab.dataset.src;
          img.alt = tab.dataset.alt;
          img.classList.remove('swap');
        };
        next.src = tab.dataset.src;
      }
      if (focus) tab.focus();
    }

    tabs.forEach((tab, i) => {
      tab.addEventListener('click', () => pick(tab));
      tab.addEventListener('keydown', e => {
        const n = tabs.length;
        let j = null;
        if (e.key === 'ArrowDown' || e.key === 'ArrowRight') j = (i + 1) % n;
        if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') j = (i - 1 + n) % n;
        if (e.key === 'Home') j = 0;
        if (e.key === 'End') j = n - 1;
        if (j !== null) { e.preventDefault(); pick(tabs[j], true); }
      });
    });
  })();

  /* ---------------- Get: the mark draws itself once ---------------- */
  (() => {
    const get = $('#get');
    if (!get || still || !('IntersectionObserver' in window)) return;
    get.classList.add('armed');
    const io = new IntersectionObserver(([e]) => {
      if (!e.isIntersecting) return;
      io.disconnect();
      get.classList.add('drawn');
      get.classList.remove('armed');
    }, { threshold: 0.4 });
    io.observe(get);
  })();
})();

/* Theme switch: flips between light and dark and remembers the choice. */
(() => {
  const btn = document.getElementById('theme-btn');
  if (!btn) return;
  const root = document.documentElement;
  const current = () => root.dataset.theme || (matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark');
  const say = () => btn.setAttribute('aria-label', current() === 'light' ? 'Switch to dark' : 'Switch to light');
  say();
  btn.addEventListener('click', () => {
    const next = current() === 'light' ? 'dark' : 'light';
    root.dataset.theme = next;
    try { localStorage.setItem('begone-theme', next); } catch (e) {}
    const meta = document.querySelectorAll('meta[name="theme-color"]');
    meta.forEach((m) => m.setAttribute('content', next === 'light' ? '#f5efe3' : '#0a0c0a'));
    say();
  });
})();

/* Downloads: the button links straight to the newest installer
   (releases/latest/download/Begone-setup.exe), so it works without GitHub's
   API. The API only adds the version and the download count, and its answer is
   kept for 30 minutes, since GitHub allows 60 lookups an hour per visitor. */
(() => {
  const btn = document.getElementById('dl-btn');
  if (!btn) return;
  const show = (d) => {
    if (d.tag) document.getElementById('dl-ver').textContent = d.tag;
    if (d.total > 0) {
      document.getElementById('dl-n').textContent = d.total.toLocaleString();
      document.getElementById('dl-count').hidden = false;
    }
  };
  const KEY = 'begone-downloads';
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) || 'null');
    if (saved && Date.now() - saved.at < 30 * 60 * 1000) { show(saved); return; }
    if (saved) show(saved);
  } catch (e) { /* storage off: just ask */ }
  if (!window.fetch) return;
  fetch('https://api.github.com/repos/Rohith-Subramanian-Nithyadevi/Begone/releases?per_page=100')
    .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
    .then((releases) => {
      // Each download counted once: the versioned installer and the zip (the
      // fixed-name installer copy is counted too, as it's a separate download).
      const apps = (r) => (r.assets || []).filter((a) => /(setup\.exe|\.zip)$/i.test(a.name));
      const total = releases.reduce((n, r) => n + apps(r).reduce((m, a) => m + (a.download_count || 0), 0), 0);
      const latest = releases.find((r) => !r.draft && !r.prerelease && apps(r).length);
      const d = { at: Date.now(), tag: latest ? latest.tag_name : '', total };
      try { localStorage.setItem(KEY, JSON.stringify(d)); } catch (e) { /* fine */ }
      show(d);
    })
    .catch(() => { /* offline or rate-limited: the button still downloads */ });
})();

/* Feedback: stars and a review, sent as a GitHub issue marked feedback. */
(() => {
  const form = document.getElementById('fb');
  if (!form) return;
  const text = document.getElementById('fb-text');
  const send = document.getElementById('fb-send');
  const stars = () => Number((form.querySelector('input[name="stars"]:checked') || {}).value || 0);
  const update = () => { send.disabled = !stars(); };
  form.addEventListener('change', update);
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    const n = stars();
    if (!n) return;
    const review = text.value.trim();
    const title = `Feedback: ${'★'.repeat(n)}${'☆'.repeat(5 - n)}${review ? ' ' + review.split('\n')[0].slice(0, 60) : ''}`;
    const body = `**Rating:** ${n} of 5\n\n${review || '(no review written)'}\n\n_Sent from the Begone website._`;
    const url = 'https://github.com/Rohith-Subramanian-Nithyadevi/Begone/issues/new'
      + '?labels=feedback&title=' + encodeURIComponent(title) + '&body=' + encodeURIComponent(body);
    window.open(url, '_blank', 'noopener');
    document.getElementById('fb-note').textContent = 'Opened on GitHub. Press Submit there to post it. Thank you!';
  });
})();

/* Try it: let the holding area sit just under the pinned drive bar. */
(() => {
  const top = document.getElementById('demo-top');
  const demo = document.getElementById('demo');
  if (!top || !demo || !window.ResizeObserver) return;
  new ResizeObserver(() => demo.style.setProperty('--demo-top', top.offsetHeight + 'px')).observe(top);
})();

/* Star count beside "Star on GitHub". */
(() => {
  const n = document.getElementById('star-n');
  if (!n || !window.fetch) return;
  fetch('https://api.github.com/repos/Rohith-Subramanian-Nithyadevi/Begone')
    .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
    .then((repo) => {
      if (repo.stargazers_count > 0) { n.textContent = repo.stargazers_count.toLocaleString(); n.hidden = false; }
    })
    .catch(() => {});
})();
