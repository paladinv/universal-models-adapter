"use strict";
const $ = (s) => document.querySelector(s);
const invoke = invokeWithProgress;
const state = {
  page: "overview",
  unsloth: null,
  unslothArtifacts: [],
  unslothInspectRoot: "",
  library: localStorage.getItem("uma.library") || "",
  scan: [],
  warnings: [],
  duplicates: null,
  scanApp: "",
  hardware: null,
  discovery: {
    query: "",
    format: "all",
    comfortableOnly: false,
    models: null,
    next: null,
    warnings: [],
    error: "",
    loading: false,
  },
  compareSelection: [],
  comparison: null,
  playground: {
    modelKey: "",
    mode: "gpu",
    tokens: 256,
    paths: null,
    conversations: new Map(),
    draft: "",
    running: false,
    stopping: false,
    phase: "",
    error: "",
    active: null,
  },
  benchmark: {
    modelKey: "",
    mode: "gpu",
    tokens: 128,
    paths: null,
    running: false,
    cancelling: false,
    result: null,
    history: [],
    error: "",
  },
  downloads: null,
  downloading: false,

  catalog: { models: [], jobs: [], attachments: [] },
  engines: [],
  busy: false,
  filter: "",
  companion: null,
};
const format = (value) =>
  ({ gguf: "GGUF", safe_tensors: "SafeTensors", mlx: "MLX" })[value] || value;
const size = (bytes) => {
  if (!bytes) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const scale = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), 4);
  return `${(bytes / 1024 ** scale).toFixed(scale ? 1 : 0)} ${units[scale]}`;
};
const esc = (value) =>
  String(value ?? "").replace(
    /[&<>"']/g,
    (c) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        c
      ],
  );
const badge = (text, cls = "") =>
  `<span class="badge ${cls}">${esc(text)}</span>`;
const titles = {
  media: [
    "Image models",
    "Manage image assets, setups, sharing, and generation.",
  ],
  video: [
    "Video models",
    "Manage video assets, setups, sharing, and generation.",
  ],
  audio: [
    "Audio models",
    "Manage audio and speech assets, setups, sharing, and generation.",
  ],
  "media-optimization": [
    "Optimize media models",
    "Review centralization of image, video, and audio assets.",
  ],
  overview: ["Overview", "View your library, storage, and migration activity."],
  library: [
    "LLM models",
    "Manage language models and shared text encoders. Media generation has dedicated workspaces.",
  ],
  optimization: [
    "Optimize language models",
    "Scan your apps, review a suggested plan, and centralize compatible models.",
  ],
  duplicates: [
    "Duplicate models",
    "Compare byte-identical copies and preview how much space you can recover.",
  ],
  discover: [
    "Discover models",
    "Browse Hugging Face and find model variants that fit your device.",
  ],
  comparison: [
    "Compare models",
    "Compare selected variants, memory estimates and compatible AI applications.",
  ],
  activity: [
    "Downloads & Activity",
    "Track model downloads and pick up interrupted transfers.",
  ],
  playground: [
    "Local model playground",
    "Test prompts and chat with installed models on your device.",
  ],
  benchmarks: [
    "Inference benchmarks",
    "Measure local model loading, generation speed, and peak memory usage.",
  ],
  unsloth: [
    "Unsloth checkpoints",
    "Preserve training saves, adapters, and exports independently of active runs.",
  ],
  engines: [
    "AI applications",
    "Check applications and candidate model formats.",
  ],
  jobs: [
    "Migration history",
    "Review pending migrations, verify results and recover changes.",
  ],
  settings: [
    "Settings",
    "Manage the central library location and local preferences.",
  ],
};
function notice(message, error = false) {
  const node = $("#notice");
  node.hidden = !message;
  node.textContent = message;
  node.classList.toggle("error", error);
}
async function run(work) {
  if (state.busy) return;
  state.busy = true;
  $("#scan-button").disabled = true;
  try {
    await work();
  } catch (e) {
    notice(String(e), true);
  } finally {
    state.busy = false;
    $("#scan-button").disabled = false;
    render();
  }
}
async function refresh() {
  if (state.library)
    state.catalog = await invoke("library_catalog", { library: state.library });
  state.engines = await invoke("detect_engines");
  state.companion = await invoke("companion_status");
  if (state.unslothLibrary !== state.library) {
    state.unsloth = null;
    state.unslothArtifacts = [];
    state.unslothInspectRoot = "";
    state.unslothLibrary = state.library;
  }
  scheduleUnslothPolling();
}
async function pick(title) {
  return invoke("plugin:dialog|open", {
    options: { directory: true, multiple: false, title },
  });
}
async function chooseLibrary() {
  if (state.companion) {
    notice("Stop the desktop companion before changing libraries.", true);
    return;
  }
  if (
    mediaState.running ||
    state.playground.running ||
    state.benchmark.running ||
    state.downloading ||
    unslothPolling ||
    optimizationState.running
  ) {
    notice(
      "Wait for active local inference, downloads, or checkpoint capture before changing libraries.",
      true,
    );
    return;
  }
  const folder = await pick("Choose the central model library");
  if (!folder) return;
  if (state.library !== folder) {
    optimizationState.plan = null;
    optimizationState.plans = [];
    optimizationState.dirty = false;
    state.duplicates = null;
    state.downloads = null;
    state.benchmark.history = [];
    state.benchmark.result = null;
    state.benchmark.modelKey = "";
    state.playground.modelKey = "";
  }
  state.library = folder;
  localStorage.setItem("uma.library", folder);
  await refresh();
  if (state.page === "activity") {
    await refreshDownloads();
    scheduleDownloadPolling();
  } else {
    notice("Central library selected. Scan a model folder to get started.");
  }
}
async function scanFolder(root, app = "") {
  if (!root) return chooseScanFolders("models");
  addScanFolders([{ path: root, app: app || "Custom folder", selected: true }]);
  return scanModelFolders([{ path: root, app }]);
}
async function scanModelFolders(folders) {
  const roots = [...new Set(folders.map((f) => f.path))];
  if (!roots.length) throw new Error("Add or select at least one folder.");
  const models = new Map();
  const warnings = [];
  for (let i = 0; i < roots.length; i++) {
    notice(
      `Scanning folder ${i + 1} of ${roots.length}. Large model hashes may take several minutes.`,
    );
    try {
      const result = await invoke("scan_models", { path: roots[i] });
      result.models.forEach((m) => models.set(`${m.root}/${m.id}`, m));
      warnings.push(...result.warnings);
    } catch (error) {
      warnings.push(`${roots[i]}: ${error}`);
    }
  }
  state.scan = [...models.values()];
  const apps = [...new Set(folders.map((f) => f.app).filter(Boolean))];
  state.scanApp = apps.length === 1 ? apps[0] : "";
  state.warnings = warnings;
  if (state.page === "media-optimization")
    state.page = { image: "media", video: "video", audio: "audio" }[
      mediaState.workspace || "image"
    ];
  else if (!isMediaPage(state.page)) state.page = "library";
  notice(
    `Found ${state.scan.filter((m) => !m.media).length} language models and ${state.scan.filter((m) => m.media).length} media assets across ${roots.length} folders. Review each in its workspace before migration.`,
  );
}

function modal(markup, confirm, action) {
  $("#dialog-content").innerHTML = markup;
  $("#confirm-dialog").textContent = confirm;
  $("#confirm-dialog").hidden = !action;
  $("#confirm-dialog").disabled = false;
  $("#confirm-dialog").onclick = () => {
    $("#dialog").close();
    if (action) run(action);
  };
  $("#dialog").showModal();
}
$("#cancel-dialog").addEventListener("click", () => $("#dialog").close());
const empty = (title, body, action = "") =>
  `<div class="empty"><div class="icon">◇</div><h3>${esc(title)}</h3><p>${esc(body)}</p>${action}</div>`;
const button = (id, text, cls = "secondary") =>
  `<button type="button" id="${id}" class="${cls}">${esc(text)}</button>`;
function overview() {
  const stored = state.catalog.models.reduce(
    (sum, model) => sum + model.bytes,
    0,
  );
  const pending = state.catalog.jobs.filter(
    (job) => !["complete", "rolled_back"].includes(job.state),
  );
  const complete = state.catalog.jobs.filter((job) => job.state === "complete");
  const measured = complete.filter(
    (job) => job.allocation && !job.allocation.unavailable,
  );
  const net = measured.reduce((total, job) => total + netSavings(job), 0);
  const coverage =
    complete.length > measured.length
      ? "Measured completed migrations only"
      : "Net file allocation from completed migrations";
  const recovery = net < 0 ? `+${size(-net)} used` : size(net);
  return `<article class="panel hero"><img src="logo.svg" alt=""><div><h2>${state.library ? "Centralize and share your models" : "Choose a library folder"}</h2><p>${state.library ? "Scan your app folders, share compatible models across apps, and recover space from identical copies." : "Choose one central folder for your models, then build a saved list of app and custom folders to scan."}</p>${state.library ? button("find-duplicates", "Find duplicate models", "primary") : button("choose-library", "Choose library", "primary")}</div></article>
    <article class="panel"><div class="panel-header"><div><h2>Optimize existing models</h2><p>Scan LM Studio, Ollama, Unsloth, and Hugging Face caches. Review a plan to centralize, share, or convert models.</p></div>${button("optimize-existing", "Scan apps and plan", "primary")}</div></article>
    <div class="metrics"><article class="card"><div class="label">Disk space recovered</div><div class="metric mint">${complete.length && !measured.length ? "Unavailable" : recovery}</div><small>${coverage}</small></article><article class="card"><div class="label">Recovery backups</div><div class="metric">${size(state.catalog.backup_bytes)}</div><small>Allocated to retained originals</small></article><article class="card"><div class="label">Managed models</div><div class="metric">${state.catalog.models.length}</div><small>${size(stored)} logical bundle size</small></article></div>
    <article class="panel"><div class="panel-header"><h2>Migrations awaiting action</h2>${button("view-jobs", "View history")}</div>${
      pending.length
        ? pending
            .slice(0, 4)
            .map(
              (job) =>
                `<div class="row"><div class="grow"><strong>${esc(job.model.name)}</strong><small>${job.state === "preview" ? `${size(job.potential_reclaim_bytes)} estimated recovery` : esc(job.id)}</small></div>${badge(job.state.replaceAll("_", " "), "warn")}${jobControls(job)}</div>`,
            )
            .join("")
        : empty(
            "No pending migrations",
            "You can review completed migrations in history.",
          )
    }</article>`;
}

function netSavings(job) {
  return job.allocation.released_bytes - job.allocation.staged_bytes;
}

async function chooseScanFolders(mode = "duplicates") {
  seedScanFolders(detectedScanFolders());
  modal(
    `<h2>Choose folders to scan</h2><p>Build a saved list of model folders for all your apps.</p><div id="scan-folders">${scanFolderListMarkup()}</div><div class="actions">${button("add-scan-folder", "Add folder")}${button("add-detected-folders", "Add detected folders")}</div>`,
    mode === "models" ? "Scan selected folders" : "Scan for duplicates",
    async () => {
      const folders = selectedScanFolders();
      if (!folders.length)
        throw new Error("Add or select at least one source folder.");
      if (mode === "models") return scanModelFolders(folders);
      notice(
        "Scanning for identical model files. Large folders may take several minutes.",
      );
      state.duplicates = await invoke("scan_duplicates", {
        library: state.library,
        folders,
      });
      state.page = "duplicates";
      notice("");
    },
  );
  const update = (redraw = false) => {
    if (redraw) $("#scan-folders").innerHTML = scanFolderListMarkup();
    wireScanFolderList($("#scan-folders"), update);
    $("#confirm-dialog").disabled = !selectedScanFolders().length;
  };
  $("#add-scan-folder").onclick = () =>
    run(async () => {
      await addPickedScanFolders();
      update(true);
    });
  $("#add-detected-folders").onclick = () => {
    addScanFolders(detectedScanFolders());
    update(true);
  };
  update();
}

function chooseApplication(action) {
  modal(
    `<h2>Which app uses this folder?</h2><p>Enter the app or runtime you’ll use to verify the model.</p><div class="fields"><label>Application or runtime<input id="migration-app" list="migration-apps" autocomplete="off" autofocus></label><datalist id="migration-apps">${state.engines.map((engine) => `<option value="${esc(engine.name)}"></option>`).join("")}</datalist></div>`,
    "Continue",
    () => action($("#migration-app").value.trim()),
  );
  const input = $("#migration-app");
  $("#confirm-dialog").disabled = true;
  input.oninput = () => {
    $("#confirm-dialog").disabled = !input.value.trim();
  };
}

function duplicates() {
  const { groups, warnings } = state.duplicates;
  return `<section class="panel"><div class="panel-header"><h2>Duplicate groups</h2>${button("find-duplicates", "Scan again")}</div>
    ${warnings.length ? `<div class="warning">${warnings.map(esc).join("<br>")}</div>` : ""}
    ${
      groups.length
        ? groups
            .map((group, index) => {
              const eligible = group.copies.filter(
                (copy) => copy.on_library_volume,
              ).length;
              const blocked = eligible !== group.copies.length;
              const canPreview =
                eligible &&
                (!blocked || group.already_in_library || eligible > 1);
              return `<article class="duplicate-group"><div class="row"><div class="grow"><h3>${esc(group.copies[0].model.name)}</h3><small>${group.copies.length} model locations · ${esc(format(group.copies[0].model.format))}</small></div><div><strong>${size(group.estimated_recovery)}</strong><small>Estimated recovery</small></div><button class="primary" data-duplicate="${index}" ${canPreview ? "" : "disabled"}>Preview migration</button></div>
        <ul class="copy-list">${group.copies.map((copy) => `<li><strong>${esc(copy.apps.join(", "))}</strong><small>${esc(copy.model.root)} · ${esc(copy.model.name)}</small>${copy.on_library_volume ? "" : badge("Outside the library volume", "warn")}</li>`).join("")}</ul>
        ${blocked ? `<p>Only locations on the library volume can be migrated together.</p>` : ""}
        ${group.already_in_library ? `<p>Matching payloads are already in the library.</p>` : ""}
      </article>`;
            })
            .join("")
        : empty(
            "No duplicate models found",
            "Try another app folder or add a folder you use for direct model paths.",
          )
    }
  </section>`;
}

async function previewMigration(copies) {
  const job = await invoke("preview_migration", {
    library: state.library,
    copies,
  });
  await refresh();
  const lowSpace =
    job.available_before != null && job.available_before < job.temporary_bytes;
  modal(
    `<h2>Preview migration</h2><p>${esc(job.model.name)}</p><div class="fields"><p>Estimated disk space recovered after verification <strong>${size(job.potential_reclaim_bytes)}</strong></p><p>Additional staging space <strong>${size(job.temporary_bytes)}</strong></p><p>Available on the library volume <strong>${job.available_before == null ? "Unavailable" : size(job.available_before)}</strong></p><p class="path">${esc(job.root)}</p></div>
    ${lowSpace ? '<p class="warning">Available space was below the staging requirement when this preview was created.</p>' : ""}
    <div class="fields"><h3>Apps to verify</h3>${job.verification.map((check) => `<div><strong>${esc(check.app)}</strong>${check.paths.map((path) => `<p class="path">${esc(path)}</p>`).join("")}</div>`).join("")}<p>Quit the listed apps before staging. Original paths will point to the shared files. Recovery backups stay available until each app generates a response.</p></div>`,
    "Stage migration",
    () => jobAction(job.id, "apply"),
  );
}
function modelRows(models, detected, accepts = isLanguageAsset) {
  const filtered = models.filter(
    (m) =>
      accepts(m) &&
      `${m.name} ${format(m.format)} ${m.media?.modality || ""} ${m.media?.role || ""} ${m.media?.family || ""}`
        .toLowerCase()
        .includes(state.filter.toLowerCase()),
  );
  return filtered.length
    ? `<div class="table-scroll"><table class="data-table"><thead><tr><th>Model</th><th>Format</th><th>Size</th><th>Action</th></tr></thead><tbody>${filtered.map((m) => `<tr><td><strong>${esc(m.name)}</strong>${modelUseMarkup(m)}<br><small>${esc(m.root)}</small></td><td>${badge(format(m.format))}</td><td>${size(m.bytes)}</td><td class="actions"><button class="secondary" data-detail="${models.indexOf(m)}" data-source="${detected ? "scan" : "catalog"}">Details</button>${!detected && !m.media && isSharedEncoder(m) ? `<button class="secondary" data-share-encoder="${esc(m.id)}">Share encoder with media app</button>` : ""}${detected ? `<button class="primary" data-migrate="${models.indexOf(m)}">Preview</button>` : `<button class="primary" data-attach="${models.indexOf(m)}">Share with app</button>`}</td></tr>`).join("")}</tbody></table></div>`
    : empty(
        "No models to display",
        "Scan a folder or select a different search term.",
      );
}
function library() {
  return `<div class="panel"><div class="panel-header"><h2>Discovered models</h2><div class="actions">${state.duplicates ? button("view-duplicates", "Duplicate scan results") : ""}<input id="search" class="search" placeholder="Search models" aria-label="Search models" value="${esc(state.filter)}"></div></div>${state.warnings.length ? `<details class="warning"><summary>Scan notes (${state.warnings.length})</summary><ul>${state.warnings.map((warning) => `<li>${esc(warning)}</li>`).join("")}</ul></details>` : ""}${modelRows(state.scan, true)}</div><div class="panel"><div class="panel-header"><h2>Central library</h2><div class="actions">${button("download-model", "Download model", "primary")}${button("choose-library", state.library ? "Change folder" : "Choose folder")}</div></div>${modelRows(state.catalog.models, false)}</div><article class="panel"><div class="panel-header"><h2>Managed engine references</h2>${button("verify-health", "Verify library")}</div>${
    (state.catalog.attachments || [])
      .filter(
        (a) =>
          a.state !== "detached" &&
          state.catalog.models.some(
            (m) => m.id === a.model_id && isLanguageAsset(m),
          ),
      )
      .map(
        (a) =>
          `<div class="row"><div class="grow"><strong>${esc(a.model_name)}</strong><small>${esc(a.root)} · ${esc(a.state)}</small></div><div class="actions"><button class="secondary" data-ref="${a.id}" data-ref-action="attach">Repair / resume</button><button class="danger" data-ref="${a.id}" data-ref-action="detach">Detach</button></div></div>`,
      )
      .join("") ||
    empty(
      "No engine references",
      "Use Share with app to create a reference in an engine model folder.",
    )
  }</article>`;
}
const referenceProblems = {
  missing: "Reference missing",
  occupied: "A file or link already occupies this path",
  folder_unavailable: "App folder is unavailable or has moved",
  inaccessible: "App path could not be accessed",
  shared_payload_unavailable: "Restore the shared library file first",
  ambiguous: "More than one model claims this path",
  migration_pending: "Finish the migration or undo for this path first",
};

async function checkLibraryHealth() {
  if (!state.library) {
    notice("Choose a central library first.", true);
    return;
  }
  notice("Checking library files and app references…");
  let health;
  try {
    health = await invoke("check_health", { library: state.library });
  } finally {
    notice("");
  }
  showIntegrityResults(health);
}

function showIntegrityResults(health, message = "", error = false) {
  const models = [...health].sort(
    (a, b) =>
      Number(a.healthy) - Number(b.healthy) || a.name.localeCompare(b.name),
  );
  const attention = models.filter((model) => !model.healthy).length;
  const markup = `<section id="integrity-results"><h2>Library integrity</h2>
    <p id="integrity-status" role="status" class="${error ? "integrity-error" : ""}">${esc(message)}</p>
    <p>${models.length ? `${attention} of ${models.length} models need attention.` : "No models to verify."}</p>
    ${models
      .map(
        (model, modelIndex) => `<section class="integrity-model">
      <div class="panel-header"><h3>${esc(model.name)}</h3>${badge(model.healthy ? "Verified" : "Needs attention", model.healthy ? "" : "warn")}</div>
      ${model.payload_issues.map((path) => `<div class="integrity-issue"><div><strong>Missing or changed library file</strong><p class="path">${esc(path)}</p></div></div>`).join("")}
      ${model.references
        .map(
          (reference, index) => `<div class="integrity-issue">
        <div><strong>${esc(referenceProblems[reference.problem] || "Reference needs attention")}</strong>
          <p class="path">${esc(reference.path)}</p>
          <small>${reference.kind === "migration" ? "Migrated app reference" : "Shared app reference"}</small></div>
        ${reference.repair ? `<button class="secondary" data-repair-model="${modelIndex}" data-repair-reference="${index}" aria-label="Repair reference at ${esc(reference.path)}">Repair</button>` : ""}
      </div>`,
        )
        .join("")}
      </section>`,
      )
      .join("")}</section>`;
  if ($("#integrity-results") && $("#dialog").open) {
    $("#dialog-content").innerHTML = markup;
  } else {
    modal(markup, null, null);
  }
  const results = $("#integrity-results");
  results.querySelectorAll("[data-repair-reference]").forEach((control) => {
    control.onclick = () =>
      run(async () => {
        const model = models[Number(control.dataset.repairModel)];
        const reference =
          model.references[Number(control.dataset.repairReference)];
        const status = $("#integrity-status");
        status.textContent = `Repairing ${reference.path}…`;
        status.classList.remove("integrity-error");
        results
          .querySelectorAll("[data-repair-reference]")
          .forEach((button) => {
            button.disabled = true;
          });
        let updated;
        let message;
        let failed = false;
        try {
          updated = await invoke("repair_reference", {
            library: state.library,
            repair: reference.repair,
          });
          message = `Repaired ${reference.path}`;
        } catch (error) {
          failed = true;
          message = String(error);
          try {
            [updated] = await invoke("check_health", {
              library: state.library,
              modelId: model.model_id,
            });
          } catch {
            // Keep the original findings visible if the path could not be checked again.
          }
        }
        if ($("#dialog").open && $("#integrity-results") === results) {
          showIntegrityResults(
            health.map((entry) =>
              entry.model_id === model.model_id && updated ? updated : entry,
            ),
            message,
            failed,
          );
          $("#cancel-dialog").focus();
        }
      });
  });
}

function engines() {
  return `<div class="grid">${state.engines.map((e) => `<article class="engine"><div class="icon">${esc(e.name.slice(0, 2).toUpperCase())}</div><div class="grow"><h3>${esc(e.name)}</h3>${badge(e.detected ? "Model folder found" : "Manual setup", e.detected ? "" : "muted")}<p>${esc(e.note)}</p><p class="path">${esc(e.root || "Use a direct model path")}</p>${e.detected ? `<div class="actions"><button class="secondary" data-engine="${esc(e.id)}">Scan model folder</button></div>` : ""}${e.id === "unsloth" ? `<div class="actions"><button class="secondary" data-unsloth-guide>Folder setup</button><button class="secondary" data-unsloth-open>Checkpoints and adapters</button></div>` : ""}</div></article>`).join("")}</div><div class="panel spaced-panel"><h2>Verification</h2><p>Candidate support depends on engine version, model architecture, and hardware. After migration, load the model in the application and run a prompt before releasing recoverable copies.</p></div>`;
}
function jobControls(job) {
  const verification = job.verification || [];
  const ready = verification.every((check) => check.confirmed);
  return `<div class="actions">
    ${["preview", "applying"].includes(job.state) ? `<button class="primary" data-job="${job.id}" data-action="${job.state === "preview" ? "preview" : "apply"}">${job.state === "preview" ? "Review preview" : "Resume staging"}</button>` : ""}
    ${job.state === "awaiting_verification" && verification.length ? `<button class="${ready ? "secondary" : "primary"}" data-job="${job.id}" data-action="verify">Verify apps (${verification.filter((check) => check.confirmed).length}/${verification.length})</button>` : ""}
    ${["awaiting_verification", "finalizing"].includes(job.state) ? `<button class="primary" data-job="${job.id}" data-action="finalize" ${ready ? "" : "disabled"}>${job.state === "finalizing" ? "Resume cleanup" : "Release backups"}</button>` : ""}
    ${!["rolled_back", "finalizing"].includes(job.state) ? `<button class="secondary" data-job="${job.id}" data-action="rollback">Undo</button>` : ""}
  </div>`;
}

function verifyApps(job) {
  modal(
    `<h2>Verify each app</h2><p>Load the model from its original location. Run a short prompt such as “Say hello” and check for a response before marking the app verified.</p><div class="fields">${job.verification
      .map(
        (check, index) =>
          `<label class="check-row"><input type="checkbox" name="verified-app" value="${index}" ${check.confirmed ? "checked" : ""}><span><strong>${esc(check.app)}</strong>${check.paths.map((path) => `<small>${esc(path)}</small>`).join("")}<small>I generated a response using the listed model location${check.paths.length === 1 ? "" : "s"}.</small></span></label>`,
      )
      .join("")}</div>`,
    "Save verification",
    async () => {
      const confirmed = [
        ...document.querySelectorAll('input[name="verified-app"]:checked'),
      ].map((field) => Number(field.value));
      await invoke("record_verification", {
        library: state.library,
        id: job.id,
        confirmed,
      });
      await refresh();
    },
  );
}

function jobs() {
  return `<article class="panel"><div class="panel-header"><h2>Migration transactions</h2>${button("refresh", "Refresh")}</div>${
    state.catalog.jobs.length
      ? state.catalog.jobs
          .map((job) => {
            const net =
              job.allocation && !job.allocation.unavailable
                ? netSavings(job)
                : null;
            const outcome =
              net == null
                ? "Disk space recovered unavailable"
                : net < 0
                  ? `${size(-net)} additional space used by the library`
                  : `${size(net)} disk space recovered`;
            return `<div class="row"><div class="grow"><strong>${esc(job.model.name)}</strong><small>${size(job.logical_bytes)} · ${esc(job.id)}</small>
        ${job.state === "complete" ? `<small>${outcome}</small>` : ""}
        ${badge(job.state.replaceAll("_", " "), ["complete", "rolled_back"].includes(job.state) ? "" : "warn")}</div>${jobControls(job)}</div>`;
          })
          .join("")
      : empty(
          "No transactions yet",
          "Preview a discovered model to begin a guided migration.",
        )
  }</article>`;
}
const memorySize = (bytes) =>
  bytes == null
    ? "Unknown"
    : bytes < 1024 ** 3
      ? `${Math.round(bytes / 1024 ** 2)} MiB`
      : `${(bytes / 1024 ** 3).toFixed(1)} GiB`;

function gpuMemory(gpu) {
  if (gpu.unified)
    return `${memorySize(gpu.shared_memory_bytes)} shared unified memory`;
  const dedicated = `${memorySize(gpu.dedicated_vram_bytes)} dedicated VRAM`;
  return gpu.shared_memory_bytes == null
    ? dedicated
    : `${dedicated} · ${memorySize(gpu.shared_memory_bytes)} shared system memory`;
}

function hardwarePanel() {
  const hardware = state.hardware;
  return `<article class="panel"><div class="panel-header"><h2>Device memory</h2>${button("check-hardware", hardware ? "Refresh hardware" : "Check hardware")}</div>
    ${
      hardware
        ? `<div class="row"><div class="grow"><strong>System RAM</strong></div><strong>${memorySize(hardware.ram_bytes)}</strong></div>
    ${hardware.gpus.map((gpu) => `<div class="row"><div class="grow"><strong>${esc(gpu.name)}</strong><small>${esc(gpuMemory(gpu))}</small></div></div>`).join("") || "<p>Graphics memory information is unavailable.</p>"}`
        : "<p>Check your RAM and graphics memory for local model inference.</p>"
    }</article>`;
}

const fitLabels = {
  comfortable: "Comfortable memory fit",
  tight: "Tight memory fit",
  unlikely: "Unlikely to fit",
  unknown: "Fit uncertain",
};

function fitRow(name, memory, fit) {
  return `<div class="row memory-row"><div class="grow"><strong>${esc(name)}</strong><small>${esc(memory)}${fit.budget_bytes == null ? "" : ` · ${memorySize(fit.budget_bytes)} estimated usable`}</small></div>${badge(fitLabels[fit.status] || "Fit uncertain", fit.status === "comfortable" ? "" : "warn")}</div>`;
}

function memoryConclusion(preview) {
  if (preview.gpus.some((gpu) => gpu.status === "comfortable")) {
    return "The selected model has a comfortable GPU memory estimate.";
  }
  if (preview.cpu.status === "comfortable") {
    return "The selected model fits comfortably in system RAM. CPU inference may be slower.";
  }
  if ([preview.cpu, ...preview.gpus].some((fit) => fit.status === "tight")) {
    return "This is a tight fit. A smaller variant or shorter context may help.";
  }
  if ([preview.cpu, ...preview.gpus].some((fit) => fit.status === "unknown")) {
    return "The available information is insufficient to establish a comfortable fit.";
  }
  return "The model likely exceeds the usable memory estimates. Consider a smaller variant.";
}

function memoryAssessment(preview) {
  if (!preview)
    return '<section class="memory-assessment"><h3>Hardware compatibility</h3><p>Hardware detection is unavailable. Memory fit could not be estimated.</p></section>';
  const hardware = preview.hardware;
  return `<section class="memory-assessment"><h3>Hardware compatibility</h3>
    <p class="memory-conclusion">${esc(memoryConclusion(preview))}</p>
    ${
      preview.complete_weight_sizes
        ? `<p>Model weights <strong>${memorySize(preview.known_weight_bytes)}</strong></p><p>Estimated working memory <strong>${memorySize(preview.minimum_bytes)}–${memorySize(preview.comfortable_bytes)}</strong></p>`
        : `<p>Some weight sizes are unavailable. Memory fit is uncertain${preview.known_weight_bytes ? ` (at least ${memorySize(preview.known_weight_bytes)} of weights)` : ""}.</p>`
    }
    ${fitRow("CPU / system RAM", memorySize(hardware.ram_bytes), preview.cpu)}
    ${hardware.gpus.map((gpu, index) => fitRow(gpu.name, gpuMemory(gpu), preview.gpus[index])).join("")}
    ${hardware.gpus.length ? "" : "<p>Graphics memory information is unavailable.</p>"}
    <small>Estimates assume one short text context and weights loaded at their downloaded precision. The usable budgets leave room for the system and GPU. Larger contexts, runtime conversions, or other running apps may need more memory. Actual speed and engine support vary.</small>
    </section>`;
}

function settings() {
  const c = state.companion;
  return `<article class="panel"><h2>Storage</h2><div class="setting"><div><h3>Central library folder</h3><p>${esc(state.library || "No folder selected")}</p></div>${button("choose-library", "Choose folder")}</div><div class="setting"><div><h3>Migration safety</h3><p>Backups remain until you confirm the model generated successfully in its original application.</p></div>${badge("Enabled")}</div></article>${hardwarePanel()}<article class="panel"><h2>Desktop companion</h2><p>Pair your mobile device over a private LAN or VPN. HTTPS requires a trusted certificate with a hostname or IP address matching the desktop.</p>${c ? `<div class="fields"><h3>Endpoint: https://${esc(c.address)}</h3><p>Pairing code: <strong>${esc(c.pairing_code || "Used or expired")}</strong></p><p>${c.device_count} paired devices. Pairing codes expire after five minutes.</p><div class="actions">${button("new-pair", "New pairing code")}${button("revoke-device", "Revoke devices")}${button("stop-server", "Stop endpoint", "danger")}${button("remote-refresh", "Refresh")}</div>${c.requests.map((r) => `<div class="row"><div class="grow"><strong>Remote request: ${esc(r.action)}</strong><small>Job ${esc(r.job)}</small></div><div class="actions"><button class="primary" data-request="${esc(r.id)}" data-approve="true">Review</button><button class="secondary" data-request="${esc(r.id)}" data-approve="false">Reject</button></div></div>`).join("")}</div>` : `<div class="fields"><label>Private listen address<input id="bind-address" placeholder="192.168.1.20:8443"></label>${button("start-server", "Select certificate and start", "primary")}</div>`}</article>`;
}
async function controlCompanion(action) {
  await invoke("companion_control", { action });
  await refresh();
}
async function startCompanion() {
  if (!state.library) {
    notice("Choose a central library first.", true);
    return;
  }
  const address = $("#bind-address").value.trim();
  const certificate = await invoke("plugin:dialog|open", {
    options: { multiple: false, title: "Select TLS certificate (PEM)" },
  });
  if (!certificate) return;
  const key = await invoke("plugin:dialog|open", {
    options: { multiple: false, title: "Select TLS private key (PEM)" },
  });
  if (!key) return;
  state.companion = await invoke("start_companion", {
    library: state.library,
    address,
    certificate,
    key,
  });
  notice(
    "Companion endpoint started. Enter the address and pairing code in the mobile app.",
  );
}
function wireCompanion() {
  $("#start-server")?.addEventListener("click", () => run(startCompanion));
  $("#new-pair")?.addEventListener("click", () =>
    run(() => controlCompanion("pair")),
  );
  $("#stop-server")?.addEventListener("click", () =>
    run(() => controlCompanion("stop")),
  );
  $("#revoke-device")?.addEventListener("click", () =>
    run(() => controlCompanion("revoke")),
  );
  $("#remote-refresh")?.addEventListener("click", () => run(refresh));
  document.querySelectorAll("[data-request]").forEach((b) => {
    b.onclick = () => {
      const req = state.companion.requests.find(
        (r) => r.id === b.dataset.request,
      );
      const approve = b.dataset.approve === "true";
      const action = async () => {
        await invoke("approve_remote", { id: req.id, approve });
        await refresh();
        notice(
          approve ? "Remote operation processed." : "Remote request rejected.",
        );
      };
      if (!approve) run(action);
      else
        modal(
          `<h2>Review remote request</h2><p>Apply ${esc(req.action)} to migration ${esc(req.job)}? Confirm actual inference before approving final cleanup.</p>`,
          "Approve",
          action,
        );
    };
  });
}
async function downloadDialog(prefill = {}) {
  if (state.downloading || hasActiveDownload()) {
    navigate("activity");
    return;
  }
  if (!state.library) {
    await chooseLibrary();
    if (!state.library) return;
  }
  modal(
    `<h2>Download from Hugging Face</h2><div class="fields"><label>Repository<input id="hf-repo" placeholder="owner/model" value="${esc(prefill.repo || "")}"></label><label>Revision<input id="hf-revision" value="${esc(prefill.revision || "main")}"></label><label>Access token (only for gated repositories)<input id="hf-token" type="password" autocomplete="off"></label></div><p>We resolve the revision to an immutable commit and show the files before downloading.</p>`,
    "Inspect repository",
    async () => {
      const repo = $("#hf-repo").value.trim();
      const revision = $("#hf-revision").value.trim();
      const token = $("#hf-token").value.trim();
      $("#hf-token").value = "";
      notice("Retrieving repository metadata…");
      const info = await invoke("hf_list", { repo, revision, token });
      selectDownloadVariant(
        info,
        token,
        repo === prefill.repo ? prefill.filename : undefined,
      );
    },
  );
}

function selectDownloadVariant(info, token, preferred) {
  const options = info.files.filter((file) => file.name.endsWith(".gguf"));
  modal(
    `<h2>Select model files</h2><p>${esc(info.repo)} · License: ${esc(info.license)}</p><p class="path">Revision ${esc(info.revision)}</p><div class="fields"><label>Model variant<select id="hf-file"><option value="">Complete SafeTensors / MLX checkpoint</option>${options.map((file) => `<option value="${esc(file.name)}">${esc(file.name)} · ${file.bytes == null ? "Size unavailable" : size(file.bytes)}</option>`).join("")}</select></label></div>`,
    "Preview download",
    async () => {
      const filename = $("#hf-file").value;
      const files = await invoke("hf_selection", {
        repository: info,
        filename,
      });
      const total = files.reduce((bytes, file) => bytes + (file.bytes || 0), 0);
      const uncertain = files.some((file) => file.bytes == null);
      notice("Checking device memory and model requirements…");
      let preview;
      try {
        preview = await invoke("model_memory_preview", { files });
        state.hardware = preview.hardware;
      } catch {
        // The download remains available when hardware information cannot be read.
      } finally {
        notice("");
      }
      modal(
        `<h2>Confirm download</h2><p>${esc(info.repo)} · ${files.length} files · ${uncertain ? "At least " : ""}${size(total)}</p><p>License: ${esc(info.license)}. Review the repository license and available disk space before proceeding.</p>
        ${memoryAssessment(preview)}<div class="actions">${button("another-variant", "Choose another variant")}</div>
        <div class="stack detail spaced-stack">${files.map((file) => `<div>${esc(file.name)} · ${file.bytes == null ? "Unknown size" : size(file.bytes)}</div>`).join("")}</div>`,
        "Download verified files",
        () =>
          startDownload("hf_download", {
            repo: info.repo,
            revision: info.revision,
            filename,
            token,
          }),
      );
      $("#another-variant").onclick = () => {
        $("#dialog").close();
        selectDownloadVariant(info, token, filename);
      };
    },
  );
  if (
    preferred !== undefined &&
    [...$("#hf-file").options].some((option) => option.value === preferred)
  ) {
    $("#hf-file").value = preferred;
  }
}

const downloadPhases = {
  preparing: "Checking repository",
  downloading: "Downloading",
  verifying: "Verifying",
  importing: "Adding to library",
  interrupted: "Interrupted",
  failed: "Failed",
  complete: "Complete",
};
const downloadIsActive = (job) =>
  ["preparing", "downloading", "verifying", "importing"].includes(job.phase);
const hasActiveDownload = () => state.downloads?.some(downloadIsActive);

function activity() {
  return `<article class="panel"><div class="panel-header"><h2>Model downloads</h2>${button("download-model", "Download model", "primary")}</div><div id="download-list">${downloadList()}</div></article>`;
}

function downloadList() {
  if (!state.library) {
    return empty(
      "Choose a library to start",
      "Download history is saved with your library.",
    );
  }
  if (!state.downloads) return "<p>Loading downloads…</p>";
  if (!state.downloads.length) {
    if (state.downloading) return "<p>Starting download…</p>";
    return empty(
      "No downloads yet",
      "Download a model from Hugging Face to track it here.",
    );
  }
  const busy = state.downloading || hasActiveDownload();
  return state.downloads
    .map((job) => {
      const retryable = ["failed", "interrupted"].includes(job.phase);
      const bytes = job.verified_bytes + job.file_bytes;
      const knownSize = job.total_bytes > 0;
      const received = knownSize
        ? `${size(bytes)} of ${size(job.total_bytes)}`
        : size(bytes);
      const progress =
        job.phase === "complete" || (!knownSize && !downloadIsActive(job))
          ? ""
          : `<progress aria-label="Download progress for ${esc(job.repo)}" ${knownSize ? `max="${job.total_bytes}" value="${Math.min(bytes, job.total_bytes)}"` : ""}></progress>`;
      return `<section class="download-job">
      <div class="panel-header"><div class="grow"><h3>${esc(job.repo)}</h3><p>${esc(job.filename || "SafeTensors / MLX checkpoint")}</p><small title="${esc(job.revision)}">Revision ${esc(job.revision.slice(0, 12))}</small></div>
      ${badge(downloadPhases[job.phase] || job.phase, retryable ? "warn" : "")}</div>
      ${progress}
      <p>${received}${job.total_files ? ` · ${job.verified_files} of ${job.total_files} files verified` : ""}</p>
      ${job.current_file ? `<p class="path">${retryable ? "Last file" : "Current file"} · ${esc(job.current_file)}</p>` : ""}
      ${job.error ? `<p class="download-error">${esc(job.error)}</p>` : ""}
      ${retryable ? `<div class="actions"><button class="secondary" data-retry-download="${esc(job.id)}" ${busy ? "disabled" : ""}>Retry download</button></div>` : ""}
      </section>`;
    })
    .join("");
}

function updateDownloadList() {
  const list = $("#download-list");
  if (!list) return;
  const focusedJob = document.activeElement?.dataset.retryDownload;
  list.innerHTML = downloadList();
  list.querySelectorAll("[data-retry-download]").forEach((control) => {
    if (control.dataset.retryDownload === focusedJob) control.focus();
  });
}

let downloadPoll = null;
let downloadRefresh = null;

async function refreshDownloads() {
  if (!state.library) return;
  if (downloadRefresh?.library === state.library)
    return downloadRefresh.promise;
  const library = state.library;
  const promise = (async () => {
    try {
      const jobs = await invoke("hf_download_jobs", { library });
      if (
        state.library === library &&
        JSON.stringify(jobs) !== JSON.stringify(state.downloads)
      ) {
        state.downloads = jobs;
        updateDownloadList();
      }
    } catch (error) {
      if (state.page === "activity" && state.library === library)
        notice(String(error), true);
    }
  })();
  downloadRefresh = { library, promise };
  await promise;
  if (downloadRefresh?.promise === promise) downloadRefresh = null;
}

function scheduleDownloadPolling() {
  if (downloadPoll !== null) clearTimeout(downloadPoll);
  downloadPoll = null;
  if (state.page !== "activity" || !state.library) return;
  downloadPoll = setTimeout(async () => {
    await refreshDownloads();
    scheduleDownloadPolling();
  }, 750);
}

function startDownload(command, args) {
  if (state.downloading) return;
  const library = state.library;
  state.downloading = true;
  notice("");
  navigate("activity");
  void (async () => {
    try {
      const models = await invoke(command, { library, ...args });
      state.catalog = await invoke("library_catalog", { library });
      notice(
        `Imported ${models.length} verified model bundle${models.length === 1 ? "" : "s"}.`,
      );
    } catch (error) {
      notice(String(error), true);
    } finally {
      state.downloading = false;
      await refreshDownloads();
      render();
      scheduleDownloadPolling();
    }
  })();
}

function retryDownload(job) {
  const retry = (token) =>
    startDownload("hf_retry_download", { id: job.id, token });
  if (!job.needs_token) {
    retry("");
    return;
  }
  modal(
    `<h2>Retry download</h2><p>${esc(job.repo)} · revision ${esc(job.revision.slice(0, 12))}</p><p>Enter a Hugging Face access token for this attempt.</p><div class="fields"><label>Access token<input id="retry-token" type="password" autocomplete="off" autofocus></label></div>`,
    "Retry download",
    () => {
      const input = $("#retry-token");
      const token = input.value.trim();
      input.value = "";
      retry(token);
    },
  );
}

const discoveryFitLabels = [
  "Comfortable GPU fit",
  "Comfortable CPU fit",
  "Tight memory fit",
  "Fit uncertain",
  "Unlikely to fit",
];

function discoveryDevice(hardware = state.hardware) {
  if (!hardware) return "";
  return `<div class="discovery-device"><strong>Your device</strong><span>${memorySize(hardware.ram_bytes)} RAM</span>${hardware.gpus.map((gpu) => `<span>${esc(gpu.name)} · ${esc(gpuMemory(gpu))}</span>`).join("")}</div>`;
}

const comparisonLimit = 4;

function comparisonSelection() {
  const selected = state.compareSelection;
  return `<div class="comparison-selection">
    <div class="panel-header"><div><strong>Compare models</strong><small> · ${selected.length} of ${comparisonLimit} selected</small></div><button id="compare-models" class="primary" ${selected.length < 2 ? "disabled" : ""}>Compare selected</button></div>
    ${selected.length ? `<div class="comparison-chips">${selected.map((model) => `<button class="secondary" data-remove-comparison="${esc(model.repo)}" aria-label="Remove ${esc(model.repo)} from comparison">${esc(model.repo)} <span aria-hidden="true">×</span></button>`).join("")}</div>` : "<p>Select at least two models from the results. Selections stay available across searches.</p>"}
    </div>`;
}

function discover() {
  const discovery = state.discovery;
  const models = (discovery.models || []).filter(
    (model) => !discovery.comfortableOnly || model.rank < 2,
  );
  const loaded = discovery.models?.length || 0;
  return `<article class="panel discovery-search">
    <form id="discovery-form" class="discovery-form">
      <label class="grow">Search Hugging Face<input id="discovery-query" type="search" value="${esc(discovery.query)}" placeholder="Model, family, or author" maxlength="256" ${discovery.loading ? "disabled" : ""}></label>
      <label>Format<select id="discovery-format" aria-label="Model format" ${discovery.loading ? "disabled" : ""}>
        ${[
          ["all", "All supported formats"],
          ["gguf", "GGUF"],
          ["safetensors", "SafeTensors / MLX"],
        ]
          .map(
            ([value, label]) =>
              `<option value="${value}" ${discovery.format === value ? "selected" : ""}>${label}</option>`,
          )
          .join("")}
      </select></label><button type="submit" class="primary" ${discovery.loading ? "disabled" : ""}>Search</button>
    </form>
    ${discoveryDevice()}
    <label class="discovery-check"><input id="discovery-fit-only" type="checkbox" ${discovery.comfortableOnly ? "checked" : ""}> Comfortable fits only</label>
    ${comparisonSelection()}
    </article>
    <article class="panel">
      <div class="panel-header"><h2>${discovery.query ? "Search results" : "Popular models"}</h2><small>${loaded ? `${models.length} of ${loaded} loaded · Ranked by memory fit` : ""}</small></div>
      <p>Ranking compares published weight sizes with your device's memory budget. Each result highlights the best-fit selectable variant. Estimates assume short-context inference; engine and architecture support vary.</p>
      ${discovery.error ? `<div class="warning">${esc(discovery.error)}</div>` : ""}
      ${discovery.warnings.map((warning) => `<div class="warning">${esc(warning)}</div>`).join("")}
      ${models.length ? models.map(discoveryModelRow).join("") : discovery.loading ? '<p role="status">Finding models and checking weight sizes…</p>' : discovery.error ? "" : empty("No models to display", discovery.comfortableOnly ? "Try loading more results or show all memory fits." : "Try another search or model format.")}
      ${discovery.loading && models.length ? '<p role="status">Checking more models…</p>' : ""}
      ${discovery.next ? `<div class="discovery-more"><button id="discovery-more" class="secondary" ${discovery.loading ? "disabled" : ""}>Load more models</button></div>` : ""}
    </article>`;
}

function discoveryModelRow(model) {
  const variant = model.variant;
  const selected = state.compareSelection.some(
    (entry) => entry.repo === model.repo,
  );
  return `<section class="discovery-model">
    <div class="panel-header"><div class="grow"><h3>${esc(model.repo)}</h3><small>${model.pipeline ? `${esc(model.pipeline.replaceAll("-", " "))} · ` : ""}${model.downloads.toLocaleString()} downloads${model.license ? ` · ${esc(model.license)}` : ""}</small></div>
    ${badge(discoveryFitLabels[model.rank] || "Fit uncertain", model.rank < 2 ? "" : "warn")}</div>
    ${variant ? `<div class="discovery-variant"><div class="grow"><small>Recommended variant${model.variant_count > 1 ? ` · ${model.variant_count} selectable` : ""}</small><strong>${esc(variant.filename || "Complete SafeTensors / MLX checkpoint")}</strong><small>Weights ${memorySize(variant.weight_bytes)} · Estimated working memory ${memorySize(variant.comfortable_bytes)}</small></div></div>` : `<p>${esc(model.issue || "Weight size information is unavailable.")}</p>`}
    <div class="actions">${model.gated ? badge("Gated repository", "muted") : ""}<button class="secondary" data-discover-repo="${esc(model.repo)}">Inspect model</button><label class="compare-check"><input type="checkbox" data-compare-repo="${esc(model.repo)}" aria-label="Compare ${esc(model.repo)}" ${selected ? "checked" : ""} ${!selected && state.compareSelection.length >= comparisonLimit ? "disabled" : ""}>Compare</label></div>
  </section>`;
}

async function loadDiscovery(more = false) {
  const discovery = state.discovery;
  if (discovery.loading) return;
  const cursor = more ? discovery.next : null;
  if (more && !cursor) return;
  if (!more) {
    discovery.models = [];
    discovery.next = null;
    discovery.warnings = [];
  }
  discovery.loading = true;
  discovery.error = "";
  if (state.page === "discover") render();
  try {
    const page = await invoke("hf_search", {
      query: discovery.query,
      format: discovery.format,
      cursor,
    });
    state.hardware = page.hardware;
    const combined = new Map(
      discovery.models.map((model) => [model.repo, model]),
    );
    for (const model of page.models) combined.set(model.repo, model);
    discovery.models = [...combined.values()].sort(
      (a, b) =>
        a.rank - b.rank ||
        b.downloads - a.downloads ||
        a.repo.localeCompare(b.repo),
    );
    discovery.next = page.next;
    discovery.warnings = [
      ...new Set([...discovery.warnings, ...page.warnings]),
    ];
  } catch (error) {
    discovery.error = String(error);
  } finally {
    discovery.loading = false;
    if (state.page === "discover") render();
  }
}

function setComparisonSelection(repo, selected) {
  if (!selected) {
    state.compareSelection = state.compareSelection.filter(
      (entry) => entry.repo !== repo,
    );
  } else if (state.compareSelection.length < comparisonLimit) {
    const model = state.discovery.models.find((entry) => entry.repo === repo);
    if (model && !state.compareSelection.some((entry) => entry.repo === repo)) {
      state.compareSelection.push({
        repo: model.repo,
        revision: model.revision,
        filename: model.variant?.filename ?? null,
      });
    }
  }
  render();
  [...document.querySelectorAll("[data-compare-repo]")]
    .find((control) => control.dataset.compareRepo === repo)
    ?.focus();
}

async function openComparison() {
  if (state.compareSelection.length < 2) return;
  const selections = state.compareSelection.map((entry) => ({ ...entry }));
  const request = { loading: true, data: null, error: "", choices: new Map() };
  state.comparison = request;
  navigate("comparison");
  try {
    const result = await invoke("hf_compare", { selections });
    request.data = result;
    for (const model of result.models) {
      const selected =
        model.variants.find(
          (variant) => variant.filename === model.preferred,
        ) || model.variants[0];
      if (selected) request.choices.set(model.repo, selected.filename);
    }
    state.hardware = result.hardware;
  } catch (error) {
    request.error = String(error);
  } finally {
    request.loading = false;
    if (state.comparison === request && state.page === "comparison") render();
  }
}

function selectedComparisonVariant(model) {
  return (
    model.variants.find(
      (variant) =>
        variant.filename === state.comparison.choices.get(model.repo),
    ) || model.variants[0]
  );
}

function comparisonSize(variant) {
  if (!variant) return "Unknown";
  if (variant.download_bytes != null) return memorySize(variant.download_bytes);
  return variant.known_download_bytes
    ? `At least ${memorySize(variant.known_download_bytes)}`
    : "Unknown";
}

function comparisonMemory(variant, fit) {
  const bytes =
    variant?.minimum_bytes == null || variant?.comfortable_bytes == null
      ? "Unknown"
      : `${memorySize(variant.minimum_bytes)}–${memorySize(variant.comfortable_bytes)}`;
  return `<strong>${bytes}</strong><small>${fit?.budget_bytes == null ? "" : `${memorySize(fit.budget_bytes)} estimated usable`}</small>${badge(fitLabels[fit?.status] || "Fit uncertain", fit?.status === "comfortable" ? "" : "warn")}`;
}

const engineFitLabels = {
  candidate: "Candidate support",
  conditional: "Conditional",
  conversion_required: "Conversion required",
  unsupported: "Unsupported format",
};

function comparisonEngine(status) {
  return badge(
    engineFitLabels[status] || "Unknown",
    status === "candidate" ? "" : status === "unsupported" ? "muted" : "warn",
  );
}

function comparison() {
  const request = state.comparison;
  const back = `<div class="toolbar comparison-toolbar">${button("back-discovery", "Back to discovery")}</div>`;
  if (request?.loading)
    return `${back}<article class="panel"><p role="status">Checking selected repositories and model variants…</p></article>`;
  if (!request?.data)
    return `${back}<article class="panel"><p class="warning">${esc(request?.error || "Select models from discovery to compare.")}</p>${button("retry-comparison", "Retry comparison")}</article>`;
  const { hardware, engines, models } = request.data;
  const columns = models.map((model) => ({
    model,
    variant: selectedComparisonVariant(model),
  }));
  const row = (name, content) =>
    `<tr><th scope="row">${esc(name)}</th>${columns.map((column, index) => `<td>${content(column, index)}</td>`).join("")}</tr>`;
  const gpuRows = hardware.gpus.length
    ? hardware.gpus
        .map((gpu, index) =>
          row(
            gpu.unified ? `${gpu.name} unified memory` : `${gpu.name} VRAM`,
            ({ variant }) => comparisonMemory(variant, variant?.gpus[index]),
          ),
        )
        .join("")
    : row("GPU VRAM requirement", ({ variant }) => comparisonMemory(variant));
  return `${back}<article class="panel comparison-panel">
    <div class="panel-header"><h2>Selected model comparison</h2></div>
    ${discoveryDevice(hardware)}
    <div class="table-scroll comparison-scroll"><table class="comparison-table" style="--model-count:${columns.length}" aria-label="Selected model comparison">
      <thead><tr><th scope="col">Model</th>${columns.map(({ model }) => `<th scope="col"><h3>${esc(model.repo)}</h3><small>${model.revision ? `Revision ${esc(model.revision.slice(0, 12))}` : "Revision unknown"}</small>${model.issue ? `<small class="comparison-issue">${esc(model.issue)}</small>` : ""}</th>`).join("")}</tr></thead>
      <tbody>
      ${row("Model variant", ({ model, variant }, index) => (model.variants.length ? `<select class="comparison-variant" data-comparison-variant="${index}" aria-label="Variant for ${esc(model.repo)}">${model.variants.map((choice) => `<option value="${esc(choice.filename)}" ${choice.filename === variant.filename ? "selected" : ""}>${esc(choice.filename || "Complete SafeTensors / MLX checkpoint")} · ${comparisonSize(choice)}</option>`).join("")}</select>` : "Unavailable"))}
      ${row("Format", ({ variant }) => esc(variant?.format ? format(variant.format) : "Unconfirmed"))}
      ${row("Quantization / precision", ({ variant }) => `<strong>${esc(variant?.quantization || "Unknown")}</strong>${variant?.quantization_source ? `<small>${esc(variant.quantization_source)}</small>` : ""}`)}
      ${row("Download size", ({ variant }) => comparisonSize(variant))}
      ${row("Weight size", ({ variant }) => memorySize(variant?.weight_bytes))}
      ${row("CPU RAM requirement", ({ variant }) => comparisonMemory(variant, variant?.cpu))}
      ${gpuRows}
      <tr class="comparison-section"><th colspan="${columns.length + 1}" scope="colgroup">AI application compatibility</th></tr>
      ${engines.map((engine) => row(engine.name, ({ variant }) => comparisonEngine(variant?.compatibility?.[engine.id]))).join("")}
      ${row("Download", ({ model, variant }, index) => `<button class="primary" data-comparison-inspect="${index}">Inspect model</button>`)}
      </tbody></table></div>
    <p class="comparison-note">Memory estimates assume a short context and weights loaded at their downloaded precision. GPU requirements assume full offload. GPU inference may also need host RAM for loading. Unified memory is shared with the CPU. Actual RAM and VRAM usage, speed and engine support depend on the runtime, quantization and model architecture. Candidate engine support is based on the selected file format and platform.</p>
    </article>`;
}

function wireComparison() {
  $("#back-discovery")?.addEventListener("click", () => navigate("discover"));
  $("#retry-comparison")?.addEventListener(
    "click",
    () => void openComparison(),
  );
  document.querySelectorAll("[data-comparison-variant]").forEach((control) => {
    control.onchange = () => {
      const model =
        state.comparison.data.models[Number(control.dataset.comparisonVariant)];
      state.comparison.choices.set(model.repo, control.value);
      const selection = state.compareSelection.find(
        (entry) => entry.repo === model.repo,
      );
      if (selection) selection.filename = control.value;
      const index = control.dataset.comparisonVariant;
      render();
      document.querySelector(`[data-comparison-variant="${index}"]`)?.focus();
    };
  });
  document.querySelectorAll("[data-comparison-inspect]").forEach((control) => {
    control.onclick = () =>
      run(() => {
        const model =
          state.comparison.data.models[
            Number(control.dataset.comparisonInspect)
          ];
        const variant = selectedComparisonVariant(model);
        return downloadDialog({
          repo: model.repo,
          revision: model.revision,
          filename: variant?.filename,
        });
      });
  });
}

function wireDiscovery() {
  $("#compare-models")?.addEventListener("click", () => void openComparison());
  document.querySelectorAll("[data-compare-repo]").forEach((control) => {
    control.onchange = () =>
      setComparisonSelection(control.dataset.compareRepo, control.checked);
  });
  document.querySelectorAll("[data-remove-comparison]").forEach((control) => {
    control.onclick = () =>
      setComparisonSelection(control.dataset.removeComparison, false);
  });
  $("#discovery-form")?.addEventListener("submit", (event) => {
    event.preventDefault();
    state.discovery.query = $("#discovery-query").value.trim();
    state.discovery.format = $("#discovery-format").value;
    void loadDiscovery();
  });
  $("#discovery-fit-only")?.addEventListener("change", (event) => {
    state.discovery.comfortableOnly = event.target.checked;
    render();
  });
  $("#discovery-more")?.addEventListener(
    "click",
    () => void loadDiscovery(true),
  );
  document.querySelectorAll("[data-discover-repo]").forEach((control) => {
    control.onclick = () =>
      run(() => {
        const model = state.discovery.models.find(
          (entry) => entry.repo === control.dataset.discoverRepo,
        );
        if (model)
          return downloadDialog({
            repo: model.repo,
            revision: model.revision,
            filename: model.variant?.filename,
          });
      });
  });
}

const benchmarkRuntimes = {
  gguf: {
    id: "llama_cpp",
    name: "llama.cpp",
    pathKey: "llama_cpp",
    executable: "llama-completion",
  },
  mlx: {
    id: "mlx",
    name: "MLX-LM",
    pathKey: "python",
    executable: "Python with mlx-lm",
  },
  safe_tensors: {
    id: "transformers",
    name: "Transformers",
    pathKey: "python",
    executable: "Python with torch and transformers",
  },
};
function benchmarkModelKey(model) {
  return JSON.stringify([model.id, model.root]);
}
function benchmarkModels() {
  return [
    ...new Map(
      [...state.catalog.models, ...state.scan]
        .filter((model) => !model.media)
        .map((model) => [benchmarkModelKey(model), model]),
    ).values(),
  ];
}
function benchmarkModel() {
  const models = benchmarkModels();
  return (
    models.find(
      (model) => benchmarkModelKey(model) === state.benchmark.modelKey,
    ) || models[0]
  );
}
function benchmarkExecutable(runtime) {
  return runtime
    ? localStorage.getItem(`uma.benchmark.${runtime.pathKey}`) ||
        state.benchmark.paths?.[runtime.pathKey] ||
        ""
    : "";
}
function benchmarkTime(ms) {
  return ms == null
    ? "Unavailable"
    : ms < 1000
      ? `${ms.toFixed(1)} ms`
      : `${(ms / 1000).toFixed(2)} s`;
}
function benchmarkMemory(bytes) {
  return bytes == null ? "Unavailable" : memorySize(bytes);
}
function benchmarkRuntimeName(runtimeId) {
  return (
    Object.values(benchmarkRuntimes).find((runtime) => runtime.id === runtimeId)
      ?.name || runtimeId
  );
}

function benchmarkResult(result) {
  const gpuValue =
    result.mode === "cpu"
      ? "CPU mode"
      : result.unified_memory
        ? "Shared memory"
        : benchmarkMemory(result.peak_vram_bytes);
  return `<article class="panel benchmark-result"><div class="panel-header"><div><h2>${esc(result.model_name)}</h2><small>${esc(benchmarkRuntimeName(result.runtime))} · ${result.mode.toUpperCase()} · ${new Date(result.timestamp * 1000).toLocaleString()}</small></div>${badge("Completed")}</div>
    <div class="benchmark-metrics">
      <div class="card"><span class="label">Tokens per second</span><div class="metric mint">${result.tokens_per_second.toFixed(2)}</div><small>${result.throughput_kind === "decode" ? "Decode throughput" : "Prompt and generation throughput"} · ${result.generated_tokens} measured tokens</small></div>
      <div class="card"><span class="label">Model loading time</span><div class="metric">${benchmarkTime(result.load_ms)}</div><small>Runtime-reported load timing</small></div>
      <div class="card"><span class="label">Peak RAM</span><div class="metric">${benchmarkMemory(result.peak_ram_bytes)}</div><small>Process peak resident memory</small></div>
      <div class="card"><span class="label">Peak dedicated VRAM</span><div class="metric">${gpuValue}</div><small>${result.mode === "cpu" ? "GPU offload disabled" : result.unified_memory ? "GPU and CPU share unified memory" : result.peak_vram_bytes == null ? "Dedicated VRAM measurement unavailable" : "Sampled process GPU memory"}</small></div>
      ${result.peak_unified_bytes != null ? `<div class="card"><span class="label">Peak unified memory footprint</span><div class="metric">${benchmarkMemory(result.peak_unified_bytes)}</div><small>Process memory high-water mark</small></div>` : ""}
      ${result.gpu_peak_bytes != null ? `<div class="card"><span class="label">GPU allocator peak</span><div class="metric">${benchmarkMemory(result.gpu_peak_bytes)}</div><small>${esc(result.gpu_peak_source || "Runtime allocator measurement")}</small></div>` : ""}
    </div><p>Requested ${result.requested_tokens} tokens · Total elapsed ${benchmarkTime(result.elapsed_ms)} · Local runtime</p>
    </article>`;
}

function benchmarks() {
  const b = state.benchmark;
  const models = benchmarkModels();
  const selected = benchmarkModel();
  const runtime = selected && benchmarkRuntimes[selected.format];
  return `<article class="panel"><div class="panel-header"><h2>Run a benchmark</h2>${b.running ? badge(b.cancelling ? "Stopping" : "Running", "warn") : ""}</div>
    <p>Choose a library or discovered model and an installed inference runtime. Each run uses the same short prompt in a fresh process.</p>
    ${
      models.length
        ? `<form id="benchmark-form" class="fields"><label>Model<select id="benchmark-model" ${b.running ? "disabled" : ""}>${models.map((model, index) => `<option value="${index}" ${model === selected ? "selected" : ""}>${esc(model.name)} · ${esc(format(model.format))} · ${size(model.bytes)}</option>`).join("")}</select></label><p class="path">${esc(selected.root)}</p>
      <div class="benchmark-settings"><label>Runtime<input readonly value="${esc(runtime?.name || "Unavailable")}"></label><label>Compute device<select id="benchmark-mode" ${b.running ? "disabled" : ""}><option value="gpu" ${b.mode === "gpu" ? "selected" : ""}>GPU / acceleration</option><option value="cpu" ${b.mode === "cpu" ? "selected" : ""}>CPU</option></select></label><label>Output tokens<select id="benchmark-tokens" ${b.running ? "disabled" : ""}>${[32, 64, 128, 256].map((tokens) => `<option ${b.tokens === tokens ? "selected" : ""}>${tokens}</option>`).join("")}</select></label></div>
      ${runtime ? `<label>${esc(runtime.executable)} executable<div class="benchmark-executable"><input id="benchmark-executable" placeholder="Select a local executable" value="${esc(benchmarkExecutable(runtime))}" ${b.running ? "disabled" : ""}><button type="button" id="choose-benchmark-runtime" class="secondary" ${b.running ? "disabled" : ""}>Choose</button></div></label>` : "<p>This model format has no benchmark runtime.</p>"}
      <div class="actions">${b.running ? `<button type="button" id="cancel-benchmark" class="danger" ${b.cancelling ? "disabled" : ""}>Cancel benchmark</button>` : `<button type="submit" class="primary" ${runtime ? "" : "disabled"}>Run benchmark</button>`}</div></form>`
        : empty(
            "No local models yet",
            "Download, migrate, or scan a model to benchmark it.",
            button("benchmark-browse-models", "View models"),
          )
    }
    ${b.running ? '<div class="benchmark-running"><progress aria-label="Benchmark running"></progress><p role="status">Loading model and measuring inference…</p></div>' : ""}
    ${b.error ? `<div class="warning benchmark-error">${esc(b.error)}</div>` : ""}
    </article>
    ${b.result ? benchmarkResult(b.result) : ""}
    <article class="panel"><div class="panel-header"><h2>Benchmark history</h2></div>
    ${
      b.history.length
        ? `<div class="table-scroll"><table class="data-table"><thead><tr><th>Model</th><th>Runtime</th><th>Tokens/sec</th><th>Load time</th><th>Peak RAM</th><th></th></tr></thead><tbody>${b.history.map((result, index) => `<tr><td><strong>${esc(result.model_name)}</strong><br><small>${new Date(result.timestamp * 1000).toLocaleString()}</small></td><td>${esc(benchmarkRuntimeName(result.runtime))} · ${result.mode.toUpperCase()}</td><td>${result.tokens_per_second.toFixed(2)}</td><td>${benchmarkTime(result.load_ms)}</td><td>${benchmarkMemory(result.peak_ram_bytes)}</td><td><button class="secondary" data-benchmark-result="${index}">View result</button></td></tr>`).join("")}</tbody></table></div>`
        : "<p>Completed benchmarks will appear here.</p>"
    }
    </article>`;
}

async function refreshBenchmarks() {
  const library = state.library;
  try {
    const paths = await invoke("benchmark_runtime_paths");
    const history = library
      ? await invoke("benchmark_history", { library })
      : [];
    if (state.library !== library) return;
    state.benchmark.paths = paths;
    const result = state.benchmark.result;
    state.benchmark.history =
      result && !history.some((entry) => entry.id === result.id)
        ? [result, ...history]
        : history;
  } catch (error) {
    if (state.library === library) state.benchmark.error = String(error);
  }
  if (state.page === "benchmarks") render();
}

async function startBenchmark() {
  const b = state.benchmark;
  if (b.running) return;
  const model = benchmarkModel();
  const runtime = model && benchmarkRuntimes[model.format];
  if (!runtime) return;
  const executable = $("#benchmark-executable").value.trim();
  if (!executable) {
    b.error = "Select the installed runtime executable.";
    render();
    return;
  }
  b.modelKey = benchmarkModelKey(model);
  b.mode = $("#benchmark-mode").value;
  b.tokens = Number($("#benchmark-tokens").value);
  localStorage.setItem(`uma.benchmark.${runtime.pathKey}`, executable);
  if (!state.library) {
    await chooseLibrary();
    if (!state.library) return;
    b.modelKey = benchmarkModelKey(model);
  }
  const library = state.library;
  b.running = true;
  b.cancelling = false;
  b.error = "";
  b.result = null;
  render();
  try {
    const result = await invoke("run_benchmark", {
      library,
      request: {
        model,
        runtime: runtime.id,
        executable,
        mode: b.mode,
        tokens: b.tokens,
      },
    });
    b.result = result;
    b.history = [
      result,
      ...b.history.filter((entry) => entry.id !== result.id),
    ];
  } catch (error) {
    b.error = String(error);
  } finally {
    b.running = false;
    b.cancelling = false;
    if (state.page === "benchmarks") render();
  }
}

function wireBenchmarks() {
  $("#benchmark-form")?.addEventListener("submit", (event) => {
    event.preventDefault();
    void startBenchmark();
  });
  $("#benchmark-model")?.addEventListener("change", (event) => {
    state.benchmark.modelKey = benchmarkModelKey(
      benchmarkModels()[Number(event.target.value)],
    );
    state.benchmark.mode = $("#benchmark-mode").value;
    state.benchmark.tokens = Number($("#benchmark-tokens").value);
    state.benchmark.error = "";
    render();
  });
  $("#benchmark-mode")?.addEventListener("change", (event) => {
    state.benchmark.mode = event.target.value;
  });
  $("#benchmark-tokens")?.addEventListener("change", (event) => {
    state.benchmark.tokens = Number(event.target.value);
  });
  $("#choose-benchmark-runtime")?.addEventListener("click", async () => {
    try {
      const runtime = benchmarkRuntimes[benchmarkModel()?.format];
      const path = await invoke("plugin:dialog|open", {
        options: { multiple: false, title: `Choose ${runtime.executable}` },
      });
      if (path) {
        localStorage.setItem(`uma.benchmark.${runtime.pathKey}`, path);
        const input = $("#benchmark-executable");
        if (input) input.value = path;
      }
    } catch (error) {
      state.benchmark.error = String(error);
      render();
    }
  });
  $("#cancel-benchmark")?.addEventListener("click", async () => {
    state.benchmark.cancelling = true;
    render();
    try {
      const accepted = await invoke("cancel_benchmark");
      if (!accepted && state.benchmark.running) {
        state.benchmark.cancelling = false;
        render();
      }
    } catch (error) {
      state.benchmark.cancelling = false;
      state.benchmark.error = String(error);
      render();
    }
  });
  $("#benchmark-browse-models")?.addEventListener("click", () =>
    navigate("library"),
  );
  document.querySelectorAll("[data-benchmark-result]").forEach((control) => {
    control.onclick = () => {
      state.benchmark.result =
        state.benchmark.history[Number(control.dataset.benchmarkResult)];
      render();
      $(".benchmark-result")?.scrollIntoView({ block: "start" });
    };
  });
}

function navigate(page) {
  if (isMediaPage(page) && !switchMediaWorkspace(page)) return;
  state.page = page;
  state.filter = "";
  render();
  if (isMediaPage(page)) void refreshMedia();
  if (["optimization", "media-optimization"].includes(page))
    void refreshOptimization();
  if (page === "activity") void refreshDownloads();
  if (page === "unsloth") void refreshUnsloth();
  if (page === "benchmarks") void refreshBenchmarks();
  if (page === "playground") void refreshPlayground();
  if (page === "discover" && state.discovery.models === null)
    void loadDiscovery();
  scheduleDownloadPolling();
}
function render() {
  const activePage =
    state.page === "duplicates"
      ? "library"
      : state.page === "comparison"
        ? "discover"
        : state.page;
  document.querySelectorAll("nav button").forEach((b) => {
    b.classList.toggle("active", b.dataset.page === activePage);
    b.setAttribute(
      "aria-current",
      b.dataset.page === activePage ? "page" : "false",
    );
  });
  $("#heading").textContent = titles[state.page][0];
  $("#description").textContent = titles[state.page][1];
  $("#sidebar-path").textContent = state.library || "Choose a folder to start";
  $("#content").innerHTML = {
    overview,
    media,
    video: media,
    audio: media,
    "media-optimization": optimization,
    optimization,
    library,
    activity,
    discover,
    comparison,
    benchmarks,
    playground,
    duplicates,
    engines,
    unsloth,
    jobs,
    settings,
  }[state.page]();
  wireMedia();
  wireOptimization();
  wireUnsloth();
  wireCompanion();
  wireDiscovery();
  wireComparison();
  wireBenchmarks();
  wirePlayground();
  $("#media-optimize")?.addEventListener("click", () =>
    navigate("media-optimization"),
  );
  $("#choose-library")?.addEventListener("click", () => run(chooseLibrary));
  $("#download-model")?.addEventListener("click", () => run(downloadDialog));
  $("#check-hardware")?.addEventListener("click", () =>
    run(async () => {
      notice("Checking local device memory…");
      state.hardware = await invoke("detect_hardware");
      notice("");
    }),
  );
  $("#download-list")?.addEventListener("click", (event) => {
    const control = event.target.closest("[data-retry-download]");
    if (control && !control.disabled) {
      const job = state.downloads.find(
        (download) => download.id === control.dataset.retryDownload,
      );
      if (job) retryDownload(job);
    }
  });
  $("#optimize-existing")?.addEventListener("click", () =>
    navigate("optimization"),
  );
  $("#find-duplicates")?.addEventListener("click", () =>
    run(chooseScanFolders),
  );
  document.querySelectorAll("[data-duplicate]").forEach((button) => {
    button.onclick = () =>
      run(() =>
        previewMigration(
          state.duplicates.groups[
            Number(button.dataset.duplicate)
          ].copies.filter((copy) => copy.on_library_volume),
        ),
      );
  });
  $("#view-jobs")?.addEventListener("click", () => navigate("jobs"));
  $("#view-duplicates")?.addEventListener("click", () =>
    navigate("duplicates"),
  );
  $("#refresh")?.addEventListener("click", () => run(refresh));
  $("#search")?.addEventListener("change", (e) => {
    state.filter = e.target.value;
    render();
  });
  document.querySelectorAll("[data-engine]").forEach(
    (b) =>
      (b.onclick = () =>
        run(() => {
          const engine = state.engines.find((e) => e.id === b.dataset.engine);
          return scanFolder(engine.root, engine.name);
        })),
  );
  document.querySelectorAll("[data-detail]").forEach(
    (b) =>
      (b.onclick = () =>
        run(async () => {
          const m = (
            b.dataset.source === "scan" ? state.scan : state.catalog.models
          )[Number(b.dataset.detail)];
          if (m.media) {
            modal(
              `<h2>${esc(m.name)}</h2><p>${esc(m.media.modality)} · ${esc(m.media.role)} · ${esc(m.media.family || "Unknown family")}</p><p>Use the image, video, or audio workspace for setup dependencies, app capabilities, and actual generation validation.</p><div class="stack">${m.files.map((f) => `<p class="path">${esc(f.path)} · ${size(f.bytes)}</p>`).join("")}</div>`,
              null,
              null,
            );
            return;
          }
          const compatibility = await invoke("model_compatibility", {
            format: m.format,
          });
          modal(
            `<h2>${esc(m.name)}</h2><p>${esc(m.root)} • ${size(m.bytes)} • ${esc(format(m.format))}</p>${m.provenance ? `<p>Source: ${esc(m.provenance)}</p><p>License: ${esc(m.license || "Unknown")}</p>` : ""}<div class="stack spaced-stack">${Object.entries(
              compatibility,
            )
              .map(
                ([k, v]) =>
                  `<div class="row"><span class="grow">${esc(state.engines.find((e) => e.id === k)?.name || k)}</span>${badge(v.replaceAll("_", " "), "muted")}</div>`,
              )
              .join("")}</div>`,
            null,
            null,
          );
        })),
  );
  document.querySelectorAll("[data-migrate]").forEach(
    (b) =>
      (b.onclick = () =>
        run(async () => {
          if (!state.library) {
            await chooseLibrary();
            if (!state.library) return;
          }
          const model = state.scan[Number(b.dataset.migrate)];
          const preview = (app) =>
            previewMigration([{ model, apps: [app], on_library_volume: true }]);
          if (state.scanApp) await preview(state.scanApp);
          else chooseApplication(preview);
        })),
  );
  $("#verify-health")?.addEventListener("click", () => run(checkLibraryHealth));
  document.querySelectorAll("[data-encoder-setup]").forEach(
    (b) =>
      (b.onclick = () => {
        const page = { image: "media", video: "video", audio: "audio" }[
          b.dataset.encoderModality
        ];
        if (!page || !switchMediaWorkspace(page)) return;
        mediaState.setup = b.dataset.encoderSetup;
        navigate(page);
      }),
  );
  document.querySelectorAll("[data-share-encoder]").forEach(
    (b) =>
      (b.onclick = () =>
        run(async () => {
          const asset = state.catalog.models.find(
            (m) => m.id === b.dataset.shareEncoder,
          );
          await refreshMedia();
          shareMedia(asset);
        })),
  );
  document.querySelectorAll("[data-attach]").forEach(
    (b) =>
      (b.onclick = () =>
        run(async () => {
          const model = state.catalog.models[Number(b.dataset.attach)];
          if (model.media) {
            await refreshMedia();
            shareMedia(model);
            return;
          }
          const destination = await pick(
            "Choose a compatible engine model folder",
          );
          if (!destination) return;
          const attachment = await invoke("preview_attachment", {
            library: state.library,
            modelId: model.id,
            destination,
          });
          await refresh();
          modal(
            `<h2>Create shared references</h2><p>${esc(model.name)} · ${size(model.bytes)}</p><p class="path">${esc(destination)}</p><p>The app will create hard links, or symbolic links if supported. Existing unrelated files will not be replaced. Open the linked model in the engine and verify inference. An Ollama model may still need its native manifest.</p>`,
            "Create references",
            async () => {
              await invoke("attachment_action", {
                library: state.library,
                id: attachment.id,
                action: "attach",
              });
              await refresh();
              notice(
                "Shared references created. Verify actual loading and inference in the engine.",
              );
            },
          );
        })),
  );
  document.querySelectorAll("[data-ref]").forEach(
    (b) =>
      (b.onclick = () => {
        const action = b.dataset.refAction;
        const work = async () => {
          await invoke("attachment_action", {
            library: state.library,
            id: b.dataset.ref,
            action,
          });
          await refresh();
          notice(
            action === "detach"
              ? "Managed engine references removed."
              : "Shared references verified.",
          );
        };
        if (action === "detach")
          modal(
            "<h2>Detach shared references?</h2><p>Only verified references managed by this app will be removed. The central model stays in the library.</p>",
            "Detach",
            work,
          );
        else run(work);
      }),
  );
  document.querySelectorAll("[data-job]").forEach(
    (b) =>
      (b.onclick = () => {
        const { job, action } = b.dataset;
        if (
          action === "rollback" &&
          state.catalog.jobs.find((j) => j.id === job)?.state === "complete"
        )
          modal(
            "<h2>Restore independent copies?</h2><p>Verified original paths will receive separate model files again. This can require substantial free space, and the shared central copy will remain available.</p>",
            "Restore copies",
            () => jobAction(job, action),
          );
        else if (action === "preview")
          showMigrationPreview(
            state.catalog.jobs.find((entry) => entry.id === job),
          );
        else if (action === "verify")
          verifyApps(state.catalog.jobs.find((entry) => entry.id === job));
        else if (action === "finalize")
          modal(
            "<h2>Release recovery backups?</h2><p>Confirm you successfully loaded this model and generated a response in each affected application. Original backup paths will be removed after integrity checks.</p>",
            "Release backups",
            () => jobAction(job, action),
          );
        else run(() => jobAction(job, action));
      }),
  );
}
async function jobAction(id, action) {
  notice("Working on the migration. Keep the app open.");
  try {
    const job = await invoke("execute_job", {
      library: state.library,
      id,
      action,
    });
    notice(
      job.state === "awaiting_verification"
        ? "Model paths are shared. Verify each app to release the recovery backups."
        : `Migration ${job.state.replaceAll("_", " ")}.`,
    );
  } finally {
    await refresh();
    state.page = "jobs";
  }
}
document
  .querySelectorAll("nav button")
  .forEach((b) => (b.onclick = () => navigate(b.dataset.page)));
$("#scan-button").onclick = () => run(() => scanFolder());
render();
run(async () => {
  // Older test hosts do not implement this optional launch command.
  const plan = await invoke("optimization_launch_review").catch(() => null);
  if (plan) {
    state.library = plan.library;
    state.page =
      plan.models.length && plan.models.every(optimizationIsMedia)
        ? "media-optimization"
        : "optimization";
    optimizationState.library = plan.library;
    optimizationState.plan = plan;
    optimizationState.apps = plan.apps;
    optimizationState.reviewOnly = true;
    seedScanFolders(
      plan.folders.map((f) => ({ ...f, apps: [f.app], selected: true })),
    );
    optimizationState.folders = scanFoldersState.items;
  }
  await refresh();
});
