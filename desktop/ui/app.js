"use strict";
const $ = (s) => document.querySelector(s);
const invoke = (command, args = {}) =>
  window.__TAURI__?.core.invoke(command, args) ??
  Promise.reject(new Error("Open the packaged desktop app to access files."));
const state = {
  page: "overview",
  library: localStorage.getItem("uma.library") || "",
  scan: [],
  warnings: [],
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
  overview: ["Overview", "View your library, storage, and migration activity."],
  library: ["Models", "Discover, inspect and consolidate your AI models."],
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
  const folder = await pick("Choose the central model library");
  if (!folder) return;
  state.library = folder;
  localStorage.setItem("uma.library", folder);
  await refresh();
  notice("Central library selected. Scan a model folder to get started.");
}
async function scanFolder(root) {
  const folder = root || (await pick("Choose a folder containing AI models"));
  if (!folder) return;
  notice("Scanning model files. Large model hashes may take several minutes.");
  const result = await invoke("scan_models", { path: folder });
  state.scan = result.models;
  state.warnings = result.warnings;
  state.page = "library";
  notice(
    `Found ${result.models.length} model bundle${result.models.length === 1 ? "" : "s"}. Review the results before migration.`,
  );
}
function modal(markup, confirm, action) {
  $("#dialog-content").innerHTML = markup;
  $("#confirm-dialog").textContent = confirm;
  $("#confirm-dialog").hidden = !action;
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
  const stored = state.catalog.models.reduce((a, b) => a + b.bytes, 0);
  const pending = state.catalog.jobs.filter(
    (j) => !["complete", "rolled_back"].includes(j.state),
  );
  return `<div class="metrics"><article class="card"><div class="label">Managed models <span>▤</span></div><div class="metric">${state.catalog.models.length}</div><small>In your shared library</small></article><article class="card"><div class="label">Model payloads <span>◈</span></div><div class="metric mint">${size(stored)}</div><small>Logical bundle size</small></article><article class="card"><div class="label">Jobs awaiting action <span>↻</span></div><div class="metric">${pending.length}</div><small>Migration and verification</small></article></div><article class="panel hero"><img src="logo.svg" alt=""><div><h2>${state.library ? "Scan a model folder" : "Choose a library folder"}</h2><p>${state.library ? "Your central library is ready. Scan a model directory and preview how its files can be shared." : "Choose a central folder on your drive to keep verified model payloads and manage compatible applications."}</p>${state.library ? button("hero-scan", "Scan models", "primary") : button("choose-library", "Choose library", "primary")}</div></article><article class="panel"><div class="panel-header"><h2>Recent migrations</h2>${button("view-jobs", "View history")}</div>${
    pending.length
      ? pending
          .slice(0, 4)
          .map(
            (j) =>
              `<div class="row"><div class="icon">↻</div><div class="grow"><strong>${esc(j.model.name)}</strong><small>${esc(j.id)}</small></div>${badge(j.state.replaceAll("_", " "), "warn")}</div>`,
          )
          .join("")
      : empty(
          "No pending migrations",
          "Your migration history will appear here.",
        )
  }</article>`;
}
function modelRows(models, detected) {
  const filtered = models.filter((m) =>
    `${m.name} ${format(m.format)}`
      .toLowerCase()
      .includes(state.filter.toLowerCase()),
  );
  return filtered.length
    ? `<div class="table-scroll"><table class="data-table"><thead><tr><th>Model</th><th>Format</th><th>Size</th><th>Action</th></tr></thead><tbody>${filtered.map((m) => `<tr><td><strong>${esc(m.name)}</strong><br><small>${esc(m.root)}</small></td><td>${badge(format(m.format))}</td><td>${size(m.bytes)}</td><td class="actions"><button class="secondary" data-detail="${models.indexOf(m)}" data-source="${detected ? "scan" : "catalog"}">Details</button>${detected ? `<button class="primary" data-migrate="${models.indexOf(m)}">Preview</button>` : `<button class="primary" data-attach="${models.indexOf(m)}">Share with app</button>`}</td></tr>`).join("")}</tbody></table></div>`
    : empty(
        "No models to display",
        "Scan a folder or select a different search term.",
      );
}
function library() {
  return `<div class="panel"><div class="panel-header"><h2>Discovered models</h2><input id="search" class="search" placeholder="Search models" aria-label="Search models" value="${esc(state.filter)}"></div>${state.warnings.length ? `<div class="warning">${state.warnings.map(esc).join("<br>")}</div>` : ""}${modelRows(state.scan, true)}</div><div class="panel"><div class="panel-header"><h2>Central library</h2><div class="actions">${button("download-model", "Download model", "primary")}${button("choose-library", state.library ? "Change folder" : "Choose folder")}</div></div>${modelRows(state.catalog.models, false)}</div><article class="panel"><div class="panel-header"><h2>Managed engine references</h2>${button("verify-health", "Verify library")}</div>${
    (state.catalog.attachments || [])
      .filter((a) => a.state !== "detached")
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
function engines() {
  return `<div class="grid">${state.engines.map((e) => `<article class="engine"><div class="icon">${esc(e.name.slice(0, 2).toUpperCase())}</div><div class="grow"><h3>${esc(e.name)}</h3>${badge(e.detected ? "Model folder found" : "Manual setup", e.detected ? "" : "muted")}<p>${esc(e.note)}</p><p class="path">${esc(e.root || "Use a direct model path")}</p>${e.detected ? `<div class="actions"><button class="secondary" data-engine="${esc(e.id)}">Scan folder</button></div>` : ""}</div></article>`).join("")}</div><div class="panel spaced-panel"><h2>Verification</h2><p>Candidate support depends on engine version, model architecture, and hardware. After migration, load the model in the application and run a prompt before releasing recoverable copies.</p></div>`;
}
function jobs() {
  return `<article class="panel"><div class="panel-header"><h2>Migration transactions</h2>${button("refresh", "Refresh")}</div>${state.catalog.jobs.length ? state.catalog.jobs.map((j) => `<div class="row"><div class="icon">↻</div><div class="grow"><strong>${esc(j.model.name)}</strong><small>${size(j.logical_bytes)} • ${esc(j.id)}</small><small>${j.state === "complete" ? `Estimated eligible reclaim: ${size(j.potential_reclaim_bytes)}` : ""}</small>${badge(j.state.replaceAll("_", " "), ["complete", "rolled_back"].includes(j.state) ? "" : "warn")}</div><div class="actions">${["preview", "applying"].includes(j.state) ? `<button class="primary" data-job="${j.id}" data-action="apply">${j.state === "preview" ? "Apply" : "Resume"}</button>` : ""}${["awaiting_verification", "finalizing"].includes(j.state) ? `<button class="primary" data-job="${j.id}" data-action="finalize">I verified inference</button>` : ""}${!["rolled_back", "finalizing"].includes(j.state) ? `<button class="secondary" data-job="${j.id}" data-action="rollback">Undo</button>` : ""}</div></div>`).join("") : empty("No transactions yet", "Preview a discovered model to begin a guided migration.")}</article>`;
}
function settings() {
  const c = state.companion;
  return `<article class="panel"><h2>Storage</h2><div class="setting"><div><h3>Central library folder</h3><p>${esc(state.library || "No folder selected")}</p></div>${button("choose-library", "Choose folder")}</div><div class="setting"><div><h3>Migration safety</h3><p>Backups remain until you confirm the model generated successfully in its original application.</p></div>${badge("Enabled")}</div></article><article class="panel"><h2>Desktop companion</h2><p>Pair your mobile device over a private LAN or VPN. HTTPS requires a trusted certificate with a hostname or IP address matching the desktop.</p>${c ? `<div class="fields"><h3>Endpoint: https://${esc(c.address)}</h3><p>Pairing code: <strong>${esc(c.pairing_code || "Used or expired")}</strong></p><p>${c.device_count} paired devices. Pairing codes expire after five minutes.</p><div class="actions">${button("new-pair", "New pairing code")}${button("revoke-device", "Revoke devices")}${button("stop-server", "Stop endpoint", "danger")}${button("remote-refresh", "Refresh")}</div>${c.requests.map((r) => `<div class="row"><div class="grow"><strong>Remote request: ${esc(r.action)}</strong><small>Job ${esc(r.job)}</small></div><div class="actions"><button class="primary" data-request="${esc(r.id)}" data-approve="true">Review</button><button class="secondary" data-request="${esc(r.id)}" data-approve="false">Reject</button></div></div>`).join("")}</div>` : `<div class="fields"><label>Private listen address<input id="bind-address" placeholder="192.168.1.20:8443"></label>${button("start-server", "Select certificate and start", "primary")}</div>`}</article>`;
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
async function downloadDialog() {
  if (!state.library) {
    await chooseLibrary();
    if (!state.library) return;
  }
  modal(
    `<h2>Download from Hugging Face</h2><div class="fields"><label>Repository<input id="hf-repo" placeholder="owner/model"></label><label>Revision<input id="hf-revision" value="main"></label><label>Access token (only for gated repositories)<input id="hf-token" type="password" autocomplete="off"></label></div><p>We resolve the revision to an immutable commit and show the files before downloading.</p>`,
    "Inspect repository",
    async () => {
      const repo = $("#hf-repo").value.trim();
      const revision = $("#hf-revision").value.trim();
      const token = $("#hf-token").value.trim();
      notice("Retrieving repository metadata…");
      const info = await invoke("hf_list", { repo, revision, token });
      const options = info.files.filter((f) => f.name.endsWith(".gguf"));
      modal(
        `<h2>Select model files</h2><p>${esc(info.repo)} · License: ${esc(info.license)}</p><p class="path">Revision ${esc(info.revision)}</p><div class="fields"><label>Model variant<select id="hf-file"><option value="">Complete SafeTensors / MLX checkpoint</option>${options.map((f) => `<option value="${esc(f.name)}">${esc(f.name)} · ${f.bytes == null ? "Size unavailable" : size(f.bytes)}</option>`).join("")}</select></label></div>`,
        "Preview download",
        async () => {
          const filename = $("#hf-file").value;
          const files = await invoke("hf_selection", {
            repository: info,
            filename,
          });
          const total = files.reduce((n, f) => n + (f.bytes || 0), 0);
          const uncertain = files.some((f) => f.bytes == null);
          modal(
            `<h2>Confirm download</h2><p>${esc(info.repo)} · ${files.length} files · ${uncertain ? "At least " : ""}${size(total)}</p><p>License: ${esc(info.license)}. Review the repository license and available disk space before proceeding.</p><div class="stack detail">${files.map((f) => `<div>${esc(f.name)} · ${f.bytes == null ? "Unknown size" : size(f.bytes)}</div>`).join("")}</div>`,
            "Download verified files",
            async () => {
              notice(
                "Downloading model files. Large downloads may take several minutes. Retrying the same immutable revision can resume verified partial payloads.",
              );
              const results = await invoke("hf_download", {
                library: state.library,
                repo,
                revision: info.revision,
                filename,
                token,
              });
              await refresh();
              notice(`Imported ${results.length} verified model bundle(s).`);
            },
          );
        },
      );
    },
  );
}
function navigate(page) {
  state.page = page;
  state.filter = "";
  render();
}
function render() {
  document.querySelectorAll("nav button").forEach((b) => {
    b.classList.toggle("active", b.dataset.page === state.page);
    b.setAttribute(
      "aria-current",
      b.dataset.page === state.page ? "page" : "false",
    );
  });
  $("#heading").textContent = titles[state.page][0];
  $("#description").textContent = titles[state.page][1];
  $("#sidebar-path").textContent = state.library || "Choose a folder to start";
  $("#content").innerHTML = { overview, library, engines, jobs, settings }[
    state.page
  ]();
  wireCompanion();
  $("#choose-library")?.addEventListener("click", () => run(chooseLibrary));
  $("#download-model")?.addEventListener("click", () => run(downloadDialog));
  $("#hero-scan")?.addEventListener("click", () => run(() => scanFolder()));
  $("#view-jobs")?.addEventListener("click", () => navigate("jobs"));
  $("#refresh")?.addEventListener("click", () => run(refresh));
  $("#search")?.addEventListener("change", (e) => {
    state.filter = e.target.value;
    render();
  });
  document
    .querySelectorAll("[data-engine]")
    .forEach(
      (b) =>
        (b.onclick = () =>
          run(() =>
            scanFolder(
              state.engines.find((e) => e.id === b.dataset.engine).root,
            ),
          )),
    );
  document.querySelectorAll("[data-detail]").forEach(
    (b) =>
      (b.onclick = () =>
        run(async () => {
          const m = (
            b.dataset.source === "scan" ? state.scan : state.catalog.models
          )[Number(b.dataset.detail)];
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
          const j = await invoke("preview_migration", {
            library: state.library,
            model,
          });
          await refresh();
          modal(
            `<h2>Preview migration</h2><p>${esc(model.name)} · ${size(j.logical_bytes)}</p><div class="fields"><p>Existing verified payload: ${size(j.already_stored_bytes)}</p><p>Additional staging space: ${size(j.temporary_bytes)}</p><p>Estimated eligible duplicate reclaim: ${size(j.potential_reclaim_bytes)}</p><p>Available library volume space: ${j.available_before == null ? "Unavailable" : size(j.available_before)}</p><p>Destination: <span class="path">${esc(j.root)}</span></p><p>Original files will be temporarily backed up and replaced with hard links. Same-volume hard links are required. Keep sufficient free space for a staged copy. Physical savings depend on allocation and existing links.</p><p>Confirm inference in each affected application before final cleanup.</p></div>`,
            `Stage migration`,
            () => jobAction(j.id, "apply"),
          );
        })),
  );
  $("#verify-health")?.addEventListener("click", () =>
    run(async () => {
      const health = await invoke("check_health", { library: state.library });
      modal(
        `<h2>Library integrity</h2>${health.map((h) => `<div class="row"><div class="grow"><strong>${esc(h.name)}</strong>${h.issues.map((i) => `<small>${esc(i)}</small>`).join("")}</div>${badge(h.healthy ? "Verified" : "Needs attention", h.healthy ? "" : "warn")}</div>`).join("") || "<p>No models to verify.</p>"}`,
        null,
        null,
      );
    }),
  );
  document.querySelectorAll("[data-attach]").forEach(
    (b) =>
      (b.onclick = () =>
        run(async () => {
          const model = state.catalog.models[Number(b.dataset.attach)];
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
    notice(`Migration ${job.state.replaceAll("_", " ")}.`);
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
run(refresh);
