/* Existing-model discovery, editable plans and persisted execution. */
const optimizationState = {
  apps: null,
  folders: scanFoldersState.items,
  plans: [],
  plan: null,
  running: false,
  dirty: false,
  loading: false,
  timer: null,
  library: null,
  reviewOnly: false,
  actionProgress: {},
  foldersOpen: null,
  detailsOpen: false,
  sharingOpen: false,
  sourcesOpen: false,
  modelDetails: new Set(),
};
const optimizationCall = (action, fields = {}) =>
  invoke("optimization_command", {
    library: state.library || "",
    request: { action, ...fields },
  });
const optimizationAppName = (id) =>
  optimizationState.apps?.find((a) => a.id === id)?.name || id;
const optimizationEditable = (action) =>
  ["pending", "blocked", "failed", "interrupted"].includes(action.state) &&
  !action.job_id &&
  !action.output &&
  !action.attachment_id &&
  !action.retired_files?.length;

const optimizationMediaScope = () => state.page === "media-optimization";
const optimizationIsMedia = (m) => !!(m.central || m.copies[0]?.model)?.media;
function optimizationView(plan) {
  const media = optimizationMediaScope();
  const models = plan.models.filter((m) =>
    media
      ? optimizationIsMedia(m)
      : !optimizationIsMedia(m) ||
        isSharedEncoder(m.central || m.copies[0]?.model),
  );
  const keys = new Set([
    ...models.map((m) => m.key),
    ...(media ? [] : plan.adapters.map((a) => a.id)),
  ]);
  return {
    ...plan,
    models,
    adapters: media ? [] : plan.adapters,
    actions: plan.actions.filter(
      (a) =>
        (keys.has(a.model_key) || (!media && a.kind === "setup")) &&
        (media
          ? a.kind === "centralize"
          : !a.target_app ||
            ["lmstudio", "ollama", "unsloth", "huggingface"].includes(
              a.target_app,
            )),
    ),
    apps: media
      ? []
      : plan.apps.filter((a) =>
          ["lmstudio", "ollama", "unsloth", "huggingface"].includes(a.id),
        ),
  };
}
function optimizationOutsideSelection(plan) {
  const ids = new Set(optimizationView(plan).actions.map((a) => a.id));
  return plan.actions.filter(
    (a) =>
      a.selected &&
      !ids.has(a.id) &&
      a.state !== "rolled_back" &&
      !(a.state === "complete" && (a.cleanup_complete || !a.job_id)),
  );
}
async function optimizationUseScope() {
  const outside = optimizationOutsideSelection(optimizationState.plan);
  if (outside.some((a) => !optimizationEditable(a)))
    throw new Error(
      "Finish or recover the other workspace's started actions before changing its selection.",
    );
  outside.forEach((a) => {
    a.selected = false;
  });
  optimizationState.dirty = true;
  await saveOptimization();
}
function optimization() {
  const o = optimizationState;
  const plan = o.plan;
  return `${plan ? "" : `<div class="opt-steps" aria-label="Optimization workflow"><span>1 · Scan</span><span>2 · Review and adjust</span><span>3 · Execute</span><span>4 · Verify</span><span>5 · Optional cleanup</span></div>`}
  ${o.reviewOnly ? '<article class="panel"><h2>Review only · execution disabled</h2><p>Execution is disabled in this review window. Your model files are unchanged.</p></article>' : ""}
  ${plan ? `<details id="opt-scan-details" class="panel" ${o.sourcesOpen ? "open" : ""}><summary>Scan folders and detected apps</summary>` : '<article class="panel">'}<div class="panel-header"><div><h2>${optimizationMediaScope() ? "Centralize existing media assets" : "Make the most of language models you already have"}</h2><p>${optimizationMediaScope() ? "Review duplicate media files here. Use the image, video, and audio workspaces for setup composition, sharing, and generation." : "Find copies, centralize compatible files, and share language models across your apps. Conversion and adapter merging are optional."}</p></div>${button("opt-discover", o.loading ? "Checking apps…" : "Refresh apps")}</div>
  ${!state.library ? `<p>Choose one central library folder, including an external drive. The preview will account for transfers between drives.</p>${button("choose-library", "Choose central library", "primary")}` : `<p class="path">Central library: ${esc(state.library)}</p>`}
  <div class="opt-app-grid">${
    (o.apps || [])
      .filter((app) =>
        optimizationMediaScope()
          ? !["lmstudio", "ollama", "huggingface"].includes(app.id)
          : ["lmstudio", "ollama", "unsloth", "huggingface"].includes(app.id),
      )
      .map(
        (app) =>
          `<div class="card"><strong>${esc(app.name)}</strong> ${badge(app.installed ? "Installation found" : app.id === "huggingface" ? "Cache source" : "Installation unconfirmed", app.installed ? "good" : "muted")}<small>${esc(app.evidence.join(" · ") || "A model folder alone does not establish app installation.")}</small>${app.folders.map((f) => `<small class="path">${esc(f.path)} · ${f.exists ? "Folder found" : "Folder unavailable"}</small>`).join("")}</div>`,
      )
      .join("") || "<p>Checking installed apps and known stores…</p>"
  }</div>
  <details id="opt-folders" ${(o.foldersOpen ?? !plan) ? "open" : ""}><summary>Folders to scan</summary>${scanFolderListMarkup(o.running || state.busy)}<div class="actions spaced-stack">${button("opt-add-folder", "Add custom folder")}${button("opt-add-detected", "Add detected folders")}${button("opt-scan", "Scan and suggest plan", "primary")}</div><p>Scanning reads model files and hashes. Source files are changed only after you review and execute a plan.</p></details>
  ${o.plans.length ? `<div class="fields spaced-stack"><label>Saved plans<select id="opt-saved"><option value="">Choose a saved plan</option>${o.plans.map((p) => `<option value="${esc(p.id)}" ${plan?.id === p.id ? "selected" : ""}>${esc(new Date(p.created * 1000).toLocaleString())} · ${esc(p.state.replaceAll("_", " "))} · ${p.actions} actions</option>`).join("")}</select></label>${button("opt-load", "Load plan")}</div>` : ""}${plan ? "</details>" : "</article>"}
  ${plan && optimizationOutsideSelection(plan).length ? `<article class="panel warning"><p>${optimizationOutsideSelection(plan).length} selected actions are outside this workspace. Space estimates include those actions. Review the selection before execution.</p>${button("opt-scope-only", optimizationMediaScope() ? "Use only media actions" : "Use only language-model actions")}</article>` : ""}
  ${plan ? optimizationPlan(optimizationView(plan)) : ""}`;
}
// Batch targets are deliberately modest; estimates are recalculated when saved.
function optimizationModelName(model) {
  const bundles = [model.central, ...model.copies.map((c) => c.model)].filter(
    Boolean,
  );
  return (bundles.find((b) => !/^sha256[-:]/.test(b.name)) || bundles[0]).name;
}
function optimizationBatches(plan) {
  plan = optimizationView(plan);
  const eligible = plan.models.filter(
    (m) =>
      m.copies.length > 1 ||
      plan.actions.some(
        (a) =>
          a.model_key === m.key &&
          a.kind === "register" &&
          !a.source_action &&
          a.target_app !== "ollama" &&
          !a.blocked_reason &&
          plan.apps.some((app) => app.id === a.target_app && app.installed) &&
          !optimizationAlreadyAvailable(
            m,
            plan.apps.find((app) => app.id === a.target_app),
          ),
      ),
  );
  eligible.sort(
    (a, b) =>
      Number(b.copies.length > 1) - Number(a.copies.length > 1) ||
      (a.central || a.copies[0].model).bytes -
        (b.central || b.copies[0].model).bytes ||
      a.key.localeCompare(b.key),
  );
  const limit = 32 * 1024 ** 3;
  const batches = [];
  for (const model of eligible) {
    const bytes = model.central ? 0 : model.copies[0].model.bytes;
    let batch = batches.at(-1);
    const duplicates = model.copies.length > 1;
    if (
      !batch ||
      batch.bytes + bytes > limit ||
      batch.duplicates !== duplicates
    ) {
      batch = { models: [], bytes: 0, duplicates };
      batches.push(batch);
    }
    batch.models.push(model);
    batch.bytes += bytes;
  }
  return batches;
}
function optimizationSelectBatch(index) {
  const o = optimizationState;
  const batch = optimizationBatches(o.plan)[index];
  if (!batch || o.running) return;
  // Do not silently start another batch while app checks or cleanup are outstanding.
  if (
    o.plan.actions.some(
      (a) =>
        a.selected &&
        !optimizationEditable(a) &&
        a.state !== "rolled_back" &&
        !(a.state === "complete" && (!a.job_id || a.cleanup_complete)),
    )
  )
    throw new Error(
      "Finish app checks and recovery backup cleanup for the current batch before choosing the next.",
    );
  const keys = new Set(batch.models.map((m) => m.key));
  for (const a of o.plan.actions.filter(optimizationEditable)) {
    const model = o.plan.models.find((m) => m.key === a.model_key);
    const app = optimizationView(o.plan).apps.find(
      (app) => app.id === a.target_app,
    );
    a.selected =
      keys.has(a.model_key) &&
      !a.blocked_reason &&
      (a.kind === "centralize" ||
        (a.kind === "register" &&
          !a.source_action &&
          a.target_app !== "ollama" &&
          app?.installed &&
          !optimizationAlreadyAvailable(model, app)));
  }
  o.dirty = true;
  render();
}
function optimizationPlan(plan) {
  const o = optimizationState,
    e = plan.estimates;
  const selected = plan.actions.filter(
    (a) =>
      a.selected &&
      a.state !== "rolled_back" &&
      !(
        a.state === "complete" &&
        (a.cleanup_complete || (!a.job_id && !a.retired_files?.length))
      ),
  );
  const models = plan.models.filter((m) =>
    selected.some((a) => a.model_key === m.key),
  );
  const shares = selected.filter(
    (a) => a.kind === "register" && !a.source_action,
  );
  const copies = selected.filter(
    (a) => a.kind === "register" && a.target_app === "ollama",
  );
  const batches = optimizationBatches(plan);
  return `<article class="panel opt-review"><div class="panel-header"><div><h2>Your suggested action plan</h2><p>${models.length} models in this batch · ${o.dirty ? "Save to update space estimates" : "Saved"}</p></div><div class="actions">${button("opt-save", "Save adjustments")}${o.reviewOnly ? badge("Execution disabled", "muted") : o.running ? button("opt-stop", "Pause execution", "primary") : button("opt-execute", "Review and execute", "primary")}</div></div>
  <p>${optimizationMediaScope() ? "Consolidate media duplicates first, then use the media workspaces for app sharing and generation validation." : "Consolidate duplicates first, then share compatible models through references."} Verify each batch before continuing; backup removal is a separate decision.</p>
  <div class="metrics"><div class="card"><div class="label">Recover after cleanup</div><div class="metric mint">${size(e.recoverable_after_cleanup)}</div></div><div class="card"><div class="label">Space needed for this batch</div><div class="metric">${size(e.staging_bytes)}</div><small>${size(e.available_bytes)} available${o.dirty ? " · estimate pending save" : ""}</small></div><div class="card"><div class="label">${optimizationMediaScope() ? "New app-managed copies" : "New Ollama copies"}</div><div class="metric">${copies.length}</div>${copies.length ? `<small>Up to ${size(e.native_copy_bytes_estimate || 0)} extra</small>` : optimizationMediaScope() ? "<small>Reference sharing stays in the media workspace</small>" : "<small>Existing Ollama models stay usable</small>"}</div></div>
  ${e.staging_bytes + (e.native_copy_bytes_estimate || 0) + e.derived_bytes_estimate + e.conversion_working_bytes_estimate > e.available_bytes ? '<p class="warning">This selection exceeds available space. Choose a smaller batch or another destination.</p>' : ""}
  <h3>This batch</h3><ul class="opt-batch-models">${
    models
      .map((m) => {
        const b = m.central || m.copies[0].model;
        const targets = [
          ...new Set(
            shares
              .filter((a) => a.model_key === m.key)
              .map((a) => optimizationAppName(a.target_app)),
          ),
        ];
        return `<li><strong>${esc(optimizationModelName(m))}</strong>${modelUseMarkup(b)}<small>${m.copies.length > 1 ? `Consolidate ${m.copies.length} locations` : "Keep one central model"}${targets.length ? ` · Share with ${esc(targets.join(" and "))}` : ""}</small></li>`;
      })
      .join("") || "<li>No models selected.</li>"
  }</ul>
  <details class="spaced-stack"><summary>Choose a different batch · ${batches.length} available</summary><p>One batch at a time, targeting 32 GiB or less. A larger individual model stays intact. Save to check actual space before execution.</p><div class="opt-batches">${batches.map((b, i) => `<div><strong>Batch ${i + 1} · ${b.duplicates ? "Deduplicate and share" : "Share through references"}</strong><small>${b.models.length} models · ~${size(b.bytes)} staging</small><button class="secondary" data-opt-batch="${i}" ${o.running ? "disabled" : ""}>Choose batch ${i + 1}</button></div>`).join("")}</div></details>
  ${o.running || selected.some((a) => a.state !== "pending") ? `<div data-opt-overall-progress>${optimizationOverallProgress(plan)}</div>` : ""}
  ${plan.warnings.length ? `<details class="spaced-stack"><summary>Scan notes (${plan.warnings.length})</summary><ul>${plan.warnings.map((w) => `<li>${esc(w)}</li>`).join("")}</ul></details>` : ""}
  </article>
  ${optimizationMediaScope() ? "" : `<details id="opt-sharing-details" class="panel" ${o.sharingOpen ? "open" : ""}><summary>Adjust which apps can use each model</summary>${optimizationSharing(plan)}</details>`}
  <details id="opt-model-details" class="panel" ${o.detailsOpen ? "open" : ""}><summary>${optimizationMediaScope() ? "Individual actions and paths" : "Advanced · individual actions, paths and conversion tools"}</summary>
  ${
    optimizationMediaScope()
      ? ""
      : `<p>Conversion, quantization and new Ollama imports are optional and can use additional space.</p>
  <details><summary>Conversion tools and optional managed setup</summary><div class="fields">${[
    ["python", "Python executable"],
    ["converter", "GGUF converter"],
    ["quantizer", "Quantizer executable"],
    ["ollama", "Ollama executable"],
  ]
    .map(
      ([key, label]) =>
        `<label>${label}<input data-opt-tool="${key}" value="${esc(plan.tools[key] || "")}" ${o.running ? "disabled" : ""}></label>`,
    )
    .join("")}</div>${plan.actions
    .filter((a) => a.kind === "setup")
    .map(optimizationAction)
    .join("")}</details>`
  }
  ${plan.models
    .map((m) => {
      const b = m.central || m.copies[0].model;
      const attention = plan.actions.some(
        (a) => a.model_key === m.key && a.selected && a.state !== "pending",
      );
      return `<details class="opt-model" data-opt-model="${esc(m.key)}" ${attention || o.modelDetails.has(m.key) ? "open" : ""}><summary>${esc(optimizationModelName(m))} · ${size(b.bytes)}</summary>${modelUseMarkup(b)}${m.copies.map((c) => `<p class="path">${esc(c.apps.join(", "))}: ${esc(c.model.root)}</p>`).join("")}${plan.actions
        .filter((a) => a.model_key === m.key)
        .map(optimizationAction)
        .join("")}</details>`;
    })
    .join("")}
  ${plan.adapters
    .map(
      (a) =>
        `<details><summary>Adapter: ${esc(a.root.split(/[\\/]/).pop())}</summary>${plan.actions
          .filter((action) => action.model_key === a.id)
          .map(optimizationAction)
          .join("")}</details>`,
    )
    .join("")}
  </details>${!plan.models.length && !plan.adapters.length ? empty("No complete models found", "Check scan notes or add your model folders.") : ""}`;
}
function optimizationOverallProgress(plan) {
  const selected = plan.actions.filter(
    (a) => a.selected && a.state !== "rolled_back",
  );
  if (!selected.length) return "";
  const processed = selected.filter((a) =>
    [
      "complete",
      "awaiting_verification",
      "awaiting_setup",
      "failed",
      "blocked",
      "interrupted",
    ].includes(a.state),
  ).length;
  const waiting = selected.filter((a) =>
    ["awaiting_verification", "awaiting_setup"].includes(a.state),
  ).length;
  return (
    progressBar("Selected actions processed", {
      completed: processed,
      total: selected.length,
      unit: "actions",
    }) +
    `<small>${waiting} awaiting app checks or setup. Failed and blocked actions need attention before completion.</small>`
  );
}
function optimizationActionProgress(action) {
  const active = [...operationProgress.values()].find(
    (op) => (op.progress?.action_id || op.actionId) === action.id,
  );
  const data = active?.progress || optimizationState.actionProgress[action.id];
  if (active)
    return progressBar(data?.label || `Working: ${action.title}`, data || {});
  if (action.state === "running")
    return progressBar(`Working: ${action.title}`);
  const labels = {
    pending: "Queued",
    blocked: "Blocked",
    failed: "Failed",
    interrupted: "Paused; resume required",
    awaiting_verification: "File work finished · awaiting app verification",
    awaiting_setup: "File work finished · awaiting app setup",
    complete: "Complete",
    rolled_back: "Rolled back",
  };
  const done = [
    "awaiting_verification",
    "awaiting_setup",
    "complete",
    "rolled_back",
  ].includes(action.state);
  return progressBar(
    labels[action.state] || action.state,
    { completed: done ? 1 : 0, total: 1 },
    action.error ? "has-error" : "",
  );
}
function updateOptimizationProgress() {
  const plan = optimizationState.plan;
  if (!plan) return;
  document.querySelectorAll("[data-opt-progress]").forEach((node) => {
    const action = plan.actions.find((a) => a.id === node.dataset.optProgress);
    if (action) node.innerHTML = optimizationActionProgress(action);
  });
  const overall = document.querySelector("[data-opt-overall-progress]");
  if (overall) overall.innerHTML = optimizationOverallProgress(plan);
}
function optimizationAlreadyAvailable(model, app) {
  const normalize = (name) => name.toLowerCase().replace(/[^a-z0-9]/g, "");
  return model.copies.some((c) =>
    c.apps.some((name) =>
      [normalize(app.id), normalize(app.name)].some((target) =>
        normalize(name).includes(target),
      ),
    ),
  );
}
function optimizationSharing(plan) {
  if (!plan.models.length) return "";
  return `<article class="panel"><div class="panel-header"><div><h2>Use your models across apps</h2><p>Share unique models as well as duplicates. Select a target app to reuse existing weights; required centralization is selected with it. App inference must still be verified.</p></div><button id="opt-suggest-sharing" class="secondary" ${optimizationState.running ? "disabled" : ""}>Suggest reference sharing</button></div><p>Suggestions apply to selected models. References reuse central weights. Ollama imports create app-managed copies and require an explicit selection.</p><div class="table-scroll"><table aria-label="Model sharing opportunities"><thead><tr><th>Model and current apps</th>${plan.apps.map((app) => `<th>${esc(app.name)}</th>`).join("")}</tr></thead><tbody>${plan.models
    .map((model) => {
      const bundle = model.central || model.copies[0]?.model;
      return `<tr><td><strong>${esc(bundle.name)}</strong><small>${esc([...new Set(model.copies.flatMap((c) => c.apps))].join(", ") || "Central library")}</small></td>${plan.apps
        .map((app) => {
          if (optimizationAlreadyAvailable(model, app))
            return `<td>${badge("Already available", "good")}</td>`;
          const action = plan.actions.find(
            (a) =>
              a.kind === "register" &&
              !a.source_action &&
              a.model_key === model.key &&
              a.target_app === app.id,
          );
          if (!action) return "<td>—</td>";
          if (action.blocked_reason)
            return `<td><small>${esc(action.blocked_reason)}</small></td>`;
          if (!optimizationEditable(action))
            return `<td>${badge(action.state.replaceAll("_", " "), "muted")}</td>`;
          return `<td><label class="check-row"><input type="checkbox" data-opt-share="${esc(action.id)}" aria-label="Use ${esc(bundle.name)} in ${esc(app.name)}" ${action.selected ? "checked" : ""} ${optimizationState.running ? "disabled" : ""}><span>${app.id === "ollama" ? "Import · may copy weights" : app.installed ? "Use reference" : "After app setup"}</span></label></td>`;
        })
        .join("")}</tr>`;
    })
    .join("")}</tbody></table></div></article>`;
}
function selectOptimizationSharing(action, selected) {
  if (!optimizationEditable(action)) return;
  action.selected = selected;
  if (selected)
    for (const id of action.depends_on) {
      const required = optimizationState.plan.actions.find((a) => a.id === id);
      if (required?.kind === "centralize" && optimizationEditable(required))
        required.selected = true;
    }
  optimizationState.dirty = true;
}
function optimizationAction(action) {
  const o = optimizationState;
  const editable = optimizationEditable(action) && !o.running;
  const destination =
    ["centralize", "convert", "merge"].includes(action.kind) ||
    action.target_app === "lmstudio";
  const selected = action.selected;
  const body = `<div class="opt-action" data-opt-action="${esc(action.id)}"><div class="row"><label class="check-row grow"><input data-opt-select type="checkbox" ${selected ? "checked" : ""} ${editable ? "" : "disabled"}><strong>${esc(action.title)}</strong></label>${badge(action.state.replaceAll("_", " "), action.state === "complete" ? "good" : action.blocked_reason || action.error ? "warn" : "muted")}</div>
  <p>${esc(action.reason)}</p><div data-opt-progress="${esc(action.id)}">${optimizationActionProgress(action)}</div>${action.blocked_reason ? `<p class="warning">${esc(action.blocked_reason)}</p>` : ""}${action.error ? `<p class="warning">${esc(action.error)}</p>` : ""}
  ${action.depends_on.length ? `<small>Requires: ${action.depends_on.map((id) => esc(o.plan.actions.find((a) => a.id === id)?.title || id)).join("; ")}</small>` : ""}
  <div class="fields">${destination ? `<label>${action.target_app === "lmstudio" ? "LM Studio models folder (absolute path)" : "Output folder within central library"}<input data-opt-setting="destination" value="${esc(action.settings.destination)}" ${editable ? "" : "disabled"}></label>` : ""}
  ${
    action.kind === "convert"
      ? `<label>Output preset<select data-opt-setting="recipe" ${editable ? "" : "disabled"}>${[
          ["gguf_q4_k_m", "GGUF Q4_K_M · smaller"],
          ["gguf_q5_k_m", "GGUF Q5_K_M · balanced"],
          ["gguf_q8_0", "GGUF Q8_0 · higher precision"],
          ["gguf_f16", "GGUF F16 · format conversion"],
          ["mlx_4", "MLX 4-bit · Apple Silicon"],
          ["mlx_8", "MLX 8-bit · Apple Silicon"],
        ]
          .map(
            ([value, label]) =>
              `<option value="${value}" ${action.settings.recipe === value ? "selected" : ""}>${label}</option>`,
          )
          .join("")}</select></label>`
      : ""
  }
  ${
    action.kind === "merge"
      ? `<label>Original base checkpoint<select data-opt-setting="base_key" ${editable ? "" : "disabled"}><option value="">Choose original base</option>${o.plan.models
          .filter(
            (m) =>
              m.floating_point &&
              (m.central || m.copies[0].model).format === "safe_tensors",
          )
          .map(
            (m) =>
              `<option value="${esc(m.key)}" ${action.settings.base_key === m.key ? "selected" : ""}>${esc((m.central || m.copies[0].model).name)} · ${esc((m.central || m.copies[0].model).root)}</option>`,
          )
          .join(
            "",
          )}</select></label><label>Original base revision / provenance<input data-opt-setting="base_provenance" value="${esc(action.settings.base_provenance)}" placeholder="Original commit or verified local snapshot provenance" ${editable ? "" : "disabled"}></label>`
      : ""
  }</div>
  ${action.output ? `<p class="path">Output: ${esc(action.output.root)}</p>` : ""}
  <div class="actions">${["awaiting_verification", "awaiting_setup"].includes(action.state) || (action.state === "complete" && action.kind !== "retire" && action.output && !action.cleanup_complete) ? `<button class="primary" data-opt-verify="${esc(action.id)}">${action.state === "awaiting_setup" ? "Confirm setup and inference" : "Record inference checks"}</button>` : ""}${action.state === "complete" && (action.job_id || action.retired_files?.length) && !action.cleanup_complete ? `<button class="secondary" data-opt-cleanup="${esc(action.id)}">Release recovery backups</button>` : ""}${!["pending", "rolled_back"].includes(action.state) && (action.job_id || action.attachment_id || action.output || action.retired_files?.length) ? `<button class="secondary" data-opt-rollback="${esc(action.id)}">Roll back action</button>` : ""}${["convert", "merge"].includes(action.kind) && ["failed", "interrupted"].includes(action.state) ? `<button class="secondary" data-opt-discard="${esc(action.id)}">Discard working files</button>` : ""}${action.log ? `<button class="secondary" data-opt-log="${esc(action.id)}">View execution details</button>` : ""}</div></div>`;
  return selected || !["pending", "blocked"].includes(action.state)
    ? body
    : `<details class="opt-optional"><summary>${esc(action.title)} · Optional</summary>${body}</details>`;
}
async function refreshOptimization() {
  const o = optimizationState;
  if (o.loading) return;
  o.loading = true;
  const library = state.library;
  try {
    if (o.library !== library) {
      o.plan = null;
      o.plans = [];
      o.dirty = false;
      o.library = library;
    }
    const discovered = await optimizationCall("discover");
    if (library !== state.library) return;
    o.apps = discovered.apps;
    seedScanFolders(
      o.apps.flatMap((app) =>
        app.folders
          .filter((f) => f.exists)
          .map((f) => ({
            path: f.path,
            app: app.name,
            apps: [app.name],
            selected: true,
          })),
      ),
    );
    o.folders = scanFoldersState.items;
    if (library) o.plans = await optimizationCall("list");
  } catch (error) {
    notice(String(error), true);
  } finally {
    o.loading = false;
    if (["optimization", "media-optimization"].includes(state.page)) render();
  }
}
function optimizationCollect() {
  const plan = optimizationState.plan;
  const edits = [];
  document.querySelectorAll("[data-opt-action]").forEach((node) => {
    const original = plan.actions.find((a) => a.id === node.dataset.optAction);
    if (!optimizationEditable(original)) return;
    const settings = { ...original.settings };
    node
      .querySelectorAll("[data-opt-setting]")
      .forEach(
        (input) => (settings[input.dataset.optSetting] = input.value.trim()),
      );
    edits.push({
      id: original.id,
      selected: node.querySelector("[data-opt-select]").checked,
      settings,
    });
  });
  for (const action of plan.actions.filter(optimizationEditable)) {
    if (!edits.some((edit) => edit.id === action.id))
      edits.push({
        id: action.id,
        selected: action.selected,
        settings: { ...action.settings },
      });
  }
  const tools = { ...plan.tools };
  document
    .querySelectorAll("[data-opt-tool]")
    .forEach(
      (input) => (tools[input.dataset.optTool] = input.value.trim() || null),
    );
  return { edits, tools };
}
async function saveOptimization() {
  const o = optimizationState;
  if (!o.plan || o.running) return;
  const fields = optimizationCollect();
  o.plan = await optimizationCall("edit", {
    id: o.plan.id,
    revision: o.plan.revision,
    ...fields,
  });
  o.dirty = false;
  render();
}
function optimizationPoll() {
  const o = optimizationState;
  if (o.timer || !o.running || !o.plan) return;
  o.timer = setTimeout(async () => {
    o.timer = null;
    try {
      const plan = await optimizationCall("get", { id: o.plan.id });
      if (o.running) o.plan = plan;
      if (
        o.running &&
        ["optimization", "media-optimization"].includes(state.page) &&
        !$("#dialog").open
      )
        render();
    } catch (error) {
      notice(`Plan progress: ${error}`, true);
    }
    optimizationPoll();
  }, 1000);
}
async function reviewOptimization() {
  const o = optimizationState;
  if (o.reviewOnly)
    throw new Error("Plan execution is disabled in this review window.");
  if (o.dirty) await saveOptimization();
  if (optimizationOutsideSelection(o.plan).length)
    throw new Error(
      "This selection includes actions from the other workspace. Use only this workspace’s actions before execution.",
    );
  const selected = o.plan.actions.filter(
    (a) =>
      a.selected &&
      ![
        "complete",
        "awaiting_verification",
        "awaiting_setup",
        "rolled_back",
      ].includes(a.state),
  );
  if (!selected.length)
    throw new Error(
      "Select actions to execute, or verify the completed actions.",
    );
  const blocked = selected.filter((a) => a.blocked_reason);
  modal(
    `<h2>Execute this batch</h2><p>${new Set(selected.map((a) => a.model_key).filter(Boolean)).size} models · ${size(o.plan.estimates.staging_bytes)} staging space. Originals stay in recovery backups until you verify the batch and explicitly release them.</p><p>Destination: <span class="path">${esc(o.plan.library)}</span></p>${selected.some((a) => a.target_app === "ollama") ? '<p class="warning">This batch includes native Ollama imports, which may add copies.</p>' : ""}${blocked.length ? `<p class="warning">${blocked.length} actions are blocked. Resolve them before completing this batch.</p>` : ""}<details><summary>Individual actions (${selected.length})</summary><ul>${selected.map((a) => `<li>${esc(a.title)}</li>`).join("")}</ul></details><label class="check-row"><input type="checkbox" id="opt-idle"><span>I have saved my work and unloaded the affected models. Source files will stay idle and required drives connected.</span></label>`,
    "Execute selected plan",
    async () => {
      if (!$("#opt-idle").checked)
        throw new Error("Confirm the source files are idle before execution.");
      const id = o.plan.id;
      const revision = o.plan.revision;
      o.running = true;
      render();
      optimizationPoll();
      try {
        o.plan = await optimizationCall("execute", {
          id,
          revision,
          apps_closed: true,
        });
        notice(
          "Plan progress saved. Review the results and record actual inference checks.",
        );
      } finally {
        o.running = false;
        clearTimeout(o.timer);
        o.timer = null;
        o.plan = await optimizationCall("get", { id });
        await refresh();
      }
    },
  );
}
function optimizationVerification(action) {
  const o = optimizationState;
  let apps = action.target_app
    ? [action.target_app]
    : action.kind === "centralize"
      ? [
          ...new Set(
            o.plan.models
              .find((m) => m.key === action.model_key)
              ?.copies.flatMap((c) => c.apps) || [],
          ),
        ]
      : o.plan.actions
          .filter(
            (a) => a.selected && a.source_action === action.id && a.target_app,
          )
          .map((a) => a.target_app);
  if (["convert", "merge"].includes(action.kind)) {
    const retire = o.plan.actions.find(
      (a) => a.kind === "retire" && a.selected && a.source_action === action.id,
    );
    if (retire)
      apps.push(
        ...(o.plan.models
          .find((m) => m.key === retire.model_key)
          ?.copies.flatMap((c) => c.apps) || []),
      );
  }
  if (!apps.length) apps = ["local runtime"];
  const capturedApps = [...new Set(apps)];
  modal(
    `<h2>Verify actual inference</h2><p>${esc(action.title)}</p><p>${esc(action.reason)}</p><p>Open the output in each app and run a prompt. For multimodal models, also test an actual image or audio input. Loading checks do not establish equivalent quality or training resumability.</p>${capturedApps.map((app, i) => `<label class="check-row"><input type="checkbox" data-opt-confirm-app="${i}"><span>I verified loading and inference in ${esc(optimizationAppName(app))}.</span></label>`).join("")}<label class="check-row"><input type="checkbox" id="opt-modality"><span>I tested the relevant image/audio inputs, if this is a multimodal model.</span></label>`,
    "Save inference checks",
    async () => {
      const apps = capturedApps.filter(
        (_, i) =>
          document.querySelector(`[data-opt-confirm-app="${i}"]`).checked,
      );
      o.plan = await optimizationCall("verify", {
        id: o.plan.id,
        action_id: action.id,
        apps,
        modality_tested: $("#opt-modality").checked,
      });
      notice(
        "Inference checks saved. Recovery backup cleanup remains a separate action.",
      );
    },
  );
}
function wireOptimization() {
  const o = optimizationState;
  $("#opt-scope-only")?.addEventListener("click", () =>
    run(optimizationUseScope),
  );
  document.querySelectorAll("[data-opt-model]").forEach(
    (node) =>
      (node.ontoggle = () => {
        if (node.open) o.modelDetails.add(node.dataset.optModel);
        else o.modelDetails.delete(node.dataset.optModel);
      }),
  );
  for (const [id, key] of [
    ["opt-scan-details", "sourcesOpen"],
    ["opt-model-details", "detailsOpen"],
    ["opt-sharing-details", "sharingOpen"],
  ]) {
    const node = document.getElementById(id);
    if (node)
      node.ontoggle = () => {
        o[key] = node.open;
      };
  }
  document
    .querySelectorAll("[data-opt-batch]")
    .forEach(
      (node) =>
        (node.onclick = () =>
          run(async () =>
            optimizationSelectBatch(Number(node.dataset.optBatch)),
          )),
    );
  $("#opt-discover")?.addEventListener("click", () => run(refreshOptimization));
  document.querySelectorAll("[data-opt-share]").forEach((input) => {
    input.onchange = () => {
      selectOptimizationSharing(
        o.plan.actions.find((a) => a.id === input.dataset.optShare),
        input.checked,
      );
      render();
    };
  });
  $("#opt-suggest-sharing")?.addEventListener("click", () => {
    for (const model of o.plan.models.filter((m) =>
      o.plan.actions.some((a) => a.selected && a.model_key === m.key),
    ))
      for (const app of optimizationView(o.plan).apps.filter(
        (app) => app.installed && app.id !== "ollama",
      )) {
        const action = o.plan.actions.find(
          (a) =>
            a.kind === "register" &&
            !a.source_action &&
            a.model_key === model.key &&
            a.target_app === app.id,
        );
        if (
          action &&
          !action.blocked_reason &&
          !optimizationAlreadyAvailable(model, app)
        )
          selectOptimizationSharing(action, true);
      }
    render();
  });
  if ($("#opt-folders"))
    $("#opt-folders").ontoggle = (event) => {
      o.foldersOpen = event.currentTarget.open;
    };
  wireScanFolderList($("#content"), (redraw) => {
    if (redraw) render();
  });
  $("#opt-add-folder")?.addEventListener("click", () =>
    run(() => addPickedScanFolders()),
  );
  $("#opt-add-detected")?.addEventListener("click", () =>
    run(async () => {
      addScanFolders(
        (o.apps || []).flatMap((app) =>
          app.folders
            .filter((f) => f.exists)
            .map((f) => ({
              path: f.path,
              app: app.name,
              apps: [app.name],
              selected: true,
            })),
        ),
      );
    }),
  );
  $("#opt-scan")?.addEventListener("click", () =>
    run(async () => {
      if (o.running)
        throw new Error("Pause the active plan before scanning again.");
      if (o.dirty)
        throw new Error(
          "Save the current plan adjustments before starting another scan.",
        );
      if (!state.library) {
        await chooseLibrary();
        if (!state.library) return;
      }
      const folders = selectedScanFolders();
      if (!folders.length)
        throw new Error("Select or add at least one source folder.");
      notice(
        "Reading model bundles and hashing files. Large stores can take several minutes.",
      );
      o.actionProgress = {};
      o.plan = await optimizationCall("scan", { folders });
      o.library = state.library;
      const ids = new Set(optimizationView(o.plan).actions.map((a) => a.id));
      for (const action of o.plan.actions)
        if (!ids.has(action.id) && optimizationEditable(action))
          action.selected = false;
      o.foldersOpen = false;
      o.plan = await optimizationCall("edit", {
        id: o.plan.id,
        revision: o.plan.revision,
        tools: o.plan.tools,
        edits: o.plan.actions.filter(optimizationEditable).map((a) => ({
          id: a.id,
          selected: a.selected,
          settings: a.settings,
        })),
      });
      o.dirty = false;
      o.plans = await optimizationCall("list");
      notice(
        "Suggested plan saved. Review destinations, app compatibility, and optional conversions before executing.",
      );
    }),
  );
  $("#opt-load")?.addEventListener("click", () =>
    run(async () => {
      if (o.running || o.dirty)
        throw new Error(
          "Pause execution and save adjustments before loading another plan.",
        );
      const id = $("#opt-saved").value;
      if (id) o.plan = await optimizationCall("get", { id });
    }),
  );
  $("#opt-save")?.addEventListener("click", () => run(saveOptimization));
  $("#opt-execute")?.addEventListener("click", () => run(reviewOptimization));
  $("#opt-stop")?.addEventListener("click", async () => {
    try {
      await invoke("optimization_stop");
      notice(
        "Pausing. The current file operation may finish before the plan stops.",
      );
    } catch (e) {
      notice(String(e), true);
    }
  });
  document
    .querySelectorAll("[data-opt-select], [data-opt-setting], [data-opt-tool]")
    .forEach((input) =>
      input.addEventListener("change", () => {
        const row = input.closest("[data-opt-action]");
        if (row) {
          const action = o.plan.actions.find(
            (a) => a.id === row.dataset.optAction,
          );
          if (input.hasAttribute("data-opt-select"))
            action.selected = input.checked;
          else if (input.dataset.optSetting)
            action.settings[input.dataset.optSetting] = input.value.trim();
        } else if (input.dataset.optTool)
          o.plan.tools[input.dataset.optTool] = input.value.trim() || null;
        o.dirty = true;
        const save = $("#opt-save");
        if (save) save.textContent = "Save adjustments · changed";
        render();
      }),
    );
  document
    .querySelectorAll("[data-opt-verify]")
    .forEach(
      (control) =>
        (control.onclick = () =>
          optimizationVerification(
            o.plan.actions.find((a) => a.id === control.dataset.optVerify),
          )),
    );
  for (const operation of ["cleanup", "rollback"])
    document.querySelectorAll(`[data-opt-${operation}]`).forEach(
      (control) =>
        (control.onclick = () => {
          const action = o.plan.actions.find(
            (a) => a.id === control.getAttribute(`data-opt-${operation}`),
          );
          modal(
            `<h2>${operation === "cleanup" ? "Release recovery backups" : "Roll back this action"}</h2><p>${esc(action.title)}</p><p>${operation === "cleanup" ? "Remove the retained pre-migration copies after the recorded inference checks. Verified shared weights remain in the central library." : "Restore original source references where applicable. Derived models, installed tools, and native Ollama tags are retained to protect other consumers."}</p>`,
            operation === "cleanup"
              ? "Release verified backups"
              : "Roll back action",
            async () => {
              o.plan = await optimizationCall(operation, {
                id: o.plan.id,
                action_id: action.id,
              });
              await refresh();
            },
          );
        }),
    );
  document.querySelectorAll("[data-opt-discard]").forEach(
    (control) =>
      (control.onclick = () =>
        run(async () => {
          o.plan = await optimizationCall("discard_staging", {
            id: o.plan.id,
            action_id: control.dataset.optDiscard,
          });
          notice(
            "Incomplete conversion working files discarded. Originals remain retained.",
          );
        })),
  );
  document.querySelectorAll("[data-opt-log]").forEach(
    (control) =>
      (control.onclick = () =>
        run(async () => {
          const details = await optimizationCall("details", {
            id: o.plan.id,
            action_id: control.dataset.optLog,
          });
          modal(
            `<h2>Execution details</h2><p>Structural reload, target-app inference, and quality review are separate checks.</p><pre class="opt-log">${esc(details.log || "No tool output yet.")}</pre>${details.provenance ? `<h3>Derived variant provenance</h3><pre class="opt-log">${esc(JSON.stringify(details.provenance, null, 2))}</pre>` : ""}`,
            null,
            null,
          );
        })),
  );
  if (o.running)
    document
      .querySelectorAll(
        "#content input, #content select, #content button:not(#opt-stop)",
      )
      .forEach((input) => (input.disabled = true));
}
