(() => {
  window.addEventListener("contextmenu", (event) => event.preventDefault(), true);
  const invoke = (cmd, args = {}) => window.__TAURI__.core.invoke(cmd, args);

  function initWindowChrome() {
    const appWindow = window.__TAURI__.window.getCurrentWindow();
    const minimize = document.getElementById("windowMinimize");
    const maximize = document.getElementById("windowMaximize");
    const close = document.getElementById("windowClose");
    let closing = false;
    let running = false;
    let syncing = false;
    let timer = null;

    const report = (action, error) => {
      console.error("Window " + action, error);
      showToast(action + ": " + String(error), true);
    };
    const syncMaximized = async () => {
      if (closing || running || syncing) return;
      syncing = true;
      try {
        const isMaximized = await appWindow.isMaximized();
        if (closing) return;
        maximize.classList.toggle("is-maximized", isMaximized);
        maximize.setAttribute("aria-label", isMaximized ? "Restore" : "Maximize");
        maximize.title = isMaximized ? "คืนค่าหน้าต่าง" : "ขยายหน้าต่าง";
      } catch (error) {
        if (!closing) report("Window state", error);
        else console.debug("Window state query interrupted during close", error);
      } finally {
        syncing = false;
      }
    };

    function scheduleSync() {
      clearTimeout(timer);
      if (!closing) timer = setTimeout(syncMaximized, 150);
    }

    async function runAction(action, callback) {
      if (running || closing) return;
      running = true;
      clearTimeout(timer);
      if (action === "Close") closing = true;
      try {
        await callback();
      } catch (error) {
        closing = false;
        report(action, error);
      } finally {
        running = false;
        if (!closing) scheduleSync();
      }
    }

    minimize.addEventListener("click", () => runAction("Minimize", () => appWindow.minimize()));
    maximize.addEventListener("click", () => runAction("Maximize / Restore", () => appWindow.toggleMaximize()));
    close.addEventListener("click", () => {
      if (transferRunning || pasteBusy) { showToast("Cancel the transfer or wait for it to finish", true); return; }
      runAction("Close", () => appWindow.close());
    });
    window.addEventListener("resize", scheduleSync);
    window.addEventListener("pagehide", () => {
      closing = true;
      clearTimeout(timer);
      window.removeEventListener("resize", scheduleSync);
    }, { once: true });
    scheduleSync();
  }

  const HOME_PATH = "this-pc://home";
  class ImageCache {
    constructor(maxEntries, maxBytes) {
      this.map = new Map();
      this.bytes = 0;
      this.maxEntries = maxEntries;
      this.maxBytes = maxBytes;
    }
    has(key) { return this.map.has(key); }
    get(key) {
      const value = this.map.get(key);
      if (value === undefined) return undefined;
      this.map.delete(key);
      this.map.set(key, value);
      return value;
    }
    set(key, value) {
      if (typeof value !== "string" || value.length * 2 > this.maxBytes) return;
      if (this.map.has(key)) {
        this.bytes -= this.map.get(key).length * 2;
        this.map.delete(key);
      }
      this.map.set(key, value);
      this.bytes += value.length * 2;
      while (this.map.size > this.maxEntries || this.bytes > this.maxBytes) {
        const oldest = this.map.keys().next().value;
        this.bytes -= this.map.get(oldest).length * 2;
        this.map.delete(oldest);
      }
    }
  }
  const iconCache = new ImageCache(512, 12 * 1024 * 1024);
  const thumbCache = new ImageCache(192, 24 * 1024 * 1024);
  const pendingIconKeys = new Set();
  function thumbnailKey(item) {
    return JSON.stringify([item.path, item.modified_ms, item.size_bytes]);
  }
  const THUMB_EXTS = new Set([
    "png", "jpg", "jpeg", "webp", "gif", "bmp", "ico", "heic", "tiff", "avif",
    "mp4", "mkv", "mov", "avi", "wmv", "webm", "pdf",
  ]);

  // Crisp SVG Fallback while native Shell icon resolves
  function renderEntrySvg(kind, cls = "entry-icon") {
    if (kind === "folder") {
      return `<svg class="${cls}" viewBox="0 0 24 24" fill="none">
        <path d="M2.5 6.5A2 2 0 0 1 4.5 4.5h4.4a1.8 1.8 0 0 1 1.35.61l1.2 1.39h8.05a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2v-11Z" fill="#D69D22"/>
        <path d="M2.5 8.5h19v9a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2v-9Z" fill="#F5C242"/>
      </svg>`;
    }
    const colorMap = {
      image: "#4CC2FF",
      video: "#E06C75",
      audio: "#56B6C2",
      archive: "#D19A66",
      pdf: "#E06C75",
      doc: "#61AFEF",
      sheet: "#73C991",
      code: "#98C379",
      app: "#C678DD",
      text: "#ABB2BF",
      file: "#8E96A4",
    };
    const stroke = colorMap[kind] || colorMap.file;
    return `<svg class="${cls}" viewBox="0 0 24 24" fill="none" stroke="${stroke}" stroke-width="1.6">
      <path d="M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9Z"/>
      <path d="M14 3v6h6"/>
    </svg>`;
  }

  function renderNativeOrFallbackIcon(iconKey, fallbackKind, cls = "entry-icon") {
    if (iconKey && iconCache.has(iconKey)) {
      return `<img class="${cls} real-icon" src="${iconCache.get(iconKey)}" alt="" draggable="false" />`;
    }
    return `<span class="icon-slot ${cls}" data-icon-key="${esc(iconKey || "")}" data-icon-cls="${esc(cls)}">${renderEntrySvg(fallbackKind, cls)}</span>`;
  }

  async function hydrateIconsForRequests(rawRequests, isCurrent = () => true) {
    const uniqueMap = new Map();
    for (const req of rawRequests) {
      if (!req || !req.key || iconCache.has(req.key) || pendingIconKeys.has(req.key) || uniqueMap.has(req.key)) continue;
      uniqueMap.set(req.key, {
        key: req.key,
        path: req.path || "",
        is_dir: Boolean(req.is_dir),
        extension: req.extension || "",
      });
    }

    const pending = Array.from(uniqueMap.values());
    if (pending.length === 0) return;

    // แบ่งส่งทีละ 64 รายการเพื่อให้หน้าจอลื่นไหลแม้โฟลเดอร์มีไฟล์ .exe นับร้อยตัว
    const CHUNK = 64;
    for (let i = 0; i < pending.length; i += CHUNK) {
      if (!isCurrent()) break;
      const slice = pending.slice(i, i + CHUNK).filter(req => !iconCache.has(req.key) && !pendingIconKeys.has(req.key));
      if (!slice.length) continue;
      slice.forEach(req => pendingIconKeys.add(req.key));
      try {
        const resolved = await invoke("get_icons_batch", { items: slice });
        Object.entries(resolved || {}).forEach(([key, dataUrl]) => {
          if (typeof dataUrl === "string" && dataUrl.startsWith("data:image/")) {
            iconCache.set(key, dataUrl);
          }
        });
        applyResolvedIconsToDom();
      } catch (error) { console.debug("Icon request failed", error); }
      finally { slice.forEach(req => pendingIconKeys.delete(req.key)); }
    }
  }

  function applyResolvedIconsToDom() {
    document.querySelectorAll(".icon-slot[data-icon-key]").forEach((slot) => {
      const key = slot.dataset.iconKey;
      if (key && iconCache.has(key)) {
        const cls = slot.dataset.iconCls || "entry-icon";
        const img = document.createElement("img");
        img.className = `${cls} real-icon`;
        img.src = iconCache.get(key);
        img.alt = "";
        img.draggable = false;
        slot.replaceWith(img);
      }
    });
  }

  function formatBytes(bytes) {
    const n = Number(bytes) || 0;
    if (n === 0) return "0 B";
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
    if (n < 1024 * 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MB`;
    return `${(n / (1024 * 1024 * 1024)).toFixed(1)} GB`;
  }

  function esc(str) {
    return String(str ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  let toastTimer = null;
  function showToast(msg, isError = false) {
    const el = document.getElementById("toastBanner");
    el.textContent = msg;
    el.classList.toggle("error", Boolean(isError));
    el.classList.remove("hidden");
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.add("hidden"), 3200);
  }

  // Explorer State
  let systemOverview = { home_dir: "C:\\", quick_places: [], drives: [] };
  let tabs = [];
  let activeTabId = null;
  let tabSeq = 1;

  let currentListing = null; // DirectoryListing when inside a folder
  let displayedEntries = [];
  let selectedPaths = new Set();
  let lastClickedIndex = -1;
  let lastSingleSelect = { path: null, at: 0 };
  let slowRenameTimer = null;
  let activeInlineRename = false;
  let suppressNextClick = false;

  function isPathPinned(targetPath) {
    if (!targetPath) return false;
    const low = targetPath.toLowerCase();
    return systemOverview.quick_places.some((p) => p.path.toLowerCase() === low);
  }

  async function pinFolder(path) {
    try {
      const updated = await invoke("pin_folder_cmd", { path });
      systemOverview.quick_places = updated;
      renderSidebar();
      if (activeTab()?.path === HOME_PATH) renderHomeView();
      showToast(`ปักหมุด "${folderTitleFromPath(path)}" ไว้ที่แถบด่วนแล้ว`);
    } catch (err) {
      showToast(String(err), true);
    }
  }

  async function unpinFolder(path) {
    try {
      const updated = await invoke("unpin_folder_cmd", { path });
      systemOverview.quick_places = updated;
      renderSidebar();
      if (activeTab()?.path === HOME_PATH) renderHomeView();
      showToast(`ถอนหมุด "${folderTitleFromPath(path)}" จากแถบด่วนแล้ว`);
    } catch (err) {
      showToast(String(err), true);
    }
  }

  function cancelPendingSlowRename() {
    if (slowRenameTimer) {
      clearTimeout(slowRenameTimer);
      slowRenameTimer = null;
    }
  }

  let clipboard = { paths: [], isCut: false };
  let clipboardBusy = false;
  let clipboardRevision = 0;
  let viewMode = "details"; // "details" | "grid"
  let sortMode = "name-asc";
  let showHidden = false;
  let detailsOpen = true;
  let isSearchMode = false;

  const PREFERENCES_KEY = "flux-explorer.preferences.v1";
  const SESSION_KEY = "flux-explorer.session.v1";
  const THEME_MODES = ["dark", "light", "system"];
  let preferences = { theme: "dark", restoreTabs: false, nativeTitleBar: false, conflictPolicy: "keep" };
  const systemTheme = window.matchMedia("(prefers-color-scheme: dark)");
  let restoringSession = false;

  function normalizePreferences(value) {
    return {
      theme: THEME_MODES.includes(value?.theme) ? value.theme : "dark",
      restoreTabs: value?.restoreTabs === true,
      nativeTitleBar: value?.nativeTitleBar === true,
      conflictPolicy: value?.conflictPolicy === "skip" ? "skip" : "keep",
      viewMode: ["details", "grid", "grid-xl"].includes(value?.viewMode) ? value.viewMode : "details",
      sortMode: ["name-asc", "name-desc", "date-asc", "date-desc", "size-asc", "size-desc", "type-asc"].includes(value?.sortMode) ? value.sortMode : "name-asc",
      showHidden: value?.showHidden === true,
      detailsOpen: value?.detailsOpen !== false,
    };
  }

  function isSessionPath(path) {
    // Avoid automatically reopening UNC/network paths. Only retain normal drive paths and Home.
    return path === HOME_PATH || (typeof path === "string" && path.length <= 32767 && /^[A-Za-z]:\\/.test(path) && !path.includes("\0"));
  }

  function normalizeSession(value) {
    if (!Array.isArray(value?.paths)) return { paths: [HOME_PATH], active: 0 };
    const paths = value.paths.slice(0, 32).map(path => isSessionPath(path) ? path : HOME_PATH);
    if (!paths.length) paths.push(HOME_PATH);
    const active = Number.isInteger(value.active) ? Math.max(0, Math.min(value.active, paths.length - 1)) : 0;
    return { paths, active };
  }

  function savePreferences() {
    try {
      localStorage.setItem(PREFERENCES_KEY, JSON.stringify({ ...preferences, viewMode, sortMode, showHidden, detailsOpen }));
      return true;
    } catch (err) {
      console.warn("Unable to save Flux preferences", err);
      return false;
    }
  }

  function saveSession() {
    try {
      if (!preferences.restoreTabs) {
        localStorage.removeItem(SESSION_KEY);
        return true;
      }
      if (restoringSession || !tabs.length) return true;
      const paths = tabs.slice(0, 32).map(tab => tab.validatedPath || HOME_PATH);
      const active = tabs.findIndex(tab => tab.id === activeTabId);
      localStorage.setItem(SESSION_KEY, JSON.stringify(normalizeSession({ paths, active })));
      return true;
    } catch (err) {
      console.warn("Unable to save Flux session", err);
      return false;
    }
  }

  function applyTheme() {
    const light = preferences.theme === "light" || (preferences.theme === "system" && !systemTheme.matches);
    document.documentElement.dataset.theme = light ? "light" : "dark";
  }
  systemTheme.addEventListener("change", () => { if (preferences.theme === "system") applyTheme(); });

  function applyDetailsPreference() {
    document.getElementById("btnToggleDetails").classList.toggle("active-pane-btn", detailsOpen);
    document.getElementById("detailsPane").classList.toggle("hidden", !detailsOpen);
    document.getElementById("explorerBody").classList.toggle("no-details", !detailsOpen);
  }

  async function applyNativeTitleBar(enabled) {
    await window.__TAURI__.window.getCurrentWindow().setDecorations(enabled);
    document.querySelector(".window-controls").classList.toggle("hidden", enabled);
  }

  async function loadPreferences() {
    let raw = null;
    try { raw = JSON.parse(localStorage.getItem(PREFERENCES_KEY) || "null"); }
    catch (err) { console.warn("Invalid saved preferences", err); }
    const saved = normalizePreferences(raw);
    preferences = { theme: saved.theme, restoreTabs: saved.restoreTabs, nativeTitleBar: saved.nativeTitleBar, conflictPolicy: saved.conflictPolicy };
    viewMode = saved.viewMode;
    sortMode = saved.sortMode;
    showHidden = saved.showHidden;
    detailsOpen = saved.detailsOpen;
    applyTheme();
    applyDetailsPreference();
    syncSortFlyoutUI();
    syncViewFlyoutUI();
    if (preferences.nativeTitleBar) {
      try { await applyNativeTitleBar(true); }
      catch (err) { preferences.nativeTitleBar = false; showToast("Windows title bar: " + String(err), true); }
    }
  }

  function restoreTabsAtBoot() {
    let session = { paths: [HOME_PATH], active: 0 };
    if (preferences.restoreTabs) {
      try { session = normalizeSession(JSON.parse(localStorage.getItem(SESSION_KEY) || "null")); }
      catch (err) { console.warn("Invalid saved session", err); }
    }
    restoringSession = true;
    tabs = session.paths.map(path => ({
      id: `tab_${tabSeq++}`, path, title: folderTitleFromPath(path),
      history: [path], historyIndex: 0, validatedPath: path, restored: path !== HOME_PATH,
    }));
    activeTabId = tabs[session.active].id;
    restoringSession = false;
    if (!preferences.restoreTabs) saveSession();
    loadActiveTab();
  }

  function activeTab() {
    return tabs.find((t) => t.id === activeTabId);
  }

  function folderTitleFromPath(path) {
    if (path === HOME_PATH) return "Home";
    const cleaned = path.replace(/\\+$/, "");
    if (/^[A-Za-z]:$/.test(cleaned)) return `Local Disk (${cleaned})`;
    const idx = cleaned.lastIndexOf("\\");
    return idx >= 0 ? cleaned.slice(idx + 1) : cleaned;
  }

  // Tabs Management
  function createTab(initialPath = HOME_PATH, switchNow = true) {
    const id = `tab_${tabSeq++}`;
    tabs.push({
      id,
      path: initialPath,
      title: folderTitleFromPath(initialPath),
      history: [initialPath],
      historyIndex: 0,
      validatedPath: initialPath,
    });
    if (switchNow) {
      activeTabId = id;
      loadActiveTab();
    } else {
      renderTabs();
    }
  }

  function closeTab(id) {
    if (tabs.length <= 1) {
      navigateTo(HOME_PATH);
      return;
    }
    const idx = tabs.findIndex((t) => t.id === id);
    if (idx < 0) return;
    tabs.splice(idx, 1);
    if (activeTabId === id) {
      const next = tabs[Math.max(0, idx - 1)];
      activeTabId = next.id;
      loadActiveTab();
    } else {
      renderTabs();
    }
  }

  function renderTabs() {
    const container = document.getElementById("tabsContainer");
    const tabIconReqs = [];
    container.innerHTML = tabs
      .map((t) => {
        const isHome = t.path === HOME_PATH;
        let icon;
        if (isHome) {
          icon = `<svg class="tab-icon home-accent" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7"><path d="m3 10 9-7 9 7v10a1 1 0 0 1-1 1h-5v-6h-6v6H4a1 1 0 0 1-1-1V10Z"/></svg>`;
        } else {
          const tabKey = `path:${t.path}`;
          tabIconReqs.push({ key: tabKey, path: t.path, is_dir: true, extension: "" });
          icon = renderNativeOrFallbackIcon(tabKey, "folder", "tab-icon");
        }
        return `
          <div class="tab-item ${t.id === activeTabId ? "active" : ""}" data-id="${t.id}">
            ${icon}
            <span class="tab-title">${esc(t.title)}</span>
            <button class="tab-close" data-close="${t.id}" type="button" title="ปิดแท็บ">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                <path d="M18 6 6 18M6 6l12 12"/>
              </svg>
            </button>
          </div>
        `;
      })
      .join("");
    hydrateIconsForRequests(tabIconReqs);

    container.querySelectorAll(".tab-item").forEach((el) => {
      el.addEventListener("click", (e) => {
        if (e.target.closest(".tab-close")) return;
        activeTabId = el.dataset.id;
        loadActiveTab();
      });
    });

    container.querySelectorAll(".tab-close").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        closeTab(btn.dataset.close);
      });
    });
    saveSession();
  }

  // Navigation
  async function navigateTo(path, pushHistory = true) {
    const tab = activeTab();
    if (!tab) return;

    document.getElementById("searchInput").value = "";
    document.getElementById("clearSearchBtn").classList.add("hidden");
    isSearchMode = false;

    if (pushHistory && tab.path !== path) {
      tab.history = tab.history.slice(0, tab.historyIndex + 1);
      tab.history.push(path);
      tab.historyIndex = tab.history.length - 1;
    }
    tab.path = path;
    tab.restored = false;
    tab.title = folderTitleFromPath(path);

    await loadActiveTab();
  }

  let navigationEpoch = 0;
  let searchEpoch = 0;
  let folderReady = false;

  async function loadActiveTab() {
    const tab = activeTab();
    if (!tab) return;
    const epoch = ++navigationEpoch;
    ++searchEpoch;
    const requestedPath = tab.path;
    const isCurrent = () => epoch === navigationEpoch && activeTab() === tab && tab.path === requestedPath;

    folderReady = false;
    isSearchMode = false;
    currentListing = null;
    displayedEntries = [];
    document.getElementById("contentPane").scrollTop = 0;
    selectedPaths.clear();
    lastClickedIndex = -1;
    renderTabs();
    updateSidebarActive(tab.path);
    renderEmptyDetails();
    updateNavAndToolbar();
    document.getElementById("homeView").classList.add("hidden");
    document.getElementById("detailsView").classList.add("hidden");
    document.getElementById("gridView").classList.add("hidden");

    try {
    if (requestedPath === HOME_PATH) {
      const overview = await invoke("get_explorer_overview");
      if (!isCurrent()) return;
      systemOverview = overview;
      tab.validatedPath = HOME_PATH;
      tab.restored = false;
      renderTabs();
      renderSidebar();
      renderHomeView();
      renderBreadcrumbs([{ label: "Home", path: HOME_PATH }]);
      updateNavAndToolbar();
      renderEmptyDetails();
      document.getElementById("statusCounts").textContent =
        `${systemOverview.drives.length} drives · ${systemOverview.quick_places.length} pinned folders`;
      document.getElementById("statusSelection").textContent = "";
      return;
    }

      const listing = await invoke("list_directory", {
        path: requestedPath,
        showHidden,
      });
      if (!isCurrent()) return;
      currentListing = listing;
      folderReady = true;
      tab.path = listing.current_path;
      tab.title = folderTitleFromPath(listing.current_path);
      tab.validatedPath = listing.current_path;
      tab.restored = false;
      renderTabs();
      updateSidebarActive(tab.path);
      renderBreadcrumbs(listing.breadcrumbs);
      applyFilterAndSort();
      updateNavAndToolbar();
      renderEmptyDetails();
    } catch (err) {
      if (isCurrent()) {
        showToast(String(err), true);
        if (tab.restored) {
          tab.path = HOME_PATH;
          tab.title = "Home";
          tab.history = [HOME_PATH];
          tab.historyIndex = 0;
          tab.validatedPath = HOME_PATH;
          tab.restored = false;
          await loadActiveTab();
        }
      }
    }
  }

  function updateNavAndToolbar() {
    const tab = activeTab();
    const onHome = !tab || tab.path === HOME_PATH || !folderReady;

    document.getElementById("btnBack").disabled = !tab || tab.historyIndex <= 0;
    document.getElementById("btnForward").disabled = !tab || tab.historyIndex >= tab.history.length - 1;
    document.getElementById("btnUp").disabled = onHome;

    document.getElementById("btnNewFolder").disabled = onHome || isSearchMode;
    document.getElementById("btnNewFile").disabled = onHome || isSearchMode;
    document.getElementById("btnSmartOrganize").disabled = onHome || isSearchMode;
    document.getElementById("btnFindDuplicates").disabled = onHome || isSearchMode;
    document.getElementById("btnOpenTerminal").disabled = onHome;

    const selCount = selectedPaths.size;
    document.getElementById("btnCut").disabled = selCount === 0;
    document.getElementById("btnCopy").disabled = selCount === 0;
    document.getElementById("btnPaste").disabled = onHome || clipboardBusy || pasteBusy;
    document.getElementById("btnRename").disabled = selCount !== 1;
    document.getElementById("btnDelete").disabled = selCount === 0;
  }

  // Sidebar & Home
  function renderSidebar() {
    const quickList = document.getElementById("quickPlacesList");
    quickList.innerHTML = systemOverview.quick_places
      .map(
        (p) => `
        <button class="side-item" data-path="${esc(p.path)}" type="button">
          ${renderNativeOrFallbackIcon(p.icon_key, "folder", "side-icon")}
          <span>${esc(p.label)}</span>
        </button>
      `
      )
      .join("");

    const drivesList = document.getElementById("drivesSidebarList");
    drivesList.innerHTML = systemOverview.drives
      .map(
        (d) => `
        <button class="side-item" data-path="${esc(d.mount_point)}" type="button">
          ${renderNativeOrFallbackIcon(d.icon_key, "folder", "side-icon")}
          <span>${esc(d.label)}</span>
        </button>
      `
      )
      .join("");

    const sideIconReqs = [
      ...systemOverview.quick_places.map((p) => ({
        key: p.icon_key,
        path: p.path,
        is_dir: true,
        extension: "",
      })),
      ...systemOverview.drives.map((d) => ({
        key: d.icon_key,
        path: d.mount_point,
        is_dir: true,
        extension: "",
      })),
    ];
    hydrateIconsForRequests(sideIconReqs);

    document.querySelectorAll("#quickPlacesList .side-item").forEach((btn) => {
      btn.insertAdjacentHTML(
        "beforeend",
        `<svg class="pin-badge" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path d="m15 4 5 5-7 7-4 1 1-4 7-7ZM9 15l-5 5"/></svg>`
      );
      btn.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        e.stopPropagation();
        openPinContextMenu(e.clientX, e.clientY, btn.dataset.path);
      });
    });

    document.querySelectorAll("#quickPlacesList .side-item, #drivesSidebarList .side-item").forEach((btn) => {
      btn.addEventListener("click", () => navigateTo(btn.dataset.path));
      btn.addEventListener("auxclick", (e) => {
        if (e.button === 1) createTab(btn.dataset.path, false);
      });
    });

    updateSidebarActive(activeTab()?.path || HOME_PATH);
  }

  function updateSidebarActive(currentPath) {
    document.getElementById("navHomeBtn").classList.toggle("active", currentPath === HOME_PATH);
    document.querySelectorAll("#quickPlacesList .side-item, #drivesSidebarList .side-item").forEach((btn) => {
      btn.classList.toggle(
        "active",
        btn.dataset.path.toLowerCase() === String(currentPath).toLowerCase()
      );
    });
  }

  function renderHomeView() {
    document.getElementById("homeView").classList.remove("hidden");
    document.getElementById("detailsView").classList.add("hidden");
    document.getElementById("gridView").classList.add("hidden");

    const qGrid = document.getElementById("homeQuickGrid");
    qGrid.innerHTML = systemOverview.quick_places
      .map(
        (p) => `
        <div class="quick-card" data-path="${esc(p.path)}">
          ${renderNativeOrFallbackIcon(p.icon_key, "folder", "drive-icon-wrap")}
          <div>
            <div class="quick-card-title">${esc(p.label)}</div>
            <div class="quick-card-sub">Pinned folder</div>
          </div>
        </div>
      `
      )
      .join("");

    const dGrid = document.getElementById("homeDrivesGrid");
    dGrid.innerHTML = systemOverview.drives
      .map((d) => {
        const high = d.used_percent >= 88;
        return `
          <div class="drive-card" data-path="${esc(d.mount_point)}">
            ${renderNativeOrFallbackIcon(d.icon_key, "folder", "drive-icon-wrap")}
            <div class="drive-info">
              <div class="drive-title">${esc(d.label)}</div>
              <div class="drive-bar-track">
                <div class="drive-bar-fill ${high ? "high" : ""}" style="width:${d.used_percent.toFixed(1)}%"></div>
              </div>
              <div class="drive-sub tabular">${formatBytes(d.free_bytes)} free of ${formatBytes(d.total_bytes)}</div>
            </div>
          </div>
        `;
      })
      .join("");

    hydrateIconsForRequests([
      ...systemOverview.quick_places.map((p) => ({
        key: p.icon_key,
        path: p.path,
        is_dir: true,
        extension: "",
      })),
      ...systemOverview.drives.map((d) => ({
        key: d.icon_key,
        path: d.mount_point,
        is_dir: true,
        extension: "",
      })),
    ]);

    document.querySelectorAll(".quick-card").forEach((card) => {
      card.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        e.stopPropagation();
        openPinContextMenu(e.clientX, e.clientY, card.dataset.path);
      });
    });

    document.querySelectorAll(".quick-card, .drive-card").forEach((card) => {
      card.addEventListener("dblclick", () => navigateTo(card.dataset.path));
      card.addEventListener("click", (e) => {
        if (e.button === 1) createTab(card.dataset.path, false);
      });
      card.addEventListener("auxclick", (e) => {
        if (e.button === 1) createTab(card.dataset.path, false);
      });
    });
  }

  // Breadcrumbs & Editable Address Bar
  function renderBreadcrumbs(crumbs) {
    const bar = document.getElementById("breadcrumbsBar");
    const homeCrumb = `<button class="crumb-btn" data-path="${HOME_PATH}" type="button">Home</button>`;
    if (!crumbs || (crumbs.length === 1 && crumbs[0].path === HOME_PATH)) {
      bar.innerHTML = homeCrumb;
    } else {
      bar.innerHTML =
        homeCrumb +
        `<span class="crumb-sep">&rsaquo;</span>` +
        crumbs
          .map(
            (c, i) =>
              `<button class="crumb-btn" data-path="${esc(c.path)}" type="button">${esc(c.label)}</button>` +
              (i < crumbs.length - 1 ? `<span class="crumb-sep">&rsaquo;</span>` : "")
          )
          .join("");
    }

    bar.querySelectorAll(".crumb-btn").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        navigateTo(btn.dataset.path);
      });
    });
  }

  const addressBox = document.getElementById("addressBox");
  const addressInput = document.getElementById("addressInput");
  const breadcrumbsBar = document.getElementById("breadcrumbsBar");

  function enterAddressEditMode() {
    const tab = activeTab();
    breadcrumbsBar.classList.add("hidden");
    addressInput.classList.remove("hidden");
    addressInput.value = tab && tab.path !== HOME_PATH ? tab.path : "";
    addressInput.focus();
    addressInput.select();
  }

  function exitAddressEditMode() {
    addressInput.classList.add("hidden");
    breadcrumbsBar.classList.remove("hidden");
  }

  addressBox.addEventListener("click", (e) => {
    if (e.target === addressBox || e.target === breadcrumbsBar) {
      enterAddressEditMode();
    }
  });

  addressInput.addEventListener("blur", exitAddressEditMode);
  addressInput.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      const val = addressInput.value.trim();
      exitAddressEditMode();
      if (!val || val.toLowerCase() === "home") navigateTo(HOME_PATH);
      else navigateTo(val);
    } else if (e.key === "Escape") {
      exitAddressEditMode();
    }
  });

  // Sorting & Filtering
  const SORT_LABELS = {
    "name-asc": "เรียง: ชื่อ (A-Z)",
    "name-desc": "เรียง: ชื่อ (Z-A)",
    "date-desc": "เรียง: แก้ไขล่าสุด",
    "date-asc": "เรียง: แก้ไขเก่าสุด",
    "size-desc": "เรียง: ขนาดใหญ่สุด",
    "size-asc": "เรียง: ขนาดเล็กสุด",
    "type-asc": "เรียง: ชนิดไฟล์",
  };

  function sortEntries(list) {
    const copy = [...list];
    copy.sort((a, b) => {
      if (a.is_dir !== b.is_dir) return b.is_dir ? 1 : -1;
      switch (sortMode) {
        case "name-desc":
          return b.name.toLowerCase().localeCompare(a.name.toLowerCase());
        case "date-desc":
          return b.modified_ms - a.modified_ms;
        case "date-asc":
          return a.modified_ms - b.modified_ms;
        case "size-desc":
          return b.size_bytes - a.size_bytes;
        case "size-asc":
          return a.size_bytes - b.size_bytes;
        case "type-asc":
          return a.kind_label.localeCompare(b.kind_label) || a.name.localeCompare(b.name);
        case "name-asc":
        default:
          return a.name.toLowerCase().localeCompare(b.name.toLowerCase());
      }
    });
    return copy;
  }

  function applyFilterAndSort(customEntries = null) {
    const base = customEntries ?? (currentListing ? currentListing.entries : []);
    const q = document.getElementById("searchInput").value.trim().toLowerCase();
    const filtered =
      !customEntries && q
        ? base.filter((e) => e.name.toLowerCase().includes(q))
        : base;

    displayedEntries = sortEntries(filtered);
    contentPane.scrollTop = 0;
    renderFolderEntries();
  }

  let thumbnailWork = null;
  let thumbnailWorkerRunning = false;
  function hydrateGridThumbnails(entries, isCurrent) {
    thumbnailWork = { entries, isCurrent };
    if (!thumbnailWorkerRunning) void drainThumbnails();
  }
  async function drainThumbnails() {
    thumbnailWorkerRunning = true;
    try {
      while (thumbnailWork) {
        const { entries, isCurrent } = thumbnailWork;
        thumbnailWork = null;
        const candidates = entries.filter(e => !e.is_dir && THUMB_EXTS.has(e.extension) && !thumbCache.has(thumbnailKey(e)));
        for (let i = 0; i < candidates.length; i += 12) {
          if (!isCurrent() || thumbnailWork) break;
          const slice = candidates.slice(i, i + 12);
          try {
            const map = await invoke("get_thumbnails_batch", { paths: slice.map(e => e.path), sizePx: 160 });
            if (!isCurrent()) break;
            for (const item of slice) {
              const url = map?.[item.path];
              if (typeof url === "string" && url.startsWith("data:image/") && url.length <= 256 * 1024) {
                thumbCache.set(thumbnailKey(item), url);
              }
            }
            applyThumbnailsToGridDom();
          } catch (error) { console.debug("Thumbnail request failed", error); }
        }
      }
    } finally { thumbnailWorkerRunning = false; }
  }

  function applyThumbnailsToGridDom() {
    document.querySelectorAll(".grid-tile[data-thumb-eligible='1']").forEach(tile => {
      const item = displayedEntries[Number(tile.dataset.idx)];
      if (!item || item.path !== tile.dataset.path) return;
      const url = thumbCache.get(thumbnailKey(item));
      const wrap = tile.querySelector(".grid-thumb-wrap");
      if (url && wrap && !wrap.querySelector(".grid-thumb-img")) {
        const img = document.createElement("img");
        img.className = "grid-thumb-img";
        img.src = url;
        img.alt = "";
        img.draggable = false;
        wrap.replaceChildren(img);
      }
    });
  }

  // Shared geometry for virtual rendering and marquee selection.
  function virtualWindow(count, scroll, height, width, mode) {
    const grid = mode === "grid" || mode === "grid-xl";
    const xl = mode === "grid-xl";
    const gap = grid ? (xl ? 12 : 8) : 0;
    const inset = grid ? 16 : 0;
    const rowHeight = grid ? (xl ? 174 : 122) : 32;
    const available = Math.max(1, width - inset * 2);
    const cols = grid ? Math.max(1, Math.floor((available + gap) / ((xl ? 156 : 116) + gap))) : 1;
    const stride = rowHeight + gap;
    const rows = Math.ceil(count / cols);
    const startRow = Math.min(rows, Math.max(0, Math.floor(Math.max(0, scroll - inset) / stride) - 4));
    const endRow = Math.min(rows, Math.max(startRow, Math.ceil((Math.max(0, scroll) + height) / stride) + 4));
    return { grid, cols, rows, startRow, endRow, stride, rowHeight, inset, gap,
      start: startRow * cols, end: Math.min(count, endRow * cols),
      tileWidth: (available - (cols - 1) * gap) / cols };
  }

  let renderedWindowKey = "";
  let renderEpoch = 0;
  let virtualFrame = 0;
  function scheduleVirtualRender() {
    if (virtualFrame) return;
    virtualFrame = requestAnimationFrame(() => {
      virtualFrame = 0;
      if (!folderReady || activeInlineRename || activeTab()?.path === HOME_PATH) return;
      renderFolderEntries(false);
    });
  }

  function renderFolderEntries(force = true) {
    if (!folderReady) return;
    document.getElementById("homeView").classList.add("hidden");
    const detailsView = document.getElementById("detailsView");
    const gridView = document.getElementById("gridView");

    const isGrid = viewMode === "grid" || viewMode === "grid-xl";
    detailsView.classList.toggle("hidden", isGrid);
    gridView.classList.toggle("hidden", !isGrid);
    gridView.classList.toggle("xl-mode", viewMode === "grid-xl");

    const range = virtualWindow(displayedEntries.length, contentPane.scrollTop, contentPane.clientHeight, contentPane.clientWidth, viewMode);
    const key = [navigationEpoch, viewMode, range.start, range.end, range.cols].join(":");
    if (!force && key === renderedWindowKey) return;
    renderedWindowKey = key;
    const epoch = ++renderEpoch;
    const nav = navigationEpoch;
    const isCurrent = () => folderReady && nav === navigationEpoch && epoch === renderEpoch;
    const visible = displayedEntries.slice(range.start, range.end);
    const cutSet = clipboard.isCut ? new Set(clipboard.paths) : new Set();

    if (!isGrid) {
      gridView.replaceChildren();
      const tbody = document.getElementById("fileTableBody");
      if (displayedEntries.length === 0) {
        tbody.innerHTML = `<tr><td colspan="4" class="empty-folder-msg">โฟลเดอร์นี้ว่างเปล่า</td></tr>`;
      } else {
        const spacer = rows => rows ? `<tr class="virtual-spacer" aria-hidden="true"><td colspan="4" style="height:${rows * range.stride}px"></td></tr>` : "";
        tbody.innerHTML = spacer(range.startRow) + visible
          .map((item, localIdx) => {
            const idx = range.start + localIdx;
            const sel = selectedPaths.has(item.path) ? "selected" : "";
            const dim = cutSet.has(item.path) ? "cut-dim" : "";
            return `
              <tr class="file-row ${sel} ${dim}" data-idx="${idx}" data-path="${esc(item.path)}" data-dir="${item.is_dir ? "1" : "0"}">
                <td class="cell-name">
                  <div class="name-wrap">
                    ${renderNativeOrFallbackIcon(item.icon_key, item.icon_kind, "entry-icon")}
                    <span class="entry-label">${esc(item.name)}</span>
                  </div>
                </td>
                <td class="tabular">${esc(item.modified_display)}</td>
                <td>${esc(item.kind_label)}</td>
                <td class="cell-size">${item.is_dir ? "" : formatBytes(item.size_bytes)}</td>
              </tr>
            `;
          })
          .join("") + spacer(range.rows - range.endRow);
      }
      bindEntryEvents(tbody.querySelectorAll(".file-row"));
    } else {
      document.getElementById("fileTableBody").replaceChildren();
      gridView.style.setProperty("--virtual-columns", range.cols);
      gridView.style.setProperty("--virtual-tile-height", range.rowHeight + "px");
      if (displayedEntries.length === 0) {
        gridView.innerHTML = `<div class="empty-folder-msg" style="grid-column:1/-1">โฟลเดอร์นี้ว่างเปล่า</div>`;
      } else {
        const spacer = rows => rows ? `<div class="virtual-grid-spacer" aria-hidden="true" style="height:${rows * range.stride - range.gap}px"></div>` : "";
        gridView.innerHTML = spacer(range.startRow) + visible
          .map((item, localIdx) => {
            const idx = range.start + localIdx;
            const sel = selectedPaths.has(item.path) ? "selected" : "";
            const dim = cutSet.has(item.path) ? "cut-dim" : "";
            const eligible = !item.is_dir && THUMB_EXTS.has(item.extension);
            const cachedThumb = eligible ? thumbCache.get(thumbnailKey(item)) : undefined;
            const visual =
              cachedThumb
                ? `<div class="grid-thumb-wrap"><img class="grid-thumb-img" src="${cachedThumb}" alt="" draggable="false" /></div>`
                : `<div class="grid-thumb-wrap">${renderNativeOrFallbackIcon(item.icon_key, item.icon_kind, "grid-tile-icon")}</div>`;
            return `
              <div class="grid-tile ${sel} ${dim}" data-idx="${idx}" data-path="${esc(item.path)}" data-dir="${item.is_dir ? "1" : "0"}" data-thumb-eligible="${eligible ? "1" : "0"}" title="${esc(item.name)}">
                ${visual}
                <div class="grid-tile-name entry-label">${esc(item.name)}</div>
              </div>
            `;
          })
          .join("") + spacer(range.rows - range.endRow);
      }
      bindEntryEvents(gridView.querySelectorAll(".grid-tile"));
    }

    if (force) updateStatusBar();
    hydrateIconsForRequests(
      visible.map((item) => ({
        key: item.icon_key,
        path: item.path,
        is_dir: item.is_dir,
        extension: item.extension,
      })), isCurrent
    );
    if (isGrid) hydrateGridThumbnails(visible, isCurrent);
  }

  function bindEntryEvents(nodes) {
    nodes.forEach((node) => {
      const idx = Number(node.dataset.idx);
      const path = node.dataset.path;
      const isDir = node.dataset.dir === "1";

      node.addEventListener("click", (e) => {
        if (suppressNextClick) return;
        e.stopPropagation();
        handleItemSelection(idx, path, e);
      });

      node.addEventListener("dblclick", (e) => {
        e.stopPropagation();
        cancelPendingSlowRename();
        if (activeInlineRename) return;
        if (isDir) navigateTo(path);
        else invoke("open_item", { path }).catch((err) => showToast(String(err), true));
      });

      node.addEventListener("auxclick", (e) => {
        if (e.button === 1 && isDir) {
          e.preventDefault();
          createTab(path, false);
          showToast(`เปิดแท็บใหม่: ${folderTitleFromPath(path)}`);
        }
      });

      node.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        e.stopPropagation();
        cancelPendingSlowRename();
        if (!selectedPaths.has(path)) {
          selectedPaths.clear();
          selectedPaths.add(path);
          lastClickedIndex = idx;
          syncSelectionClasses();
          inspectSingleSelection(path);
        }
        openContextMenu(e.clientX, e.clientY, isDir);
      });
    });
  }

  function handleItemSelection(idx, path, event) {
    cancelPendingSlowRename();
    if (activeInlineRename) return;

    const now = performance.now();
    const wasSoleSelected = selectedPaths.size === 1 && selectedPaths.has(path);
    const clickedNameZone = Boolean(
      event.target.closest(".cell-name") || event.target.closest(".grid-tile")
    );

    if (event.shiftKey && lastClickedIndex >= 0) {
      const start = Math.min(lastClickedIndex, idx);
      const end = Math.max(lastClickedIndex, idx);
      if (!event.ctrlKey) selectedPaths.clear();
      for (let i = start; i <= end; i++) {
        if (displayedEntries[i]) selectedPaths.add(displayedEntries[i].path);
      }
      lastSingleSelect = { path: null, at: 0 };
    } else if (event.ctrlKey || event.metaKey) {
      if (selectedPaths.has(path)) selectedPaths.delete(path);
      else selectedPaths.add(path);
      lastClickedIndex = idx;
      lastSingleSelect = { path: null, at: 0 };
    } else {
      selectedPaths.clear();
      selectedPaths.add(path);
      lastClickedIndex = idx;

      // คลิกช้า ๆ ครั้งที่ 2 บนรายการที่เลือกอยู่แล้ว -> เข้าโหมดเปลี่ยนชื่อในบรรทัด (Inline Rename)
      // หน่วงเวลาสั้น ๆ (360ms) เพื่อไม่ให้ชนกับการดับเบิลคลิกเร็วเพื่อเปิดโฟลเดอร์
      const elapsed = lastSingleSelect.path === path ? now - lastSingleSelect.at : 0;
      if (wasSoleSelected && clickedNameZone && event.detail === 1 && elapsed >= 400) {
        slowRenameTimer = setTimeout(() => {
          slowRenameTimer = null;
          if (selectedPaths.size === 1 && selectedPaths.has(path)) {
            startInlineRename(path);
          }
        }, 360);
      } else {
        lastSingleSelect = { path, at: now };
      }
    }

    syncSelectionClasses();
    updateNavAndToolbar();
    updateStatusBar();

    if (selectedPaths.size === 1) {
      inspectSingleSelection(Array.from(selectedPaths)[0]);
    } else {
      renderEmptyDetails();
    }
  }

  function syncSelectionClasses() {
    document.querySelectorAll(".file-row, .grid-tile").forEach((el) => {
      el.classList.toggle("selected", selectedPaths.has(el.dataset.path));
    });
  }

  function updateStatusBar() {
    const total = displayedEntries.length;
    document.getElementById("statusCounts").textContent =
      isSearchMode ? `ผลการค้นหา ${total} รายการ` : `${total} items`;

    if (selectedPaths.size === 0) {
      document.getElementById("statusSelection").textContent = "";
      return;
    }
    let bytes = 0;
    displayedEntries.forEach((e) => {
      if (selectedPaths.has(e.path) && !e.is_dir) bytes += e.size_bytes;
    });
    document.getElementById("statusSelection").textContent =
      bytes > 0
        ? `เลือก ${selectedPaths.size} รายการ (${formatBytes(bytes)})`
        : `เลือก ${selectedPaths.size} รายการ`;
  }

  // Click empty area to clear selection / right-click background
  const contentPane = document.getElementById("contentPane");
  contentPane.addEventListener("scroll", scheduleVirtualRender, { passive: true });
  new ResizeObserver(scheduleVirtualRender).observe(contentPane);
  function clearBackgroundSelection() {
    cancelPendingSlowRename();
    selectedPaths.clear();
    lastClickedIndex = -1;
    lastSingleSelect = { path: null, at: 0 };
    syncSelectionClasses();
    updateNavAndToolbar();
    updateStatusBar();
    renderEmptyDetails();
  }
  contentPane.addEventListener("click", () => {
    if (!suppressNextClick && activeTab()?.path !== HOME_PATH) clearBackgroundSelection();
  });

  // Marquee Rubber-band Selection & Multi-File Drag-and-Drop Engine
  const marqueeBox = document.getElementById("marqueeBox");
  const dragGhost = document.getElementById("dragGhost");
  let pointerSession = null;
  let dragHoverTabTimer = null;
  let dragHoveredTabId = null;

  function clearDropHighlights() {
    document.querySelectorAll(".drop-target-active").forEach((el) => {
      el.classList.remove("drop-target-active");
    });
  }

  function clearTabHoverSwitch() {
    if (dragHoverTabTimer) {
      clearTimeout(dragHoverTabTimer);
      dragHoverTabTimer = null;
    }
    dragHoveredTabId = null;
  }

  function resolveDropDestination(clientX, clientY, draggedSet) {
    const el = document.elementFromPoint(clientX, clientY);
    if (!el) return null;

    // 1. โฟลเดอร์ในรายการไฟล์ปัจจุบัน
    const rowOrTile = el.closest(".file-row[data-dir='1'], .grid-tile[data-dir='1']");
    if (rowOrTile) {
      const p = rowOrTile.dataset.path;
      if (p && !draggedSet.has(p.toLowerCase())) {
        return { element: rowOrTile, path: p, label: folderTitleFromPath(p) };
      }
      return null;
    }

    // 2. โฟลเดอร์ปักหมุดหรือไดรฟ์ในแถบด้านซ้าย
    const sideBtn = el.closest(".side-item[data-path]");
    if (sideBtn) {
      const p = sideBtn.dataset.path;
      if (p && p !== HOME_PATH && !draggedSet.has(p.toLowerCase())) {
        return { element: sideBtn, path: p, label: folderTitleFromPath(p) };
      }
      return null;
    }

    // 3. ปุ่มเส้นทาง Breadcrumb ด้านบน
    const crumbBtn = el.closest(".crumb-btn[data-path]");
    if (crumbBtn) {
      const p = crumbBtn.dataset.path;
      if (p && p !== HOME_PATH && !draggedSet.has(p.toLowerCase())) {
        return { element: crumbBtn, path: p, label: folderTitleFromPath(p) };
      }
      return null;
    }

    // 4. แท็บโฟลเดอร์อื่นบนแถบแท็บด้านบน
    const tabEl = el.closest(".tab-item[data-id]");
    if (tabEl) {
      const tid = tabEl.dataset.id;
      const targetTab = tabs.find((t) => t.id === tid);
      if (tid && tid !== activeTabId && dragHoveredTabId !== tid) {
        clearTabHoverSwitch();
        dragHoveredTabId = tid;
        dragHoverTabTimer = setTimeout(() => {
          activeTabId = tid;
          loadActiveTab();
        }, 650);
      }
      if (targetTab && targetTab.path !== HOME_PATH && !draggedSet.has(targetTab.path.toLowerCase())) {
        return { element: tabEl, path: targetTab.path, label: targetTab.title };
      }
      return null;
    }

    clearTabHoverSwitch();
    return null;
  }

  contentPane.addEventListener("mousedown", (e) => {
    if (e.button !== 0 || activeInlineRename) return;
    if (!folderReady || activeTab()?.path === HOME_PATH) return;
    if (e.target.closest("th, input, button, .inline-rename-input")) return;

    const paneRect = contentPane.getBoundingClientRect();
    // ข้ามคลิกบนแถบเลื่อน Scrollbar
    if (e.clientX >= paneRect.right - 12 || e.clientY >= paneRect.bottom - 4) return;

    const handleEl = e.target.closest(".name-wrap, .grid-tile");
    if (handleEl) {
      const itemEl = handleEl.closest(".file-row, .grid-tile");
      if (!itemEl) return;
      pointerSession = {
        kind: "drag-items",
        started: false,
        startX: e.clientX,
        startY: e.clientY,
        anchorPath: itemEl.dataset.path,
        dragPaths: [],
        dragLowerSet: new Set(),
        dropTarget: null,
      };
    } else {
      pointerSession = {
        kind: "marquee",
        started: false,
        startX: e.clientX,
        startY: e.clientY,
        startContentY: e.clientY - paneRect.top + contentPane.scrollTop,
        navigationEpoch,
        additive: e.ctrlKey || e.metaKey,
        baseSelection: new Set(e.ctrlKey || e.metaKey ? selectedPaths : []),
      };
    }
  });

  window.addEventListener("mousemove", (e) => {
    if (!pointerSession) return;
    const dx = e.clientX - pointerSession.startX;
    const dy = e.clientY - pointerSession.startY;

    if (!pointerSession.started) {
      if (Math.hypot(dx, dy) < 6) return;
      pointerSession.started = true;
      cancelPendingSlowRename();

      if (pointerSession.kind === "drag-items") {
        if (!selectedPaths.has(pointerSession.anchorPath)) {
          selectedPaths.clear();
          selectedPaths.add(pointerSession.anchorPath);
          syncSelectionClasses();
          updateNavAndToolbar();
          updateStatusBar();
        }
        pointerSession.dragPaths = Array.from(selectedPaths);
        pointerSession.dragLowerSet = new Set(pointerSession.dragPaths.map((p) => p.toLowerCase()));
        dragGhost.classList.remove("hidden");
      } else {
        marqueeBox.classList.remove("hidden");
      }
    }

    if (pointerSession.kind === "marquee") {
      const paneRect = contentPane.getBoundingClientRect();
      // เลื่อนหน้าจออัตโนมัติเมื่อลากเข้าใกล้ขอบบนหรือขอบล่าง
      if (e.clientY > paneRect.bottom - 24) contentPane.scrollTop += 14;
      else if (e.clientY < paneRect.top + 28) contentPane.scrollTop -= 14;

      const left = Math.max(paneRect.left, Math.min(pointerSession.startX, e.clientX));
      const top = Math.max(paneRect.top, Math.min(pointerSession.startY, e.clientY));
      const right = Math.min(paneRect.right - 10, Math.max(pointerSession.startX, e.clientX));
      const bottom = Math.min(paneRect.bottom, Math.max(pointerSession.startY, e.clientY));

      marqueeBox.style.left = `${left}px`;
      marqueeBox.style.top = `${top}px`;
      marqueeBox.style.width = `${Math.max(0, right - left)}px`;
      marqueeBox.style.height = `${Math.max(0, bottom - top)}px`;

      if (pointerSession.navigationEpoch !== navigationEpoch) return;
      const nextSelected = new Set(pointerSession.baseSelection);
      const geometry = virtualWindow(displayedEntries.length, contentPane.scrollTop, contentPane.clientHeight, contentPane.clientWidth, viewMode);
      const header = geometry.grid ? 0 : (document.querySelector(".file-table thead")?.offsetHeight || 0);
      const y0 = Math.min(pointerSession.startContentY, e.clientY - paneRect.top + contentPane.scrollTop);
      const y1 = Math.max(pointerSession.startContentY, e.clientY - paneRect.top + contentPane.scrollTop);
      const offsetY = geometry.inset + header;
      const firstRow = Math.max(0, Math.floor((y0 - offsetY) / geometry.stride));
      const lastRow = Math.min(geometry.rows - 1, Math.floor((y1 - offsetY) / geometry.stride));
      for (let row = firstRow; row <= lastRow; row++) {
        const tileTop = offsetY + row * geometry.stride;
        if (tileTop + geometry.rowHeight < y0 || tileTop > y1) continue;
        for (let col = 0; col < geometry.cols; col++) {
          const item = displayedEntries[row * geometry.cols + col];
          if (!item) break;
          const tileLeft = paneRect.left + geometry.inset + col * (geometry.tileWidth + geometry.gap);
          const tileRight = tileLeft + (geometry.grid ? geometry.tileWidth : contentPane.clientWidth * (splitOpen ? 1 : .7));
          if (tileRight >= left && tileLeft <= right) nextSelected.add(item.path);
        }
      }

      selectedPaths = nextSelected;
      syncSelectionClasses();
      updateNavAndToolbar();
      updateStatusBar();
    } else if (pointerSession.kind === "drag-items") {
      clearDropHighlights();
      const target = resolveDropDestination(e.clientX, e.clientY, pointerSession.dragLowerSet);
      pointerSession.dropTarget = target;

      const verb = e.ctrlKey ? "คัดลอก" : "ย้าย";
      const count = pointerSession.dragPaths.length;
      if (target) {
        target.element.classList.add("drop-target-active");
        dragGhost.textContent = `${verb} ${count} รายการ → ${target.label}`;
      } else {
        dragGhost.textContent = `${verb} ${count} รายการ (ลากไปวางบนโฟลเดอร์ แถบซ้าย หรือแท็บด้านบน)`;
      }
      dragGhost.style.left = `${Math.min(e.clientX + 14, window.innerWidth - 260)}px`;
      dragGhost.style.top = `${Math.min(e.clientY + 14, window.innerHeight - 40)}px`;
    }
  });

  window.addEventListener("mouseup", async (e) => {
    if (!pointerSession) return;
    const session = pointerSession;
    pointerSession = null;

    clearTabHoverSwitch();
    clearDropHighlights();
    marqueeBox.classList.add("hidden");
    dragGhost.classList.add("hidden");

    if (!session.started) return;

    suppressNextClick = true;
    setTimeout(() => {
      suppressNextClick = false;
    }, 30);

    if (session.kind === "marquee") {
      if (selectedPaths.size === 1) {
        const onlyPath = Array.from(selectedPaths)[0];
        lastSingleSelect = { path: onlyPath, at: performance.now() };
        inspectSingleSelection(onlyPath);
      } else {
        renderEmptyDetails();
      }
    } else if (session.kind === "drag-items" && session.dropTarget) {
      const destDir = session.dropTarget.path;
      const isCut = !e.ctrlKey;
      try {
        const res = await runTransfer({
          sources: session.dragPaths,
          destinationDir: destDir,
          isCut,
        });
        showToast(transferSummary(res), Boolean(res.errors?.length || res.cancelled));
        await loadActiveTab();
      } catch (err) {
        showToast(String(err), true);
      }
    }
  });

  // รองรับการลากไฟล์จากนอกหน้าต่าง (เช่น จาก Windows Desktop) เข้ามาวางในโฟลเดอร์ปัจจุบัน
  if (window.__TAURI__?.event?.listen) {
    window.__TAURI__.event.listen("watcher-organized", ({ payload }) => {
      if (activeTab()?.path === payload.source_folder && !activeInlineRename &&
          modalBackdrop.classList.contains("hidden")) loadActiveTab();
    }).catch((err) => showToast(String(err), true));
    window.__TAURI__.event.listen("tauri://drag-drop", async (ev) => {
      const externalPaths = ev.payload?.paths;
      const tab = activeTab();
      if (!Array.isArray(externalPaths) || externalPaths.length === 0) return;
      if (!folderReady || !tab || tab.path === HOME_PATH) return;
      try {
        const res = await runTransfer({
          sources: externalPaths,
          destinationDir: tab.path,
          isCut: false,
        });
        showToast(transferSummary(res), Boolean(res.errors?.length || res.cancelled));
        await loadActiveTab();
      } catch (err) {
        showToast(String(err), true);
      }
    });
  }

  contentPane.addEventListener("contextmenu", (e) => {
    if (activeTab()?.path === HOME_PATH) return;
    e.preventDefault();
    clearBackgroundSelection();
    openContextMenu(e.clientX, e.clientY, false);
  });

  // Independent second folder, virtualized and limited to explicit copy/cut/paste.
  let splitOpen = false;
  let splitListing = null;
  let splitEpoch = 0;
  let splitSelected = new Set();
  const splitList = document.getElementById("splitList");
  const splitAddress = document.getElementById("splitAddress");
  function syncSplitButtons() {
    const ready = splitOpen && Boolean(splitListing) && !clipboardBusy && !pasteBusy;
    document.getElementById("splitUp").disabled = !splitListing?.parent_path;
    document.getElementById("splitCopy").disabled = !ready || splitSelected.size === 0;
    document.getElementById("splitCut").disabled = !ready || splitSelected.size === 0;
    document.getElementById("splitPaste").disabled = !ready;
  }

  function renderSplitEntries() {
    if (!splitOpen || !splitListing) return;
    const items = splitListing.entries;
    const start = Math.max(0, Math.floor(splitList.scrollTop / 32) - 4);
    const end = Math.min(items.length, Math.ceil((splitList.scrollTop + splitList.clientHeight) / 32) + 4);
    const spacer = count => count ? `<div aria-hidden="true" style="height:${count * 32}px"></div>` : "";
    splitList.innerHTML = spacer(start) + items.slice(start, end).map((item, i) =>
      `<button class="split-entry ${splitSelected.has(item.path) ? "selected" : ""}" type="button" role="option" aria-selected="${splitSelected.has(item.path)}" data-split-index="${start+i}" title="${esc(item.name)}">${renderEntrySvg(item.icon_kind)}<span>${esc(item.name)}</span></button>`
    ).join("") + spacer(items.length - end);
    document.getElementById("splitStatus").textContent = `${items.length} items · ${splitSelected.size} selected`;
    syncSplitButtons();
  }

  let splitFrame = 0;
  function scheduleSplitRender() {
    if (splitFrame) return;
    splitFrame = requestAnimationFrame(() => { splitFrame = 0; renderSplitEntries(); });
  }
  splitList.addEventListener("scroll", scheduleSplitRender, { passive: true });
  new ResizeObserver(scheduleSplitRender).observe(splitList);

  async function loadSplitFolder(path) {
    if (!splitOpen || !path || path === HOME_PATH) return;
    const epoch = ++splitEpoch;
    splitListing = null;
    splitSelected.clear();
    splitList.replaceChildren();
    document.getElementById("splitStatus").textContent = "Loading…";
    syncSplitButtons();
    try {
      const result = await invoke("list_directory", { path, showHidden });
      if (!splitOpen || epoch !== splitEpoch) return;
      splitListing = result;
      splitAddress.value = result.current_path;
      splitList.scrollTop = 0;
      renderSplitEntries();
    } catch (err) {
      if (!splitOpen || epoch !== splitEpoch) return;
      document.getElementById("splitStatus").textContent = String(err);
      syncSplitButtons();
    }
  }

  function toggleSplit() {
    splitOpen = !splitOpen;
    document.getElementById("splitPane").classList.toggle("hidden", !splitOpen);
    document.getElementById("explorerBody").classList.toggle("split-open", splitOpen);
    document.getElementById("btnSplit").classList.toggle("active-pane-btn", splitOpen);
    document.getElementById("btnToggleDetails").disabled = splitOpen;
    if (splitOpen) {
      const initial = folderReady ? activeTab().path : systemOverview.home_dir;
      loadSplitFolder(initial);
    } else {
      ++splitEpoch;
      splitListing = null;
      splitSelected.clear();
      splitList.replaceChildren();
      syncSplitButtons();
    }
    scheduleVirtualRender();
  }

  splitList.addEventListener("click", e => {
    const button = e.target.closest("[data-split-index]");
    const item = button && splitListing?.entries[Number(button.dataset.splitIndex)];
    if (!item) return;
    if (!e.ctrlKey && !e.metaKey) splitSelected.clear();
    if ((e.ctrlKey || e.metaKey) && splitSelected.has(item.path)) splitSelected.delete(item.path);
    else splitSelected.add(item.path);
    splitList.querySelectorAll("[data-split-index]").forEach(node => {
      const selected = splitSelected.has(splitListing.entries[Number(node.dataset.splitIndex)]?.path);
      node.classList.toggle("selected", selected);
      node.setAttribute("aria-selected", String(selected));
    });
    document.getElementById("splitStatus").textContent = `${splitListing.entries.length} items · ${splitSelected.size} selected`;
    syncSplitButtons();
  });
  splitList.addEventListener("dblclick", e => {
    const button = e.target.closest("[data-split-index]");
    const item = button && splitListing?.entries[Number(button.dataset.splitIndex)];
    if (!item) return;
    if (item.is_dir) loadSplitFolder(item.path);
    else invoke("open_item", { path: item.path }).catch(err => showToast(String(err), true));
  });
  document.getElementById("btnSplit").addEventListener("click", toggleSplit);
  document.getElementById("splitGo").addEventListener("click", () => loadSplitFolder(splitAddress.value.trim()));
  splitAddress.addEventListener("keydown", e => { if (e.key === "Enter") { e.preventDefault(); loadSplitFolder(splitAddress.value.trim()); } });
  document.getElementById("splitUp").addEventListener("click", () => loadSplitFolder(splitListing?.parent_path));
  document.getElementById("splitRefresh").addEventListener("click", () => loadSplitFolder(splitListing?.current_path || splitAddress.value.trim()));
  document.getElementById("splitCopy").addEventListener("click", () => doCopy(false, Array.from(splitSelected)));
  document.getElementById("splitCut").addEventListener("click", () => doCopy(true, Array.from(splitSelected)));
  function pasteIntoSplit() {
    const destination = splitListing?.current_path;
    const epoch = splitEpoch;
    if (!destination || !splitOpen) return;
    return pasteToFolder(destination, () => splitOpen && splitEpoch === epoch && splitListing?.current_path === destination);
  }
  document.getElementById("splitPaste").addEventListener("click", pasteIntoSplit);

  document.getElementById("splitPane").addEventListener("keydown", e => {
    e.stopPropagation();
    if (e.target === splitAddress) return;
    const key = e.key.toLowerCase();
    if (e.ctrlKey && ["c", "x", "v"].includes(key)) {
      e.preventDefault();
      if (key === "v") pasteIntoSplit();
      else doCopy(key === "x", Array.from(splitSelected));
    }
  });

  // Details & Preview Pane
  function renderEmptyDetails() {
    document.getElementById("detailsEmpty").classList.remove("hidden");
    document.getElementById("detailsContent").classList.add("hidden");
  }

  async function inspectSingleSelection(path) {
    if (!detailsOpen) return;
    try {
      const info = await invoke("inspect_item_cmd", { path });
      if (selectedPaths.size !== 1 || !selectedPaths.has(path)) return;
      document.getElementById("detailsEmpty").classList.add("hidden");
      document.getElementById("detailsContent").classList.remove("hidden");

      const stage = document.getElementById("previewStage");
      if (info.preview_type === "image" && info.image_data_url) {
        stage.innerHTML = `<img src="${info.image_data_url}" alt="${esc(info.name)}" />`;
      } else if (info.preview_type === "text" && info.text_snippet != null) {
        stage.innerHTML = `<pre>${esc(info.text_snippet)}</pre>`;
      } else if (info.icon_data_url) {
        stage.innerHTML = `<img class="preview-jumbo-icon" src="${info.icon_data_url}" alt="${esc(info.name)}" draggable="false" />`;
      } else {
        stage.innerHTML = renderEntrySvg(info.icon_kind, "preview-big-icon");
      }

      document.getElementById("detName").textContent = info.name;
      document.getElementById("detKind").textContent = info.kind_label;
      document.getElementById("detSize").textContent = info.is_dir
        ? `${info.child_count ?? 0} รายการภายใน`
        : formatBytes(info.size_bytes);
      document.getElementById("detModified").textContent = info.modified_display;
      document.getElementById("detCreated").textContent = info.created_display;
      document.getElementById("detPath").textContent = info.path;

      document.getElementById("btnCopyPath").onclick = () => {
        navigator.clipboard.writeText(info.path);
        showToast("คัดลอกเส้นทางไฟล์แล้ว");
      };
    } catch (_) {
      renderEmptyDetails();
    }
  }

  // File Operations (Cut, Copy, Paste, Create, Rename, Delete)
  async function doCopy(isCut, explicitPaths = null) {
    if ((!folderReady && !explicitPaths) || clipboardBusy || pasteBusy) return;
    const paths = explicitPaths || Array.from(selectedPaths);
    if (!paths.length) return;
    clipboardBusy = true;
    ++clipboardRevision;
    updateNavAndToolbar();
    syncSplitButtons();
    try {
      const sequence = await invoke("write_file_clipboard", { paths, isCut, expectedSequence: null });
      clipboard = { paths, isCut, sequence };
      renderFolderEntries();
      showToast(`${isCut ? "ตัด" : "คัดลอก"} ${paths.length} รายการลงคลิปบอร์ด Windows`);
    } catch (err) {
      clipboard = { paths: [], isCut: false };
      renderFolderEntries();
      showToast(String(err), true);
    } finally {
      clipboardBusy = false;
      updateNavAndToolbar();
      syncSplitButtons();
    }
  }

  async function refreshClipboardMark() {
    if (clipboardBusy || pasteBusy || !clipboard.isCut) return;
    const revision = clipboardRevision;
    try {
      const latest = await invoke("read_file_clipboard");
      if (revision !== clipboardRevision || clipboardBusy || pasteBusy) return;
      if (latest.sequence !== clipboard.sequence) {
        clipboard = { paths: [], isCut: false };
        renderFolderEntries();
      }
    } catch (err) { console.debug("Clipboard state unavailable", err); }
  }
  window.addEventListener("focus", refreshClipboardMark);

  let transferRunning = false;
  let transferPoll = null;
  const transferPanel = document.getElementById("transferPanel");
  const transferCancel = document.getElementById("transferCancel");

  async function runTransfer(args) {
    if (transferRunning) throw Error("Another file transfer is already running");
    transferRunning = true;
    transferPanel.classList.remove("hidden");
    transferCancel.disabled = false;
    document.getElementById("transferTitle").textContent = args.isCut ? "Moving files" : "Copying files";
    document.getElementById("transferName").textContent = "Preparing…";
    document.getElementById("transferCounts").textContent = "";
    document.getElementById("transferBytes").textContent = "";
    const progress = document.getElementById("transferProgress");
    progress.removeAttribute("value");
    let last = null;
    let polling = false;
    async function poll() {
      if (polling || !transferRunning) return;
      polling = true;
      try {
        const state = await invoke("transfer_status");
        if (!state || !transferRunning) return;
        document.getElementById("transferName").textContent = state.current || "Preparing…";
        document.getElementById("transferCounts").textContent = state.completed + " / " + state.total + " items processed";
        const fraction = state.file_total > 0 ? Math.min(1, state.file_bytes / state.file_total) : 0;
        progress.value = state.file_total > 0 ? fraction * 100 : (state.completed / Math.max(1, state.total)) * 100;
        let info = state.file_total > 0 ? formatBytes(state.file_bytes) + " / " + formatBytes(state.file_total) + " · Current file" : "Batch progress";
        const now = performance.now();
        if (last && last.name === state.current && state.file_bytes >= last.bytes && now > last.time) {
          const speed = (state.file_bytes - last.bytes) * 1000 / (now - last.time);
          if (speed > 0) info += " · " + formatBytes(speed) + "/s";
        }
        last = { name: state.current, bytes: state.file_bytes, time: now };
        document.getElementById("transferBytes").textContent = info;
        if (state.cancelled) { transferCancel.disabled = true; transferCancel.textContent = "Cancelling…"; }
      } catch (err) { console.debug("Transfer status unavailable", err); }
      finally { polling = false; }
    }
    transferCancel.textContent = "Cancel";
    try {
      const result = invoke("transfer_files", { ...args, skipConflicts: preferences.conflictPolicy === "skip" });
      transferPoll = setInterval(poll, 200);
      const res = await result;
      return res;
    } finally {
      clearInterval(transferPoll);
      transferPoll = null;
      transferRunning = false;
      transferPanel.classList.add("hidden");
    }
  }
  transferCancel.addEventListener("click", async () => {
    transferCancel.disabled = true;
    transferCancel.textContent = "Cancelling…";
    try { await invoke("cancel_transfer"); }
    catch (err) { showToast(String(err), true); transferCancel.disabled = false; transferCancel.textContent = "Cancel"; }
  });
  window.__TAURI__.event.listen("transfer-close-blocked", () => {
    showToast("Cancel the transfer or wait for it to finish", true);
  }).catch(err => console.debug("Transfer close listener", err));

  function transferSummary(res) {
    return (res.cancelled ? "Cancelled · " : "") + res.processed_count + " completed" +
      (res.skipped_count ? " · " + res.skipped_count + " skipped" : "") +
      (res.errors?.length ? " · " + res.errors[0] : "");
  }

  let pasteBusy = false;
  async function doPaste() {
    const tab = activeTab();
    if (!folderReady || !tab || tab.path === HOME_PATH) return;
    const destination = tab.path;
    const epoch = navigationEpoch;
    await pasteToFolder(destination, () => folderReady && navigationEpoch === epoch && activeTab() === tab && tab.path === destination);
  }

  async function pasteToFolder(destination, isCurrent) {
    if (clipboardBusy || pasteBusy || !isCurrent()) return;
    pasteBusy = true;
    ++clipboardRevision;
    updateNavAndToolbar();
    syncSplitButtons();
    try {
      const submitted = await invoke("read_file_clipboard");
      if (!isCurrent()) return;
      if (!submitted.paths.length) {
        clipboard = { paths: [], isCut: false };
        renderFolderEntries();
        showToast("คลิปบอร์ด Windows ไม่มีรายการไฟล์");
        return;
      }
      const res = await runTransfer({
        sources: submitted.paths,
        destinationDir: destination,
        isCut: submitted.is_cut,
      });
      let clipboardError = "";
      if (submitted.is_cut && res.processed_paths?.length) {
        const moved = new Set(res.processed_paths);
        const remaining = submitted.paths.filter(path => !moved.has(path));
        try {
          const sequence = await invoke("write_file_clipboard", { paths: remaining, isCut: remaining.length > 0, expectedSequence: submitted.sequence });
          clipboard = { paths: remaining, isCut: remaining.length > 0, sequence };
        } catch (err) {
          clipboard = { paths: [], isCut: false };
          clipboardError = " · " + String(err);
        }
      }
      const errors = res.errors || [];
      showToast(transferSummary(res) + clipboardError, Boolean(errors.length || clipboardError || res.cancelled));
      if (isCurrent()) await refreshAfterTransfer(destination, submitted.paths, submitted.is_cut);
    } catch (err) {
      showToast(String(err), true);
    } finally {
      pasteBusy = false;
      updateNavAndToolbar();
      syncSplitButtons();
    }
  }

  async function refreshAfterTransfer(destination, sources, isCut) {
    const parents = new Set(isCut ? sources.map(path => path.slice(0, path.lastIndexOf("\\") + 1).replace(/\\$/, "").toLowerCase()) : []);
    const relevant = path => {
      const clean = path?.replace(/\\+$/, "").toLowerCase();
      return clean && (clean === destination.replace(/\\+$/, "").toLowerCase() || parents.has(clean));
    };
    const jobs = [];
    if (folderReady && relevant(activeTab()?.path)) jobs.push(loadActiveTab());
    if (splitOpen && splitListing && relevant(splitListing.current_path)) jobs.push(loadSplitFolder(splitListing.current_path));
    await Promise.all(jobs);
  }

  async function doDeleteSelected() {
    if (!folderReady || selectedPaths.size === 0) return;
    const targets = Array.from(selectedPaths);
    try {
      const res = await invoke("move_to_trash", { paths: targets });
      if (res.errors && res.errors.length > 0) {
        showToast(res.errors[0], true);
      } else {
        showToast(`ย้าย ${res.trashed_count} รายการลงถังขยะ Windows แล้ว`);
      }
      await loadActiveTab();
    } catch (err) {
      showToast(String(err), true);
    }
  }

  // Modal Helper
  const modalBackdrop = document.getElementById("modalBackdrop");
  function closeModal() {
    modalBackdrop.classList.add("hidden");
    document.getElementById("modalCard").classList.remove("settings-card");
  }
  document.getElementById("modalCloseBtn").addEventListener("click", closeModal);
  modalBackdrop.addEventListener("click", (e) => {
    if (e.target === modalBackdrop) closeModal();
  });

  function openSettings() {
    document.getElementById("modalCard").classList.add("settings-card");
    document.getElementById("modalTitle").textContent = "Settings";
    const body = document.getElementById("modalBody");
    const footer = document.getElementById("modalFooter");
    body.innerHTML = `
      <div class="settings-section-title">Appearance</div>
      <div class="settings-row"><span>Theme</span>
        <div class="settings-segment" role="group" aria-label="Theme">
          <label><input type="radio" name="settingsTheme" value="dark"><span>Dark</span></label>
          <label><input type="radio" name="settingsTheme" value="light"><span>Light</span></label>
          <label><input type="radio" name="settingsTheme" value="system"><span>System</span></label>
        </div>
      </div>
      <div class="settings-row"><span>File view</span>
        <div class="settings-segment" role="group" aria-label="File view">
          <label><input type="radio" name="settingsView" value="details"><span>Details</span></label>
          <label><input type="radio" name="settingsView" value="grid"><span>Grid</span></label>
          <label><input type="radio" name="settingsView" value="grid-xl"><span>Large</span></label>
        </div>
      </div>
      <label class="settings-row"><span>Show hidden files</span><input id="settingsHidden" type="checkbox"></label>
      <label class="settings-row"><span>Show details pane</span><input id="settingsDetails" type="checkbox"></label>
      <div class="settings-section-title">Behavior</div>
      <label class="settings-row"><span>Restore tabs on startup</span><input id="settingsRestore" type="checkbox"></label>
      <div class="settings-row"><span>File name conflicts</span>
        <div class="settings-segment" role="group" aria-label="File name conflicts">
          <label><input type="radio" name="settingsConflict" value="keep"><span>Keep both</span></label>
          <label><input type="radio" name="settingsConflict" value="skip"><span>Skip</span></label>
        </div>
      </div>
      <label class="settings-row"><span>Windows title bar (restart required)</span><input id="settingsNativeTitle" type="checkbox"></label>
      <p class="settings-hint">Uses standard Windows window controls after restarting Flux Explorer. Windows 11 manages Snap Layout.</p>
      <p class="settings-hint">Session restore stores up to 32 folder paths locally in this Windows profile. Turning it off removes the saved session. UNC paths are not restored.</p>
      <div class="settings-section-title">Windows integration</div>
      <div class="settings-row"><span>Default folder manager</span><button class="cmd-btn" id="settingsFolderDefault" type="button" disabled>Checking…</button></div>
      <p class="settings-hint" id="folderDefaultHint">Optional folder and drive integration. Requires the installed app. Does not replace the Windows desktop shell.</p>
      <div class="settings-about">Flux Explorer · v0.8.1 · Rust + Tauri</div>`;
    footer.innerHTML = '<button class="cmd-btn" id="settingsCancel" type="button">Cancel</button><button class="btn-solid" id="settingsSave" type="button">Save</button>';
    const selectOption = (name, value) => {
      const input = body.querySelector('input[name="' + name + '"][value="' + value + '"]');
      if (input) input.checked = true;
    };
    selectOption("settingsTheme", preferences.theme);
    selectOption("settingsView", viewMode);
    selectOption("settingsConflict", preferences.conflictPolicy || "keep");
    document.getElementById("settingsHidden").checked = showHidden;
    document.getElementById("settingsDetails").checked = detailsOpen;
    document.getElementById("settingsRestore").checked = preferences.restoreTabs;
    document.getElementById("settingsNativeTitle").checked = preferences.nativeTitleBar;
    const folderButton = document.getElementById("settingsFolderDefault");
    const folderHint = document.getElementById("folderDefaultHint");
    async function refreshFolderDefault() {
      try {
        const state = await invoke("folder_default_status");
        if (!folderButton.isConnected) return;
        const restoring = state.enabled || state.partial;
        folderButton.textContent = restoring ? "Restore Windows default" : "Set as default";
        folderButton.disabled = !restoring && !state.installed;
        folderHint.textContent = restoring
          ? "Flux Explorer owns a folder association. Restore it before moving or deleting the app."
          : state.installed ? "Opt in to opening normal folders and drives with Flux. Win+E and direct Explorer calls may still use Windows Explorer."
          : "Install Flux Explorer using its installer to enable this feature.";
        folderButton.onclick = async () => {
          if (folderButton.disabled) return;
          if (!restoring && !window.confirm("Use Flux Explorer to open normal folders and drives for your Windows account? You can restore the previous Windows behavior here.")) return;
          folderButton.disabled = true;
          try {
            await invoke("set_folder_default", {enabled: !restoring});
            showToast(restoring ? "Windows folder default restored" : "Flux Explorer folder default enabled");
          } catch (err) { showToast(String(err), true); }
          await refreshFolderDefault();
        };
      } catch (err) {
        if (folderButton.isConnected) {
          folderButton.textContent = "Unavailable";
          folderHint.textContent = String(err);
        }
      }
    }
    refreshFolderDefault();
    document.getElementById("settingsCancel").onclick = closeModal;
    document.getElementById("settingsSave").onclick = (event) => {
      const button = event.currentTarget;
      if (button.disabled) return;
      button.disabled = true;
      const nativeTitleBar = document.getElementById("settingsNativeTitle").checked;
      const restartRequired = nativeTitleBar !== preferences.nativeTitleBar;
      // Apply window decorations only at startup: live toggling can leave an inconsistent Win32 frame.
      preferences.nativeTitleBar = nativeTitleBar;
      preferences.theme = body.querySelector('input[name="settingsTheme"]:checked').value;
      preferences.conflictPolicy = body.querySelector('input[name="settingsConflict"]:checked').value;
      preferences.restoreTabs = document.getElementById("settingsRestore").checked;
      viewMode = body.querySelector('input[name="settingsView"]:checked').value;
      const hiddenChanged = showHidden !== document.getElementById("settingsHidden").checked;
      showHidden = document.getElementById("settingsHidden").checked;
      detailsOpen = document.getElementById("settingsDetails").checked;
      applyTheme();
      applyDetailsPreference();
      syncViewFlyoutUI();
      const saved = savePreferences();
      const sessionSaved = saveSession();
      closeModal();
      if (hiddenChanged) loadActiveTab();
      else if (folderReady) { contentPane.scrollTop = 0; renderFolderEntries(); }
      showToast(saved && sessionSaved ? (restartRequired ? "Settings saved · Restart Flux Explorer to change the title bar" : "Settings saved") : "Settings applied but local storage failed", !(saved && sessionSaved));
    };
    modalBackdrop.classList.remove("hidden");
    body.querySelector('input[name="settingsTheme"]:checked').focus();
  }

  function openPromptModal(title, defaultValue, confirmLabel, onConfirm, targetRequired = false) {
    document.getElementById("modalTitle").textContent = title;
    const body = document.getElementById("modalBody");
    const footer = document.getElementById("modalFooter");

    body.innerHTML = `<input type="text" id="modalPromptInput" class="modal-input" value="${esc(defaultValue)}" spellcheck="false" />`;
    footer.innerHTML = `
      <button class="cmd-btn" id="modalCancel" type="button">ยกเลิก</button>
      <button class="btn-solid" id="modalOk" type="button">${esc(confirmLabel)}</button>
    `;

    modalBackdrop.classList.remove("hidden");
    const inp = document.getElementById("modalPromptInput");
    let targetInput;
    if (targetRequired) {
      const label = document.createElement("label");
      label.textContent = "เส้นทางเต็มของไฟล์หรือโฟลเดอร์ปลายทาง";
      targetInput = document.createElement("input");
      targetInput.className = "modal-input";
      targetInput.type = "text";
      label.append(targetInput);
      body.append(label);
    }
    inp.focus();
    const dotIdx = defaultValue.lastIndexOf(".");
    if (dotIdx > 0) inp.setSelectionRange(0, dotIdx);
    else inp.select();

    let submitting = false;
    const submit = async () => {
      const val = inp.value.trim();
      if (!val || submitting) return;
      if (targetInput && !targetInput.value.trim()) { targetInput.focus(); return; }
      submitting = true;
      try {
        await onConfirm(val, targetInput?.value.trim());
        if (inp.isConnected) closeModal();
      } catch (err) {
        showToast(String(err), true);
      } finally {
        submitting = false;
      }
    };

    document.getElementById("modalCancel").onclick = closeModal;
    document.getElementById("modalOk").onclick = submit;
    [inp, targetInput].filter(Boolean).forEach((input) => {
      input.addEventListener("keydown", (e) => {
        if (e.key === "Enter") submit();
        if (e.key === "Escape") closeModal();
      });
    });
  }

  function promptNewFolder() {
    const tab = activeTab();
    if (!tab || tab.path === HOME_PATH) return;
    openPromptModal("สร้างโฟลเดอร์ใหม่", "New folder", "สร้างโฟลเดอร์", async (name) => {
      try {
        await invoke("create_folder_cmd", { parentPath: tab.path, name });
        await loadActiveTab();
      } catch (err) {
        showToast(String(err), true);
      }
    });
  }

  function promptNewFile() {
    const tab = activeTab();
    if (!tab || tab.path === HOME_PATH) return;
    openPromptModal("สร้างไฟล์ใหม่", "notes.txt", "สร้างไฟล์", async (name) => {
      try {
        await invoke("create_file_cmd", { parentPath: tab.path, name });
        await loadActiveTab();
      } catch (err) {
        showToast(String(err), true);
      }
    });
  }

  function startInlineRename(targetPath) {
    cancelPendingSlowRename();
    const rowEl = Array.from(document.querySelectorAll(".file-row, .grid-tile")).find(
      (el) => el.dataset.path === targetPath
    );
    const labelEl = rowEl?.querySelector(".entry-label");
    const isDir = rowEl?.dataset.dir === "1";
    const currentName = folderTitleFromPath(targetPath);

    if (!rowEl || !labelEl) {
      openPromptModal("เปลี่ยนชื่อ", currentName, "บันทึกชื่อใหม่", async (newName) => {
        try {
          await invoke("rename_item_cmd", { path: targetPath, newName });
          await loadActiveTab();
        } catch (err) {
          showToast(String(err), true);
        }
      });
      return;
    }

    activeInlineRename = true;
    const isGrid = rowEl.classList.contains("grid-tile");
    const input = document.createElement("input");
    input.type = "text";
    input.className = "inline-rename-input";
    input.value = currentName;
    input.spellcheck = false;

    ["click", "dblclick", "mousedown", "contextmenu"].forEach((evName) => {
      input.addEventListener(evName, (ev) => ev.stopPropagation());
    });

    labelEl.replaceWith(input);
    input.focus();

    const dotIdx = !isDir ? currentName.lastIndexOf(".") : -1;
    if (dotIdx > 0) input.setSelectionRange(0, dotIdx);
    else input.select();

    let settled = false;
    const restoreOriginal = () => {
      if (settled) return;
      settled = true;
      activeInlineRename = false;
      const restored = document.createElement(isGrid ? "div" : "span");
      restored.className = isGrid ? "grid-tile-name entry-label" : "entry-label";
      restored.textContent = currentName;
      if (input.isConnected) input.replaceWith(restored);
      scheduleVirtualRender();
    };

    const commitRename = async () => {
      if (settled) return;
      const nextName = input.value.trim();
      if (!nextName || nextName === currentName) {
        restoreOriginal();
        return;
      }
      settled = true;
      activeInlineRename = false;
      try {
        const renamedPath = await invoke("rename_item_cmd", {
          path: targetPath,
          newName: nextName,
        });
        await loadActiveTab();
        selectedPaths.clear();
        selectedPaths.add(renamedPath);
        lastSingleSelect = { path: renamedPath, at: performance.now() };
        syncSelectionClasses();
        updateNavAndToolbar();
        updateStatusBar();
        inspectSingleSelection(renamedPath);
      } catch (err) {
        showToast(String(err), true);
        const restored = document.createElement(isGrid ? "div" : "span");
        restored.className = isGrid ? "grid-tile-name entry-label" : "entry-label";
        restored.textContent = currentName;
        if (input.isConnected) input.replaceWith(restored);
      }
    };

    input.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") {
        ev.preventDefault();
        ev.stopPropagation();
        commitRename();
      } else if (ev.key === "Escape") {
        ev.preventDefault();
        ev.stopPropagation();
        restoreOriginal();
      }
    });

    input.addEventListener("blur", () => {
      commitRename();
    });
  }

  function promptRenameSelected() {
    if (selectedPaths.size !== 1) return;
    const targetPath = Array.from(selectedPaths)[0];
    startInlineRename(targetPath);
  }

  // Smart Tools Modals (Organize + Undo + Duplicates right inside Explorer!)
  async function openSmartOrganizeModal() {
    const tab = activeTab();
    if (!folderReady || !tab || tab.path === HOME_PATH) return;
    try {
      const folderPath = tab.path;
      const [report, history, watcher] = await Promise.all([
        invoke("preview_organize", { folderPath, includeOthers: false }),
        invoke("get_history", { folderPath }),
        invoke("watcher_status"),
      ]);
      if (activeTab() !== tab || tab.path !== folderPath) return;
      const latestUndo = history.find((h) => !h.undone);

      document.getElementById("modalTitle").textContent = "จัดหมวดหมู่ไฟล์อัตโนมัติ";
      const body = document.getElementById("modalBody");
      const footer = document.getElementById("modalFooter");

      if (report.total_files === 0) {
        body.innerHTML = `<div style="color:var(--text-secondary)">ไม่พบไฟล์ที่ต้องคัดแยกในโฟลเดอร์นี้ (เป็นระเบียบอยู่แล้ว)</div>`;
      } else {
        body.innerHTML = `
          <div>พบ <strong>${report.total_files} ไฟล์</strong> (${formatBytes(report.total_bytes)}) พร้อมคัดแยกเข้าโฟลเดอร์ย่อย:</div>
          <div class="modal-list">
            ${report.items
              .map(
                (it) => `
              <div class="modal-list-row">
                <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(it.file_name)}</span>
                <span class="mono" style="color:var(--win-blue);flex-shrink:0">&rarr; ${esc(it.target_folder)}/</span>
              </div>
            `
              )
              .join("")}
          </div>
        `;
      }

      if (watcher.active) {
        const status = document.createElement("div");
        status.textContent = `กำลังเฝ้าดู ${watcher.watched_folder} · จัดแล้ว ${watcher.auto_organized_files} ไฟล์`;
        body.append(status);
      }
      footer.innerHTML = `
        <button class="cmd-btn" id="btnWatchFolder" type="button">${watcher.active ? "หยุดเฝ้าดู" : "เฝ้าดูและจัดหมวดหมู่โฟลเดอร์นี้"}</button>
        ${
          latestUndo
            ? `<button class="cmd-btn" id="btnModalUndo" type="button" ${watcher.watched_folder === folderPath ? 'disabled title="หยุดเฝ้าดูก่อนย้อนกลับ"' : ""}>ย้อนกลับ (${latestUndo.moves.filter((m) => !m.restored).length} ไฟล์)</button>`
            : ""
        }
        <button class="cmd-btn" id="btnModalClose" type="button">ปิด</button>
        ${
          report.total_files > 0
            ? `<button class="btn-solid" id="btnModalRunOrg" type="button">จัดระเบียบทันที</button>`
            : ""
        }
      `;

      modalBackdrop.classList.remove("hidden");
      document.getElementById("btnModalClose").onclick = closeModal;

      const watchBtn = document.getElementById("btnWatchFolder");
      watchBtn.onclick = async () => {
        watchBtn.disabled = true;
        try {
          if (watcher.active) await invoke("stop_watcher");
          else await invoke("start_watcher", { folderPath });
          await loadActiveTab();
          await openSmartOrganizeModal();
        } catch (err) {
          showToast(String(err), true);
          watchBtn.disabled = false;
        }
      };

      const undoBtn = document.getElementById("btnModalUndo");
      if (undoBtn && latestUndo) {
        undoBtn.onclick = async () => {
          if (undoBtn.disabled || activeTab() !== tab || tab.path !== folderPath) return;
          undoBtn.disabled = true;
          try {
            const res = await invoke("undo_organize", { batchId: latestUndo.batch_id, folderPath });
            closeModal();
            const failed = res.failed_files;
            showToast(`คืนแล้ว ${res.restored_count} ไฟล์` +
              (failed.length ? ` · ค้าง ${failed.length} ไฟล์: ${failed[0]}` : ""), failed.length > 0);
            await loadActiveTab();
          } catch (err) {
            showToast(String(err), true);
            undoBtn.disabled = false;
          }
        };
      }

      const runBtn = document.getElementById("btnModalRunOrg");
      if (runBtn) {
        runBtn.onclick = async () => {
          if (runBtn.disabled || activeTab() !== tab || tab.path !== folderPath) return;
          runBtn.disabled = true;
          try {
            const batch = await invoke("execute_organize", {
              folderPath,
              includeOthers: false,
              reviewedItems: report.items,
            });
            closeModal();
            showToast(`จัดระเบียบ ${batch.moved_count} ไฟล์ · ข้าม ${batch.skipped_locked} รายการ`, batch.skipped_locked > 0);
            await loadActiveTab();
          } catch (err) {
            showToast(String(err), true);
            runBtn.disabled = false;
          }
        };
      }
    } catch (err) {
      showToast(String(err), true);
    }
  }

  async function openDuplicatesModal() {
    const tab = activeTab();
    if (!tab || tab.path === HOME_PATH) return;
    if (!folderReady) return;
    const nav = navigationEpoch;
    const folderPath = tab.path;
    showToast("กำลังสแกนหาไฟล์ซ้ำด้วย SHA-256...");
    try {
      const report = await invoke("scan_duplicates", {
        folderPath: tab.path,
        recursive: true,
        minSizeKb: 0,
      });
      if (nav !== navigationEpoch || activeTab() !== tab || tab.path !== folderPath) return;

      document.getElementById("modalTitle").textContent = "ผลสแกนไฟล์ซ้ำ (SHA-256)";
      const body = document.getElementById("modalBody");
      const footer = document.getElementById("modalFooter");

      const copyPaths = [];
      report.groups.forEach((g) => {
        g.files.forEach((f) => {
          if (!f.is_oldest) copyPaths.push(f.path);
        });
      });

      if (report.groups.length === 0) {
        body.innerHTML = `<div style="color:var(--text-secondary)">สแกนแล้ว ${report.scanned_files} ไฟล์ (${report.duration_ms} ms) — ไม่พบไฟล์ซ้ำในโฟลเดอร์นี้</div>`;
      } else {
        body.innerHTML = `
          <div>พบไฟล์ซ้ำ <strong>${report.duplicate_files_count} สำเนา</strong> คืนพื้นที่ได้ <strong>${formatBytes(report.reclaimable_bytes)}</strong> (ใช้เวลา ${report.duration_ms} ms)</div>
          <div class="modal-list">
            ${report.groups
              .map((g) =>
                g.files
                  .map(
                    (f) => `
                  <div class="modal-list-row">
                    <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap" title="${esc(f.path)}">
                      ${esc(f.file_name)} <span style="color:var(--text-muted)">(${esc(f.parent_dir)})</span>
                    </span>
                    <span style="flex-shrink:0;color:${f.is_oldest ? "var(--win-blue)" : "var(--danger)"}">
                      ${f.is_oldest ? "เก็บต้นฉบับ" : "สำเนาซ้ำ"}
                    </span>
                  </div>
                `
                  )
                  .join("")
              )
              .join("")}
          </div>
        `;
      }

      footer.innerHTML = `
        <button class="cmd-btn" id="btnDupClose" type="button">ปิด</button>
        ${
          copyPaths.length > 0
            ? `<button class="btn-solid" id="btnTrashCopies" type="button">ย้ายสำเนาซ้ำ (${copyPaths.length}) ลงถังขยะ</button>`
            : ""
        }
      `;

      modalBackdrop.classList.remove("hidden");
      document.getElementById("btnDupClose").onclick = closeModal;
      const trashBtn = document.getElementById("btnTrashCopies");
      if (trashBtn) {
        trashBtn.onclick = async () => {
          if (trashBtn.disabled || nav !== navigationEpoch || activeTab() !== tab || tab.path !== folderPath) return;
          trashBtn.disabled = true;
          try {
            const res = await invoke("recycle_verified_duplicates", { groups: report.groups });
            closeModal();
            showToast(`ย้ายลงถังขยะ ${res.trashed_count} ไฟล์` + (res.errors.length ? ` · ข้าม ${res.errors.length}: ${res.errors[0]}` : ""), res.errors.length > 0);
            await loadActiveTab();
          } catch (err) {
            showToast(String(err), true);
            trashBtn.disabled = false;
          }
        };
      }
    } catch (err) {
      showToast(String(err), true);
    }
  }

  // Context Menu & Pin Context Menu
  const ctxMenu = document.getElementById("contextMenu");
  const createButton = document.getElementById("ctxCreate");
  const createMenu = document.getElementById("ctxCreateMenu");
  const createGroup = document.getElementById("ctxCreateGroup");
  const templates = {
    folder: ["folder", "folder"], shortcut: ["lnk", "app", "ทางลัดใหม่.lnk"],
    bitmap: ["bmp", "image", "ภาพใหม่.bmp"], mql5: ["mq5", "code", "Script.mq5"],
    text: ["txt", "text", "เอกสารใหม่.txt"], zip: ["zip", "archive", "แฟ้มใหม่.zip"],
  };
  const createItems = Array.from(createMenu.querySelectorAll("[data-create]"));
  const createIcons = [];
  for (const item of createItems) {
    const kind = item.dataset.create;
    const [ext, icon, defaultName] = templates[kind];
    const key = kind === "folder" ? "folder:standard" : "ext:." + ext;
    createIcons.push({key, is_dir: kind === "folder", extension: ext});
    item.insertAdjacentHTML("afterbegin", renderNativeOrFallbackIcon(key, icon));
    item.onclick = () => {
      const parentPath = activeTab()?.path;
      if (!parentPath || createButton.disabled) return;
      if (kind === "folder") { promptNewFolder(); return; }
      openPromptModal("สร้าง " + item.textContent.trim(), defaultName, "สร้าง", async (name, target) => {
        await invoke("create_template_cmd", {parentPath, name, kind, target});
        await loadActiveTab();
      }, kind === "shortcut");
    };
  }

  function hideCreateMenu() {
    createMenu.classList.add("hidden");
    createButton.setAttribute("aria-expanded", "false");
  }
  function showCreateMenu() {
    if (createButton.disabled) return;
    createMenu.classList.remove("hidden");
    createButton.setAttribute("aria-expanded", "true");
    hydrateIconsForRequests(createIcons);
    const row = createButton.getBoundingClientRect();
    const menu = ctxMenu.getBoundingClientRect();
    const w = createMenu.offsetWidth, h = createMenu.offsetHeight;
    createMenu.style.left = Math.max(0, menu.right + w - 8 <= innerWidth ? menu.right - 8 : menu.left - w + 8) + "px";
    createMenu.style.top = Math.max(0, Math.min(row.top - 4, innerHeight - h)) + "px";
  }
  createButton.onpointerenter = showCreateMenu;
  createButton.onclick = (event) => { event.stopPropagation(); showCreateMenu(); };
  createGroup.onpointerleave = hideCreateMenu;
  createGroup.onkeydown = (event) => {
    const index = createItems.indexOf(document.activeElement);
    if (["ArrowRight", "ArrowDown", "ArrowUp"].includes(event.key)) {
      showCreateMenu();
      const step = event.key === "ArrowUp" ? -1 : 1;
      createItems[index < 0 ? 0 : (index + step + createItems.length) % createItems.length].focus();
    } else if (event.key === "Escape" && createMenu.classList.contains("hidden")) {
      ctxMenu.classList.add("hidden");
    } else if (event.key === "ArrowLeft" || event.key === "Escape") {
      hideCreateMenu();
      createButton.focus();
    } else return;
    event.preventDefault();
    event.stopPropagation();
  };
  const pinCtxMenu = document.getElementById("pinContextMenu");
  let pinCtxTargetPath = null;

  function openPinContextMenu(x, y, folderPath) {
    closeAllFlyouts();
    ctxMenu.classList.add("hidden");
    pinCtxTargetPath = folderPath;
    pinCtxMenu.classList.remove("hidden");
    pinCtxMenu.style.left = `${Math.min(x, window.innerWidth - 200)}px`;
    pinCtxMenu.style.top = `${Math.min(y, window.innerHeight - 140)}px`;
  }

  pinCtxMenu.querySelectorAll(".ctx-item").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const act = btn.dataset.pinAction;
      const target = pinCtxTargetPath;
      pinCtxMenu.classList.add("hidden");
      if (!target) return;
      if (act === "open") navigateTo(target);
      else if (act === "open-tab") createTab(target, true);
      else if (act === "unpin") await unpinFolder(target);
    });
  });

  function openContextMenu(x, y, isDir) {
    pinCtxMenu.classList.add("hidden");
    closeAllFlyouts();
    const hasSel = selectedPaths.size > 0;
    const singleFolder = isDir && selectedPaths.size === 1;
    const firstPath = Array.from(selectedPaths)[0];
    const alreadyPinned = singleFolder && isPathPinned(firstPath);
    const canCreate = currentListing && activeTab()?.path === currentListing.current_path && !isSearchMode;
    hideCreateMenu();
    createButton.disabled = !canCreate;

    ctxMenu.querySelector('[data-action="open"]').disabled = !hasSel;
    document.getElementById("ctxOpenNewTab").classList.toggle("hidden", !singleFolder);
    document.getElementById("ctxPinQuick").classList.toggle("hidden", !singleFolder || alreadyPinned);
    document.getElementById("ctxUnpinQuick").classList.toggle("hidden", !singleFolder || !alreadyPinned);

    ctxMenu.querySelector('[data-action="cut"]').disabled = !hasSel;
    ctxMenu.querySelector('[data-action="copy"]').disabled = !hasSel;
    ctxMenu.querySelector('[data-action="paste"]').disabled = !folderReady || clipboardBusy || pasteBusy;
    ctxMenu.querySelector('[data-action="rename"]').disabled = selectedPaths.size !== 1;
    ctxMenu.querySelector('[data-action="copy-path"]').disabled = selectedPaths.size !== 1;
    ctxMenu.querySelector('[data-action="delete"]').disabled = !hasSel;

    ctxMenu.classList.remove("hidden");
    const bounds = ctxMenu.getBoundingClientRect();
    ctxMenu.style.left = `${Math.max(0, Math.min(x, window.innerWidth - bounds.width))}px`;
    ctxMenu.style.top = `${Math.max(0, Math.min(y, window.innerHeight - bounds.height))}px`;
    if (canCreate) createButton.focus({preventScroll: true});
  }

  function dismissMenus() {
    hideCreateMenu();
    ctxMenu.classList.add("hidden");
    pinCtxMenu.classList.add("hidden");
    closeAllFlyouts();
  }

  window.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    if (!e.target.closest(".context-menu")) {
      hideCreateMenu();
      ctxMenu.classList.add("hidden");
      pinCtxMenu.classList.add("hidden");
    }
    if (!e.target.closest(".flyout-menu, #btnSortMenu, #btnViewMenu")) {
      closeAllFlyouts();
    }
  }, true);
  window.addEventListener("click", dismissMenus);

  ctxMenu.querySelectorAll("[data-action]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const act = btn.dataset.action;
      const firstPath = Array.from(selectedPaths)[0];
      ctxMenu.classList.add("hidden");

      if (act === "open" && firstPath) {
        const entry = displayedEntries.find((e) => e.path === firstPath);
        if (entry?.is_dir) navigateTo(firstPath);
        else invoke("open_item", { path: firstPath }).catch((err) => showToast(String(err), true));
      } else if (act === "open-tab" && firstPath) {
        createTab(firstPath, true);
      } else if (act === "pin-quick" && firstPath) {
        await pinFolder(firstPath);
      } else if (act === "unpin-quick" && firstPath) {
        await unpinFolder(firstPath);
      } else if (act === "cut") {
        doCopy(true);
      } else if (act === "copy") {
        doCopy(false);
      } else if (act === "paste") {
        await doPaste();
      } else if (act === "rename") {
        promptRenameSelected();
      } else if (act === "copy-path" && firstPath) {
        navigator.clipboard.writeText(firstPath);
        showToast("คัดลอกเส้นทางแล้ว");
      } else if (act === "terminal") {
        const dir = activeTab()?.path;
        if (dir && dir !== HOME_PATH) {
          invoke("open_terminal", { path: dir }).catch((err) => showToast(String(err), true));
        }
      } else if (act === "delete") {
        await doDeleteSelected();
      }
    });
  });

  // Top & Command Bar Event Bindings
  document.getElementById("newTabBtn").addEventListener("click", () => createTab(HOME_PATH, true));
  document.getElementById("navHomeBtn").addEventListener("click", () => navigateTo(HOME_PATH));

  document.getElementById("btnBack").addEventListener("click", () => {
    const tab = activeTab();
    if (tab && tab.historyIndex > 0) {
      tab.historyIndex -= 1;
      tab.path = tab.history[tab.historyIndex];
      loadActiveTab();
    }
  });

  document.getElementById("btnForward").addEventListener("click", () => {
    const tab = activeTab();
    if (tab && tab.historyIndex < tab.history.length - 1) {
      tab.historyIndex += 1;
      tab.path = tab.history[tab.historyIndex];
      loadActiveTab();
    }
  });

  document.getElementById("btnUp").addEventListener("click", () => {
    if (currentListing?.parent_path) navigateTo(currentListing.parent_path);
    else navigateTo(HOME_PATH);
  });

  document.getElementById("btnRefresh").addEventListener("click", () => loadActiveTab());
  document.getElementById("btnNewFolder").addEventListener("click", promptNewFolder);
  document.getElementById("btnNewFile").addEventListener("click", promptNewFile);
  document.getElementById("btnCut").addEventListener("click", () => doCopy(true));
  document.getElementById("btnCopy").addEventListener("click", () => doCopy(false));
  document.getElementById("btnPaste").addEventListener("click", doPaste);
  document.getElementById("btnRename").addEventListener("click", promptRenameSelected);
  document.getElementById("btnDelete").addEventListener("click", doDeleteSelected);
  document.getElementById("btnSmartOrganize").addEventListener("click", openSmartOrganizeModal);
  document.getElementById("btnFindDuplicates").addEventListener("click", openDuplicatesModal);
  document.getElementById("btnSettings").addEventListener("click", openSettings);

  document.getElementById("btnOpenTerminal").addEventListener("click", () => {
    const tab = activeTab();
    if (tab && tab.path !== HOME_PATH) {
      invoke("open_terminal", { path: tab.path }).catch((err) => showToast(String(err), true));
    }
  });

  // Custom Windows 11 Sort & View Flyout Menus
  const sortFlyout = document.getElementById("sortFlyout");
  const viewFlyout = document.getElementById("viewFlyout");

  function closeAllFlyouts() {
    sortFlyout.classList.add("hidden");
    viewFlyout.classList.add("hidden");
  }

  function toggleFlyoutBelow(btn, flyout) {
    const wasOpen = !flyout.classList.contains("hidden");
    closeAllFlyouts();
    ctxMenu.classList.add("hidden");
    if (wasOpen) return;

    const rect = btn.getBoundingClientRect();
    flyout.classList.remove("hidden");
    const maxX = window.innerWidth - 224;
    flyout.style.left = `${Math.min(rect.left, maxX)}px`;
    flyout.style.top = `${rect.bottom + 6}px`;
  }

  function syncSortFlyoutUI() {
    document.getElementById("sortBtnLabel").textContent = SORT_LABELS[sortMode] || "เรียงลำดับ";
    sortFlyout.querySelectorAll(".flyout-item[data-sort-val]").forEach((item) => {
      item.classList.toggle("active", item.dataset.sortVal === sortMode);
    });
  }

  function syncViewFlyoutUI() {
    viewFlyout.querySelectorAll(".flyout-item[data-view-val]").forEach((item) => {
      item.classList.toggle("active", item.dataset.viewVal === viewMode);
    });
    document.getElementById("flyoutHiddenCheck").classList.toggle("checked", showHidden);
  }

  document.getElementById("btnSortMenu").addEventListener("click", (e) => {
    e.stopPropagation();
    syncSortFlyoutUI();
    toggleFlyoutBelow(e.currentTarget, sortFlyout);
  });

  document.getElementById("btnViewMenu").addEventListener("click", (e) => {
    e.stopPropagation();
    syncViewFlyoutUI();
    toggleFlyoutBelow(e.currentTarget, viewFlyout);
  });

  sortFlyout.querySelectorAll(".flyout-item[data-sort-val]").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      sortMode = btn.dataset.sortVal;
      savePreferences();
      syncSortFlyoutUI();
      closeAllFlyouts();
      if (activeTab()?.path !== HOME_PATH) {
        applyFilterAndSort(isSearchMode ? displayedEntries : null);
      }
    });
  });

  viewFlyout.querySelectorAll(".flyout-item[data-view-val]").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      viewMode = btn.dataset.viewVal;
      savePreferences();
      contentPane.scrollTop = 0;
      syncViewFlyoutUI();
      closeAllFlyouts();
      if (activeTab()?.path !== HOME_PATH) renderFolderEntries();
    });
  });

  document.getElementById("flyoutHiddenToggle").addEventListener("click", (e) => {
    e.stopPropagation();
    showHidden = !showHidden;
    savePreferences();
    syncViewFlyoutUI();
    closeAllFlyouts();
    loadActiveTab();
  });

  document.getElementById("btnToggleDetails").addEventListener("click", (e) => {
    detailsOpen = !detailsOpen;
    applyDetailsPreference();
    savePreferences();
  });

  // Table Header Sort Clicks
  document.querySelectorAll(".file-table th[data-sort]").forEach((th) => {
    th.addEventListener("click", () => {
      const key = th.dataset.sort;
      if (key === "name") sortMode = sortMode === "name-asc" ? "name-desc" : "name-asc";
      else if (key === "date") sortMode = sortMode === "date-desc" ? "date-asc" : "date-desc";
      else if (key === "size") sortMode = sortMode === "size-desc" ? "size-asc" : "size-desc";
      else if (key === "type") sortMode = "type-asc";
      savePreferences();
      syncSortFlyoutUI();
      applyFilterAndSort(isSearchMode ? displayedEntries : null);
    });
  });

  // Search Input (Live Filter + Deep Search on Enter)
  const searchInput = document.getElementById("searchInput");
  const clearSearchBtn = document.getElementById("clearSearchBtn");

  searchInput.addEventListener("input", () => {
    ++searchEpoch;
    const q = searchInput.value.trim();
    clearSearchBtn.classList.toggle("hidden", !q);
    if (activeTab()?.path === HOME_PATH) return;
    isSearchMode = false;
    applyFilterAndSort();
  });

  searchInput.addEventListener("keydown", async (e) => {
    if (e.key === "Enter") {
      const tab = activeTab();
      const q = searchInput.value.trim();
      if (!folderReady || !tab || tab.path === HOME_PATH || !q) return;
      const epoch = ++searchEpoch;
      const nav = navigationEpoch;
      const path = tab.path;
      try {
        const found = await invoke("search_folder_cmd", {
          rootPath: tab.path,
          query: q,
          showHidden,
        });
        if (epoch !== searchEpoch || nav !== navigationEpoch || activeTab() !== tab || tab.path !== path || searchInput.value.trim() !== q) return;
        isSearchMode = true;
        applyFilterAndSort(found);
        updateNavAndToolbar();
      } catch (err) {
        showToast(String(err), true);
      }
    }
  });

  clearSearchBtn.addEventListener("click", () => {
    ++searchEpoch;
    searchInput.value = "";
    clearSearchBtn.classList.add("hidden");
    isSearchMode = false;
    applyFilterAndSort();
    updateNavAndToolbar();
  });

  // Keyboard Shortcuts (Explorer Standard)
  window.addEventListener("keydown", async (e) => {
    if (!ctxMenu.classList.contains("hidden") && ctxMenu.contains(document.activeElement)) return;
    if (!modalBackdrop.classList.contains("hidden")) return;
    if (splitOpen && document.getElementById("splitPane").contains(document.activeElement)) return;
    const tag = document.activeElement?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;

    if (e.ctrlKey && e.key.toLowerCase() === "t") {
      e.preventDefault();
      createTab(HOME_PATH, true);
    } else if (e.ctrlKey && e.key.toLowerCase() === "w") {
      e.preventDefault();
      if (activeTabId) closeTab(activeTabId);
    } else if (e.ctrlKey && e.key.toLowerCase() === "l") {
      e.preventDefault();
      enterAddressEditMode();
    } else if (e.ctrlKey && e.key.toLowerCase() === "a") {
      if (activeTab()?.path !== HOME_PATH) {
        e.preventDefault();
        displayedEntries.forEach((it) => selectedPaths.add(it.path));
        syncSelectionClasses();
        updateNavAndToolbar();
        updateStatusBar();
      }
    } else if (e.ctrlKey && e.key.toLowerCase() === "c") {
      e.preventDefault();
      doCopy(false);
    } else if (e.ctrlKey && e.key.toLowerCase() === "x") {
      e.preventDefault();
      doCopy(true);
    } else if (e.ctrlKey && e.key.toLowerCase() === "v") {
      e.preventDefault();
      await doPaste();
    } else if (e.key === "F2") {
      e.preventDefault();
      promptRenameSelected();
    } else if (e.key === "Delete") {
      e.preventDefault();
      await doDeleteSelected();
    } else if (e.key === "F5") {
      e.preventDefault();
      await loadActiveTab();
    } else if (e.altKey && e.key === "ArrowLeft") {
      document.getElementById("btnBack").click();
    } else if (e.altKey && e.key === "ArrowRight") {
      document.getElementById("btnForward").click();
    } else if ((e.altKey && e.key === "ArrowUp") || e.key === "Backspace") {
      document.getElementById("btnUp").click();
    } else if (e.key === "Enter" && selectedPaths.size === 1) {
      const p = Array.from(selectedPaths)[0];
      const item = displayedEntries.find((it) => it.path === p);
      if (item?.is_dir) navigateTo(p);
      else invoke("open_item", { path: p }).catch((err) => showToast(String(err), true));
    }
  });

  let folderRequestBusy = false;
  async function pollFolderRequests() {
    if (folderRequestBusy || transferRunning || pasteBusy || !modalBackdrop.classList.contains("hidden")) return;
    folderRequestBusy = true;
    try {
      const requests = await invoke("take_folder_requests");
      for (const folder of requests) {
        if (typeof folder !== "string") continue;
        const existing = tabs.find(t => t.path.toLowerCase() === folder.toLowerCase());
        if (existing) { activeTabId = existing.id; await loadActiveTab(); }
        else if (tabs.length === 1 && activeTab()?.path === HOME_PATH) { await navigateTo(folder); }
        else { createTab(folder, true); }
      }
    } catch (err) { console.warn("Folder launch request failed", err); }
    finally { folderRequestBusy = false; }
  }

  // Boot
  window.addEventListener("DOMContentLoaded", async () => {
    try { initWindowChrome(); } catch (err) { showToast(String(err), true); }
    try {
      await loadPreferences();
      systemOverview = await invoke("get_explorer_overview");
      renderSidebar();
      restoreTabsAtBoot();
      await pollFolderRequests();
      setInterval(pollFolderRequests, 1500);
    } catch (err) {
      showToast(String(err), true);
    }
  });
})();
