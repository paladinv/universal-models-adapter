/* Shared across model discovery, duplicate scans and optimization. */
const scanFoldersKey = "uma.scanFolders.v1";
const scanFoldersState = { initialized: false, items: [] };
const scanFolderPathKey = (path) => {
  const clean = path.replace(/\\/g, "/").replace(/\/+$/, "") || "/";
  return /^[a-z]:\//i.test(clean) ? clean.toLowerCase() : clean;
};
try {
  const saved = localStorage.getItem(scanFoldersKey);
  if (saved !== null) {
    const rows = JSON.parse(saved);
    if (!Array.isArray(rows)) throw new Error("Invalid folder list");
    const seen = new Set();
    scanFoldersState.items = rows.filter((f) => {
      if (!f || typeof f.path !== "string" || !f.path.trim() || seen.has(scanFolderPathKey(f.path))) return false;
      seen.add(scanFolderPathKey(f.path));
      return true;
    }).map((f) => ({ path: f.path, app: typeof f.app === "string" ? f.app : "Custom folder", apps: Array.isArray(f.apps) ? f.apps.filter((a) => typeof a === "string" && a.trim()) : null, selected: f.selected !== false }));
    scanFoldersState.initialized = true;
  }
} catch { /* A damaged preference must not prevent the app from opening. */ }
function persistScanFolders() {
  scanFoldersState.initialized = true;
  try { localStorage.setItem(scanFoldersKey, JSON.stringify(scanFoldersState.items)); }
  catch { notice("The folder list could not be saved. This session’s folders are still available.", true); }
}
function addScanFolders(rows) {
  for (const row of rows) {
    if (!row?.path) continue;
    const previous = scanFoldersState.items.find((f) => scanFolderPathKey(f.path) === scanFolderPathKey(row.path));
    if (!previous) scanFoldersState.items.push({ ...row, selected: row.selected !== false });
    else if (previous.apps && row.apps) {
      previous.apps = [...new Set([...previous.apps, ...row.apps])];
      previous.app = previous.apps.join(" / ");
    }
  }
  persistScanFolders();
}
function seedScanFolders(rows) {
  if (!scanFoldersState.initialized) addScanFolders(rows);
}
function detectedScanFolders() {
  return (state.engines || []).filter((e) => e.detected).flatMap((e) =>
    (e.scan_roots?.length ? e.scan_roots : [e.root]).filter(Boolean).map((path) => ({ path, app: e.name, apps: [e.name], selected: true })),
  );
}
function selectedScanFolders() {
  return scanFoldersState.items.filter((f) => f.selected).flatMap((f) =>
    (f.apps?.length ? f.apps : [f.app]).map((app) => ({ path: f.path, app })),
  );
}
function scanFolderListMarkup(disabled = false) {
  return `<div class="scan-folder-list" data-folder-list>${scanFoldersState.items.map((f, i) => `<div class="opt-folder"><label class="check-row"><input type="checkbox" data-scan-selected="${i}" ${f.selected ? "checked" : ""} ${disabled ? "disabled" : ""}><span><strong>${esc(f.app)}</strong><small class="path">${esc(f.path)}</small></span></label><label>App or source label<input data-scan-label="${i}" value="${esc(f.app)}" ${disabled ? "disabled" : ""}></label><button class="secondary" data-scan-remove="${i}" aria-label="Remove ${esc(f.path)}" ${disabled ? "disabled" : ""}>Remove</button></div>`).join("") || "<p>No folders in this list. Add folders to scan.</p>"}</div><p>Folders, source labels, and selections are saved on this device for the next launch. Removing a folder from this list leaves its files untouched.</p>`;
}
function wireScanFolderList(container, changed) {
  container.querySelectorAll("[data-scan-selected]").forEach((input) => {
    input.onchange = () => { scanFoldersState.items[+input.dataset.scanSelected].selected = input.checked; persistScanFolders(); changed?.(false); };
  });
  container.querySelectorAll("[data-scan-label]").forEach((input) => {
    input.oninput = () => { const f = scanFoldersState.items[+input.dataset.scanLabel]; f.app = input.value.trim() || "Custom folder"; f.apps = null; persistScanFolders(); };
  });
  container.querySelectorAll("[data-scan-remove]").forEach((control) => {
    control.onclick = () => { scanFoldersState.items.splice(+control.dataset.scanRemove, 1); persistScanFolders(); changed?.(true); };
  });
}
async function addPickedScanFolders(app = "Custom folder") {
  const result = await invoke("plugin:dialog|open", { options: { directory: true, multiple: true, title: "Add model folders to the scan list" } });
  const paths = Array.isArray(result) ? result : result ? [result] : [];
  addScanFolders(paths.map((path) => ({ path, app, selected: true })));
}
