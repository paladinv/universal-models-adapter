/* Unsloth archive controls. File operations run in the Rust core. */
let unslothTimer = null;
let unslothPolling = false;
const unslothCall = (action, fields = {}) =>
  invoke("unsloth_command", {
    library: state.library,
    request: { action, ...fields },
  });

function unsloth() {
  if (!state.library)
    return empty(
      "Choose a central library",
      "Snapshots are stored separately from shared model files.",
      button("choose-library", "Choose folder", "primary"),
    );
  const data = state.unsloth;
  return `<article class="panel"><div class="panel-header"><h2>Unsloth Desktop and Studio</h2><div class="actions">${button("unsloth-add", "Add workspace", "primary")}${button("unsloth-refresh", "Refresh")}${button("unsloth-guide", "Setup guide")}</div></div>
    <p>Add the workspace containing your run folders, checkpoints, adapters, or exports. Activity stays unknown until a completed save is verified.</p>
    <p>Automatic capture runs while UMA is open. It requires the optional helper at a completed-save boundary. Without it, complete Stop and Save in Unsloth and use Capture saved artifact.</p>
    <p>Retention keeps the latest three snapshots per run plus pinned snapshots. Only older unpinned UMA archives are removed after a verified replacement. Training originals stay unchanged.</p>
    ${data?.warnings?.length ? `<div class="warning">${data.warnings.map(esc).join("<br>")}</div>` : ""}
    ${
      (data?.sources || [])
        .map(
          (
            source,
          ) => `<div class="row"><div class="grow"><strong>${esc(source.root)}</strong><small>${source.automatic ? "Automatic capture enabled · helper required" : "Automatic capture off"}${source.pending ? " · waiting for the next completed save" : ""}</small>${source.last_error ? `<small class="warning">${esc(source.last_error)}</small>` : ""}</div><div class="actions">
      <button class="secondary" data-unsloth-inspect="${esc(source.id)}">Inspect artifacts</button>
      <button class="secondary" data-unsloth-manual="${esc(source.id)}">Capture saved artifact</button>
      <button class="secondary" data-unsloth-source="${esc(source.id)}" data-operation="${source.pending ? "cancel_capture" : "capture_next"}">${source.pending ? "Cancel pending capture" : "Capture next save"}</button>
      <button class="secondary" data-unsloth-source="${esc(source.id)}" data-operation="${source.automatic ? "automatic_off" : "automatic_on"}">${source.automatic ? "Turn automatic off" : "Turn automatic on"}</button>
      <button class="secondary" data-unsloth-source="${esc(source.id)}" data-operation="remove">Remove workspace</button>
    </div></div>`,
        )
        .join("") ||
      (data
        ? empty(
            "No workspaces added",
            "Add a local folder. For WSL, select the workspace through its Windows-accessible path; run the helper inside WSL.",
          )
        : "<p>Loading workspaces…</p>")
    }
    </article>
    ${state.unslothArtifacts.length ? `<article class="panel"><h2>Workspace artifacts</h2>${state.unslothArtifacts.map((artifact) => `<div class="row"><div class="grow"><strong>${esc(artifact.kind.replaceAll("_", " "))}</strong><small class="path">${esc(artifact.path)}</small><small>Base model: ${esc(artifact.base_model || "Unresolved")}${artifact.step == null ? "" : ` · Step ${esc(artifact.step)}`}</small>${artifact.issues.map((issue) => `<small>${esc(issue)}</small>`).join("")}</div></div>`).join("")}</article>` : ""}
    <article class="panel"><h2>Independent archives</h2><p>All checkpoint files, including optimizer and hidden files, are preserved. Base-model references are recorded; a matching name alone does not verify the exact base revision. Verify dependencies before resuming.</p>
      ${
        (data?.snapshots || [])
          .map(
            (
              snapshot,
            ) => `<div class="row"><div class="grow"><strong>${esc(snapshot.capture.run_id)} · ${esc(snapshot.capture.kind.replaceAll("_", " "))}</strong><small>${new Date(snapshot.created_ms).toLocaleString()} · Step ${esc(snapshot.capture.step)} · ${size(snapshot.capture.files.reduce((sum, file) => sum + file.bytes, 0))}${snapshot.pinned ? " · Pinned" : ""}</small><small>${esc(snapshot.capture.base_model?.reference)} · ${esc(snapshot.capture.base_model?.revision || "Exact base revision unresolved")}</small><small>${snapshot.resume_test ? `User recorded resume to step ${esc(snapshot.resume_test.advanced_step)} using ${esc(snapshot.resume_test.runtime)}` : snapshot.capture.kind === "training_checkpoint" ? "Resume has not been tested" : "Inference artifact; no training resume state"}</small><small>${snapshot.boundary === "cooperative_helper" ? "Captured at a cooperative save boundary" : "Captured after user-confirmed completed save"}</small></div><div class="actions">
        <button class="secondary" data-unsloth-pin="${esc(snapshot.id)}">${snapshot.pinned ? "Unpin" : "Pin"}</button>
        <button class="secondary" data-unsloth-verify="${esc(snapshot.id)}">Verify archive</button>
        <button class="secondary" data-unsloth-restore="${esc(snapshot.id)}">Restore working copy</button>
        ${snapshot.capture.kind === "training_checkpoint" && snapshot.restored_to.length ? `<button class="secondary" data-unsloth-test="${esc(snapshot.id)}">Record resume test</button>` : ""}
      </div></div>`,
          )
          .join("") ||
        empty(
          "No snapshots yet",
          "Capture a completed save or archive an adapter/export after saving finishes.",
        )
      }
    </article>`;
}

async function refreshUnsloth() {
  if (!state.library) return;
  const library = state.library;
  try {
    const data = await unslothCall("view");
    if (state.library !== library) return;
    state.unsloth = data;
    if (state.page === "unsloth" && !$("#dialog").open) render();
  } catch (error) {
    notice(String(error), true);
  }
  scheduleUnslothPolling();
}
function scheduleUnslothPolling() {
  if (unslothTimer || !state.library) return;
  unslothTimer = setTimeout(async () => {
    unslothTimer = null;
    if (!state.library) return;
    if (!state.busy && !unslothPolling) {
      const library = state.library;
      unslothPolling = true;
      try {
        const data = await unslothCall("poll");
        if (state.library === library) {
          state.unsloth = data;
          if (state.page === "unsloth" && !$("#dialog").open) render();
        }
      } catch (error) {
        // Keep failures visible. A failed poll never counts as a completed save.
        if (state.page === "unsloth")
          notice(`Checkpoint capture: ${String(error)}`, true);
      } finally {
        unslothPolling = false;
      }
    }
    scheduleUnslothPolling();
  }, 5000);
}
function unslothGuide() {
  modal(
    `<h2>Use library models in Unsloth</h2><ol><li>Open Unsloth Desktop or Studio on this computer.</li><li>In the model picker, open <strong>On Device → Custom folders</strong>.</li><li>Add the models subfolder containing your shared inference files, then select a compatible model and run a short prompt.</li></ol><p class="path">${esc(state.library ? `${state.library.replace(/[\\/]$/, "")}/models` : "Choose a central library in UMA first")}</p><p>For Windows Studio in WSL, use the Linux path visible inside that distribution, such as /mnt/c/… for a Windows drive. A Windows path and a WSL path are different names; UMA does not assume a mapping or move training runs between filesystems.</p><h3>Checkpoint capture</h3><p>Register the workspace that contains the checkpoint folders. Enable automatic capture or choose Capture next save before the next save occurs.</p><p>Start with Capture next save, restore that archive, advance training, and record the resume test before enabling automatic capture. Automatic capture is gated to the tested run, runtime versions, and base model.<br><br>The optional Python helper can be added to a training script you control. It waits after a completed single-process Transformers save while UMA copies and verifies the files. It does not patch Desktop or Studio. If your Studio installation cannot install a callback, or uses an unverified backend, use Stop and Save and then Capture saved artifact.</p><p>Use a separate output folder when training; keep shared inference files outside training output trees. A checkpoint archive is not a recreated Unsloth run. Preserve the run configuration and provenance, restore an independent working copy, resolve the exact base model, then test training resume. UMA does not edit Unsloth’s private database.</p>${button("unsloth-export-helper", "Save optional Python helper")}`,
    null,
    null,
  );
  $("#unsloth-export-helper").onclick = () =>
    run(async () => {
      if (!state.library) throw new Error("Choose a central library first.");
      const destination = await pick(
        "Choose a folder for the optional Unsloth helper",
      );
      if (!destination) return;
      const path = await unslothCall("export_helper", { destination });
      $("#dialog").close();
      notice(
        `Helper saved to ${path}. Its module documentation contains the trainer callback setup. Use guided saves until your runtime integration has been tested.`,
      );
    });
}
function unslothManual(source) {
  modal(
    `<h2>Capture a completed save</h2><p>Finish Stop and Save in Unsloth first, or wait for an adapter/export save to finish. Keep the artifact unchanged until capture completes.</p><div class="fields"><label>Checkpoint or export folder relative to the workspace<input id="unsloth-relative" placeholder="outputs/my-run/checkpoint-100"></label><label>Original run ID<input id="unsloth-run"></label><label>Base model reference<input id="unsloth-base" placeholder="owner/model or original local model path"></label><label>Exact base revision, if known<input id="unsloth-revision"></label><label>Original runtime and version<input id="unsloth-runtime" placeholder="Unsloth version, Transformers or MLX version"></label><label>Exported run configuration and provenance (JSON object)<textarea id="unsloth-context" rows="5" placeholder='{"training_config": {...}, "original_run": {...}}'></textarea></label><label class="check-row"><input type="checkbox" id="unsloth-confirm"><span>Saving has completed and no process will write or rotate these files during capture.</span></label></div>`,
    "Capture independent archive",
    async () => {
      const confirmed = $("#unsloth-confirm").checked;
      const run_id = $("#unsloth-run").value.trim();
      const runtime = $("#unsloth-runtime").value.trim();
      if (!confirmed || !runtime || !run_id)
        throw new Error(
          "Confirm the completed save and provide the original run ID and runtime.",
        );
      const run_context = JSON.parse($("#unsloth-context").value);
      await unslothCall("capture_saved", {
        source_id: source.id,
        relative: $("#unsloth-relative").value.trim(),
        confirmed,
        context: {
          run_id,
          runtime: { description: runtime },
          base_model: {
            reference: $("#unsloth-base").value.trim(),
            revision: $("#unsloth-revision").value.trim() || null,
          },
          run_context,
        },
      });
      notice(
        "Archive captured and checksum-verified. Training resume still needs a restore test.",
      );
      await refreshUnsloth();
    },
  );
}
function wireUnsloth() {
  const bind = (selector, action) =>
    document.querySelectorAll(selector).forEach((control) => {
      control.onclick = () => run(() => action(control));
    });
  bind("[data-unsloth-open]", () => navigate("unsloth"));
  bind("[data-unsloth-guide], #unsloth-guide", unslothGuide);
  bind("#unsloth-refresh", refreshUnsloth);
  bind("#unsloth-add", async () => {
    const path = await pick(
      "Choose the Unsloth workspace containing runs, checkpoints, or exports",
    );
    if (!path) return;
    await unslothCall("configure", { path, automatic: false });
    await refreshUnsloth();
  });
  bind("[data-unsloth-source]", async (control) => {
    await unslothCall("source", {
      id: control.dataset.unslothSource,
      operation: control.dataset.operation,
    });
    await refreshUnsloth();
  });
  bind("[data-unsloth-inspect]", async (control) => {
    const source = state.unsloth.sources.find(
      (entry) => entry.id === control.dataset.unslothInspect,
    );
    state.unslothArtifacts = await unslothCall("inspect", {
      path: source.root,
    });
    state.unslothInspectRoot = source.root;
    notice(
      `Found ${state.unslothArtifacts.length} training artifact folders. Activity is not inferred from timestamps.`,
    );
  });
  bind("[data-unsloth-manual]", (control) =>
    unslothManual(
      state.unsloth.sources.find(
        (entry) => entry.id === control.dataset.unslothManual,
      ),
    ),
  );
  bind("[data-unsloth-pin]", async (control) => {
    const snapshot = state.unsloth.snapshots.find(
      (entry) => entry.id === control.dataset.unslothPin,
    );
    await unslothCall("pin", { id: snapshot.id, pinned: !snapshot.pinned });
    await refreshUnsloth();
  });
  bind("[data-unsloth-verify]", async (control) => {
    await unslothCall("verify", { id: control.dataset.unslothVerify });
    notice(
      "Archive checksums verified. This check does not run training or validate runtime compatibility.",
    );
  });
  bind("[data-unsloth-restore]", async (control) => {
    const destination = await pick(
      "Choose an empty independent restore folder outside the library and training workspace",
    );
    if (!destination) return;
    const path = await unslothCall("restore", {
      id: control.dataset.unslothRestore,
      destination,
    });
    notice(
      `Independent working copy restored to ${path}. Read RESTORE.md, resolve dependencies, and test training resume.`,
    );
    await refreshUnsloth();
  });
  bind("[data-unsloth-test]", (control) => {
    const snapshot = state.unsloth.snapshots.find(
      (entry) => entry.id === control.dataset.unslothTest,
    );
    modal(
      `<h2>Record an observed resume test</h2><p>Resume the restored working copy in the compatible runtime and advance beyond step ${esc(snapshot.capture.step)}. This records your observation for this archive; it does not certify other versions.</p><div class="fields"><label>Training step reached<input id="unsloth-step" type="number" min="${snapshot.capture.step + 1}"></label><label>Runtime and version tested<input id="unsloth-test-runtime"></label><label>Observed result<textarea id="unsloth-test-notes" rows="3"></textarea></label></div>`,
      "Record result",
      async () => {
        const advanced_step = Number($("#unsloth-step").value);
        if (!Number.isSafeInteger(advanced_step))
          throw new Error("Enter a valid training step.");
        await unslothCall("record_resume", {
          id: snapshot.id,
          advanced_step,
          runtime: $("#unsloth-test-runtime").value.trim(),
          notes: $("#unsloth-test-notes").value.trim(),
        });
        await refreshUnsloth();
      },
    );
  });
}
