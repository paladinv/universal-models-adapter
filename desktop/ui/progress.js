/* Every foreground operation gets a bar; percentages require measured totals. */
const operationProgress = new Map();
let operationSequence = 0;
const operationNames = {
  media_generate: "Generating media",
  media_derive: "Creating media variant",
  media_setup_runtime: "Installing isolated media tools",
  media_export: "Exporting verified setup",
  media_search: "Finding media models",
  media_share_preview: "Preparing media sharing",
  scan_models: "Scanning model folders",
  scan_duplicates: "Finding duplicate models",
  record_verification: "Verifying migration files",
  hf_selection: "Checking selected model",
  preview_migration: "Preparing migration preview",
  execute_job: "Updating model files",
  preview_attachment: "Preparing app sharing",
  attachment_action: "Updating app sharing",
  check_health: "Checking model integrity",
  repair_reference: "Repairing model reference",
  run_benchmark: "Running inference benchmark",
  playground_generate: "Generating a response",
  hf_download: "Downloading model",
  hf_retry_download: "Retrying model download",
  hf_list: "Reading repository files",
  hf_search: "Finding models",
  hf_compare: "Comparing models",
  detect_hardware: "Checking device capabilities",
  model_memory_preview: "Estimating model memory",
  start_companion: "Starting companion",
  companion_control: "Updating companion",
  approve_remote: "Processing companion request",
};
const optimizationOperationNames = {
  discover: "Checking installed apps",
  scan: "Scanning and planning cross-app sharing",
  edit: "Saving and recalculating the plan",
  execute: "Executing selected model actions",
  verify: "Verifying model files and inference checks",
  cleanup: "Releasing recovery backups",
  rollback: "Restoring model references",
  discard_staging: "Removing incomplete working files",
};
function progressBar(label, data = {}, extra = "") {
  const measured =
    Number.isFinite(data.total) &&
    data.total > 0 &&
    Number.isFinite(data.completed);
  const completed = measured
    ? Math.max(0, Math.min(data.completed, data.total))
    : null;
  const amount = measured
    ? data.unit === "bytes"
      ? `${size(completed)} / ${size(data.total)}`
      : `${completed} / ${data.total} ${data.unit || ""}`
    : "";
  return `<div class="operation-progress ${extra}"><div class="row"><span>${esc(label)}</span>${amount ? `<small>${esc(amount)} · ${Math.floor((completed / data.total) * 100)}%</small>` : ""}</div><progress aria-label="${esc(label)}" ${measured ? `max="${data.total}" value="${completed}"` : ""}></progress></div>`;
}
function renderOperationProgress() {
  const node = document.querySelector("#action-progress");
  if (!node) return;
  node.hidden = operationProgress.size === 0;
  node.innerHTML = [...operationProgress.values()]
    .map((op) => progressBar(op.progress?.label || op.label, op.progress || {}))
    .join("");
  if (typeof updateOptimizationProgress === "function")
    updateOptimizationProgress();
}
const progressReady = Promise.resolve(
  window.__TAURI__?.event?.listen("uma-progress", ({ payload }) => {
    const op = operationProgress.get(payload.token);
    if (!op) return; // Ignore completed operations and delayed events from another window.
    op.progress = payload.progress;
    if (payload.progress.action_id && typeof optimizationState !== "undefined")
      optimizationState.actionProgress[payload.progress.action_id] =
        payload.progress;
    renderOperationProgress();
  }),
).catch(() => {});
async function invokeWithProgress(command, args = {}) {
  const label =
    command === "optimization_command"
      ? optimizationOperationNames[args.request?.action]
      : command === "unsloth_command" &&
          !["discover", "list", "view", "history", "get"].includes(
            args.request?.action,
          )
        ? "Updating Unsloth checkpoints"
        : operationNames[command];
  const token = label ? `uma-${Date.now()}-${++operationSequence}` : null;
  if (token) {
    operationProgress.set(token, {
      label,
      actionId: args.request?.action_id,
      progress: null,
    });
    renderOperationProgress();
  }
  try {
    await progressReady;
    const core = window.__TAURI__?.core;
    if (!core)
      throw new Error("Open the packaged desktop app to access files.");
    return await core.invoke(
      command,
      token ? { ...args, progressId: token } : args,
    );
  } finally {
    if (token) {
      operationProgress.delete(token);
      renderOperationProgress();
    }
  }
}
