/* Media library, complete setups, native sharing, and local generation. */
const mediaState = {
  data: null,
  profiles: [],
  running: false,
  filter: "",
  setup: "",
  error: "",
  result: null,
  estimate: null,
  search: [],
  request: null,
};
const mediaWorkspaces = {};
const isMediaPage = (page) => ["media", "video", "audio"].includes(page);
const mediaMode = (page = state.page) =>
  ({ media: "image", video: "video", audio: "audio" })[page] ||
  mediaState.workspace ||
  "image";
const mediaMatches = (asset, mode = mediaMode()) =>
  !!asset.media &&
  (asset.media.modality === mode ||
    (mode === "audio" && asset.media.modality === "speech") ||
    asset.media.modality === "unknown");
const mediaSetups = () =>
  (mediaState.data?.setups || []).filter(
    (s) => s.setup.modality === mediaMode(),
  );
function switchMediaWorkspace(page) {
  const next = mediaMode(page),
    previous = mediaState.workspace || "image";
  if (next === previous) return true;
  if (mediaState.running) {
    notice(
      "Finish or cancel the current media action before switching media workspaces.",
      true,
    );
    return false;
  }
  mediaWorkspaces[previous] = Object.fromEntries(
    ["filter", "setup", "error", "result", "estimate", "search", "request"].map(
      (key) => [key, mediaState[key]],
    ),
  );
  Object.assign(
    mediaState,
    {
      filter: "",
      setup: "",
      error: "",
      result: null,
      estimate: null,
      search: [],
      request: null,
    },
    mediaWorkspaces[next] || {},
  );
  mediaState.workspace = next;
  return true;
}
function modelUses(model) {
  const weights = (m) =>
    new Set(
      m.files
        .filter(
          (f) =>
            /\.(safetensors|gguf|bin|pt|pth|ckpt|onnx)$/i.test(f.path) ||
            (m.format === "gguf" &&
              f.path.split(/[\\/]/).pop().startsWith("sha256-")),
        )
        .map((f) => f.hash),
    );
  const hashes = weights(model);
  return (state.catalog.model_uses || []).filter(
    (use) =>
      use.asset_id === model.id ||
      state.catalog.models.some(
        (m) =>
          m.id === use.asset_id &&
          [...weights(m)].some((hash) => hashes.has(hash)),
      ),
  );
}
const isSharedEncoder = (m) =>
  m.media?.role === "text_encoder" ||
  modelUses(m).some((u) => u.role === "text_encoder");
const isLanguageAsset = (m) => !m.media || isSharedEncoder(m);
function modelUseMarkup(model) {
  const uses = modelUses(model);
  const names = [...new Set(uses.map((u) => u.setup_name))];
  return `${isSharedEncoder(model) ? "<small>Shared text encoder</small>" : ""}${names.length ? `<details><summary>Used by ${names.length} media setup${names.length === 1 ? "" : "s"}</summary>${uses.map((u) => `<small>${esc(u.setup_name)} · ${esc(u.modality)} · ${esc(u.role)} · ${u.validated ? "Generation validated" : "Generation check required before backup cleanup"} <button class="secondary" data-encoder-setup="${esc(u.setup_id)}" data-encoder-modality="${esc(u.modality)}">Open setup</button></small>`).join("")}</details>` : ""}`;
}
const mediaRoles = [
  "weights",
  "pipeline",
  "vae",
  "lora",
  "text_encoder",
  "controlnet",
  "conditioning",
  "embedding",
  "upscaler",
  "audio_codec",
  "vocoder",
  "feature_encoder",
];
async function refreshMedia() {
  try {
    mediaState.profiles = await invoke("media_profiles");
    mediaState.data = state.library
      ? await invoke("media_overview", { library: state.library })
      : null;
    mediaState.error = "";
  } catch (e) {
    mediaState.error = String(e);
  }
  if (isMediaPage(state.page)) render();
}
function mediaAssets() {
  return state.catalog.models.filter((m) => m.media);
}
function selectedMediaSetup() {
  const setups = mediaSetups();
  return setups.find((s) => s.setup.id === mediaState.setup) || setups[0];
}
function media() {
  const mode = mediaMode();
  const label = { image: "Image", video: "Video", audio: "Audio" }[mode];
  const assets = mediaAssets().filter(
    (m) =>
      mediaMatches(m) &&
      `${m.name} ${m.media.modality} ${m.media.role} ${m.media.family || ""}`
        .toLowerCase()
        .includes(mediaState.filter.toLowerCase()),
  );
  const setups = mediaSetups(),
    selected = selectedMediaSetup();
  return `${mediaState.error ? `<p class="warning" role="alert">${esc(mediaState.error)}</p>` : ""}
  <article class="panel"><div class="panel-header"><h2>${label} assets</h2><div class="actions">${button("media-download", "Download components")}${button("media-new-setup", "Create setup", "primary")}</div></div>
  <p>Scan folders to find ${label.toLowerCase()} assets, then preview centralization below. Shared components remain available when building a setup.</p><div class="actions">${button("media-optimize", "Optimize media")}</div><details class="spaced-stack"><summary>Discovered ${label.toLowerCase()} assets</summary>${modelRows(state.scan, true, mediaMatches)}</details>
  <label>Filter by name, modality, role, or family<input id="media-filter" value="${esc(mediaState.filter)}"></label>
  ${!state.library ? empty("Choose a library", "Choose your central model folder in Settings.") : assets.length ? `<div class="table-scroll"><table class="data-table"><thead><tr><th>Asset</th><th>Kind</th><th>Family</th><th>Storage</th><th>Action</th></tr></thead><tbody>${assets.map((m) => `<tr><td>${esc(m.name)}<br><small>${esc(m.format)}</small></td><td>${esc(m.media.modality)} / ${esc(m.media.role)}</td><td>${esc(m.media.family || "Unknown")}<br><small>Confirm compatibility</small></td><td>${size(m.bytes)}</td><td><button class="secondary" data-media-share="${esc(m.id)}">Share with app</button><button class="secondary" data-media-identity="${esc(m.id)}">Edit identity</button></td></tr>`).join("")}</tbody></table></div>` : empty("No central media assets", "Scan, download, or centralize model weights, VAEs, LoRAs, and other components.")}</article>
  <details class="panel"><summary>Shared text encoders</summary><p>These weights are managed in LLM models and reused by compatible media setups. Sharing preserves the checkpoint, tokenizer and configuration; different precisions remain separate.</p>${
    state.catalog.models
      .filter(
        (m) =>
          isSharedEncoder(m) &&
          (m.media?.role === "text_encoder" ||
            modelUses(m).some((u) => u.modality === mode)),
      )
      .map(
        (m) =>
          `<div class="row"><div class="grow"><strong>${esc(m.name)}</strong>${modelUseMarkup(m)}</div><button class="secondary" data-share-encoder="${esc(m.id)}">Share encoder with media app</button></div>`,
      )
      .join("") ||
    "<p>Link an existing language model as a text encoder when creating a compatible setup.</p>"
  }</details>
  <article class="panel"><div class="panel-header"><h2>${label} app references</h2></div>${
    (state.catalog.attachments || [])
      .filter(
        (a) =>
          a.state !== "detached" &&
          (assets.some((m) => m.id === a.model_id) ||
            state.catalog.models.some(
              (m) =>
                m.id === a.model_id &&
                modelUses(m).some(
                  (u) => u.role === "text_encoder" && u.modality === mode,
                ),
            )),
      )
      .map(
        (a) =>
          `<div class="row"><div class="grow"><strong>${esc(a.model_name)}</strong><small class="path">${esc(a.root)} · ${esc(a.state)}</small></div><div class="actions"><button class="secondary" data-ref="${esc(a.id)}" data-ref-action="attach">Repair / resume</button><button class="danger" data-ref="${esc(a.id)}" data-ref-action="detach">Detach</button></div></div>`,
      )
      .join("") || "<p>No app references for this workspace.</p>"
  }</article>
  <article class="panel"><div class="panel-header"><h2>Complete model setups</h2></div>
  ${
    setups.length
      ? `<label>Setup<select id="media-setup">${setups.map(({ setup: s, check }) => `<option value="${esc(s.id)}" ${s.id === selected?.setup.id ? "selected" : ""}>${esc(s.name)} · ${esc(s.modality)} · ${check.ready ? "Ready for runtime validation" : "Needs attention"}</option>`).join("")}</select></label>
  <p>${esc(selected.setup.family)} · ${selected.setup.components.length} components · ${size(selected.check.unique_bytes)} unique payload</p>${[...selected.check.issues, ...selected.check.unknown].map((x) => `<p class="warning">${esc(x)}</p>`).join("")}<div class="actions">${button("media-edit-setup", "Edit components")}${button("media-guided", "Record app validation")}${button("media-export", "Export complete setup")}${button("media-derive", "Create optimized variant")}</div>`
      : empty(
          "No setups yet",
          "Create a setup from central model weights and their required components.",
        )
  }</article>
  <article class="panel"><div class="panel-header"><h2>${label} playground and benchmarks</h2>${button("media-runtime-setup", "Set up isolated runtime")}</div>
  <p>Diffusers uses an installed Python environment and a complete local pipeline. ComfyUI accepts an API workflow; its node values define the actual prompt and parameters. Other apps also offer guided validation below.</p>
  <form id="media-generation"><div class="fields">
  <label>Runtime<select id="media-runtime"><option value="diffusers">Diffusers (installed Python)</option><option value="comfyui">ComfyUI API</option>${mode === "image" ? '<option value="a1111">A1111 / Forge / SD.Next image API</option>' : ""}</select></label>
  <label>Acceleration<select id="media-device"><option value="auto">Automatic</option><option value="cpu">CPU</option><option value="cuda">NVIDIA CUDA</option><option value="mps">Apple MPS</option></select></label><label>Python executable<input id="media-python" placeholder="/path/to/environment/bin/python"></label><label>Local endpoint<input id="media-endpoint" value="http://127.0.0.1:8188"></label>
  <label class="media-wide">Prompt<textarea id="media-prompt" rows="3" required></textarea></label><label>Negative prompt<input id="media-negative"></label>
  ${mode !== "audio" ? `<label>Width<input id="media-width" type="number" value="512" min="64" max="4096" step="8"></label><label>Height<input id="media-height" type="number" value="512" min="64" max="4096" step="8"></label>` : ""}
  ${mode === "video" ? `<label>Video frames<input id="media-frames" type="number" value="17" min="1" max="1024"></label>` : ""}${mode === "audio" ? `<label>Duration in seconds<input id="media-seconds" type="number" value="4" min="0.1" max="600" step="0.1"></label>` : ""}
  <label>Steps<input id="media-steps" type="number" value="20" min="1" max="200"></label><label>Seed<input id="media-seed" type="number" value="0" min="0"></label>${mode === "image" ? `<label>Image batch<input id="media-batch" type="number" value="1" min="1" max="8"></label>` : ""}
  <label class="media-check"><input id="media-offload" type="checkbox"> CPU offload (supported CUDA pipelines)</label><label class="media-check"><input id="media-tiled" type="checkbox"> Tiled VAE decoding where supported</label>
  <label class="media-wide">ComfyUI API workflow JSON<textarea id="media-workflow" rows="4" placeholder='{"3":{"class_type":"KSampler","inputs":{}}}'></textarea></label>
  </div><p>A1111 cancellation waits for its response because the API only offers global interruption. ComfyUI cancellation removes this queued prompt; active work may finish in ComfyUI. Diffusers cancellation stops its isolated process.</p>
  <div class="actions"><button class="secondary" type="button" id="media-estimate">Estimate memory</button><button class="primary" type="submit" ${!selected?.check.ready || mediaState.running ? "disabled" : ""}>${mediaState.running ? "Generating…" : "Generate and measure"}</button><button class="secondary" type="button" id="media-cancel" ${!mediaState.running ? "disabled" : ""}>Cancel job</button></div></form>
  ${mediaState.estimate ? `<p class="detail">Estimated working memory: ${size(mediaState.estimate.working_bytes_low)}–${size(mediaState.estimate.working_bytes_high)}. ${esc(mediaState.estimate.note)}</p>${mediaState.estimate.hardware ? `<p>Device RAM: ${mediaState.estimate.hardware.ram_bytes ? size(mediaState.estimate.hardware.ram_bytes) : "Unknown"}. ${mediaState.estimate.hardware.gpus.map((g) => `${esc(g.name)}: ${g.unified ? "shared system memory" : g.dedicated_vram_bytes ? size(g.dedicated_vram_bytes) + " VRAM" : "VRAM unknown"}`).join(" · ")}</p>` : ""}` : ""}
  <div id="media-preview"></div></article>
  <article class="panel"><div class="panel-header"><h2>Generation and validation history</h2>${button("media-refresh", "Refresh")}</div>${
    (mediaState.data?.jobs || [])
      .filter((j) => j.setup.modality === mode)
      .map(
        (j) =>
          `<details><summary>${esc(j.setup.name)} · ${esc(j.runtime)} · ${esc(j.state)} · ${(j.elapsed_ms / 1000).toFixed(1)}s</summary><p>${esc(j.error || j.evidence || "")}</p><button class="secondary" data-media-retry="${esc(j.id)}">Reuse setup and parameters</button>${j.runtime.startsWith("derive:") && j.state !== "running" ? `<button class="secondary" data-media-discard="${esc(j.id)}">Discard derivation working copy</button>` : ""}<p>Version: ${esc(j.app_version || j.metrics?.runtime_version || "Unverified")}</p><pre>${esc(JSON.stringify(j.metrics, null, 2))}</pre>${j.outputs.map((p, i) => `<p class="path">${esc(p)} <button class="secondary" data-media-output="${esc(j.id)}" data-output-index="${i}">Preview / play</button></p>`).join("")}</details>`,
      )
      .join("") || "<p>No jobs recorded.</p>"
  }</article>
  <article class="panel"><h2>Local application capabilities</h2><p>Installed version and actual generation evidence are required to verify compatibility. Role-folder sharing preserves filenames. Managed catalogs use their native import steps.</p>
  <div class="table-scroll"><table class="data-table"><thead><tr><th>Application</th><th>Integration</th><th>Generation</th><th>Requirements</th></tr></thead><tbody>${mediaState.profiles.map((p) => `<tr><td>${esc(p.name)}</td><td>${esc(p.integration.replaceAll("_", " "))}</td><td>${p.generation === "guided" ? "Guided" : esc(p.generation) + " connector; verify runtime"}</td><td>${esc(p.note)}</td></tr>`).join("")}</tbody></table></div></article>`;
}
function mediaParameters() {
  const defaults = {
    width: 512,
    height: 512,
    frames: 17,
    seconds: 4,
    batch: 1,
  };
  const number = (id) => Number($("#media-" + id)?.value ?? defaults[id] ?? 0);
  return {
    prompt: $("#media-prompt").value,
    negative_prompt: $("#media-negative").value,
    width: number("width"),
    height: number("height"),
    frames: number("frames"),
    seconds: number("seconds"),
    steps: number("steps"),
    seed: number("seed"),
    device: $("#media-device").value,
    batch: number("batch"),
    offload: $("#media-offload").checked,
    tiled: $("#media-tiled").checked,
  };
}
function mediaFormSnapshot() {
  return Object.fromEntries(
    [
      ...document.querySelectorAll(
        "#media-generation input, #media-generation textarea, #media-generation select",
      ),
    ].map((e) => [e.id, e.type === "checkbox" ? e.checked : e.value]),
  );
}
function restoreMediaForm() {
  for (const [id, value] of Object.entries(mediaState.request || {})) {
    const e = document.getElementById(id);
    if (e) {
      if (e.type === "checkbox") e.checked = value;
      else e.value = value;
    }
  }
}
function mediaSetupDialog(existing) {
  if (!state.library) {
    notice("Choose a central library first.", true);
    return;
  }
  const assets = state.catalog.models.filter(
    (m) =>
      !m.media ||
      mediaMatches(m) ||
      existing?.components.some((c) => c.asset_id === m.id) ||
      ["vae", "text_encoder", "conditioning"].includes(m.media?.role),
  );
  modal(
    `<h2>${existing ? "Edit" : "Create"} model setup</h2><div class="fields"><label>Name<input id="setup-name" value="${esc(existing?.name || "")}"></label><label>Modality<select id="setup-modality">${[mediaMode()].map((m) => `<option ${existing?.modality === m ? "selected" : ""}>${m}</option>`).join("")}</select></label><label>Base family<input id="setup-family" value="${esc(existing?.family || "")}" placeholder="sdxl, flux, wan, stable_audio, tts…"></label></div>
  <p>Choose the weights and required components. Existing LLMs can be linked as text encoders without copying or reclassifying them. Confirm the exact encoder revision, tokenizer/configuration, format and precision expected by this setup.</p>
  ${
    assets
      .map((m, i) => {
        const c = existing?.components.find((c) => c.asset_id === m.id);
        return `<div class="media-component"><label><input type="checkbox" data-setup-asset="${i}" ${c ? "checked" : ""}> ${esc(m.name)}</label><select aria-label="Role for ${esc(m.name)}" id="setup-role-${i}">${(m.media ? mediaRoles : ["text_encoder"]).map((r) => `<option ${r === (c?.role || m.media?.role || "text_encoder") ? "selected" : ""}>${r}</option>`).join("")}</select><label><input type="checkbox" id="setup-optional-${i}" ${c?.optional ? "checked" : ""}> Optional</label><small>${esc(m.media?.family || "Verify encoder compatibility")}</small><div data-encoder-binding="${i}" ${(c?.role || m.media?.role || "text_encoder") === "text_encoder" ? "" : "hidden"}><label>Text encoder compatibility evidence<input id="setup-encoder-evidence-${i}" value="${esc(c?.compatibility_evidence || "")}" placeholder="Exact revision, tokenizer/config, format/precision, working pipeline"></label></div></div>`;
      })
      .join("") || "<p>Centralize or download assets first.</p>"
  }
  <p><label><input id="setup-confirmed" type="checkbox" ${existing?.family_confirmed ? "checked" : ""}> I checked the base family and required components against the model documentation or working app setup.</label></p>`,
    "Save setup",
    async () => {
      const setup = {
        id: existing?.id || "",
        name: $("#setup-name").value,
        modality: $("#setup-modality").value,
        family: $("#setup-family").value.trim(),
        family_confirmed: $("#setup-confirmed").checked,
        components: [
          ...document.querySelectorAll("[data-setup-asset]:checked"),
        ].map((e) => {
          const i = Number(e.dataset.setupAsset);
          return {
            asset_id: assets[i].id,
            role: $("#setup-role-" + i).value,
            optional: $("#setup-optional-" + i).checked,
            compatibility_evidence: $(
              "#setup-encoder-evidence-" + i,
            ).value.trim(),
          };
        }),
      };
      const saved = await invoke("media_save_setup", {
        library: state.library,
        setup,
      });
      mediaState.setup = saved.id;
      await refresh();
      await refreshMedia();
    },
  );
  assets.forEach((_, i) => {
    const select = document.getElementById("setup-role-" + i);
    select.onchange = () => {
      document.querySelector(`[data-encoder-binding="${i}"]`).hidden =
        select.value !== "text_encoder";
    };
  });
}
function shareMedia(asset) {
  modal(
    `<h2>Share ${esc(asset.name)}</h2><label>Application<select id="media-share-app">${mediaState.profiles.map((p) => `<option value="${esc(p.id)}">${esc(p.name)}</option>`).join("")}</select></label><p>For folder sharing, choose the existing role directory in the target app. Managed imports show native steps instead. Compatibility remains unverified until generation succeeds.</p>`,
    "Preview integration",
    async () => {
      const app = $("#media-share-app").value,
        profile = mediaState.profiles.find((p) => p.id === app);
      const destination =
        profile.integration === "role_folders"
          ? await pick(
              "Choose the app's existing " +
                (asset.media?.role || "text_encoder") +
                " model directory",
            )
          : asset.root;
      if (!destination) return;
      const result = await invoke("media_share_preview", {
        library: state.library,
        asset: asset.id,
        app,
        destination,
      });
      modal(
        `<h2>Review ${esc(profile.name)} integration</h2><p>${esc(result.instructions)}</p><p>Suggested folder: ${esc(result.suggested_folder || "Native model import")}</p><p class="path">${esc(destination)}</p>${result.attachment ? `<p>${result.attachment.entries.length} verified references. Existing files are kept; conflicts block sharing. Undo is available under this workspace’s app references.</p>` : `<p class="path">Use central path ${esc(result.path)}</p>`}`,
        result.attachment ? "Create references" : "Close",
        result.attachment
          ? async () => {
              await invoke("attachment_action", {
                library: state.library,
                id: result.attachment.id,
                action: "attach",
              });
              await refresh();
              await refreshMedia();
            }
          : null,
      );
    },
  );
}
function guidedMedia() {
  const setup = selectedMediaSetup()?.setup;
  if (!setup) return;
  modal(
    `<h2>Record actual app generation</h2><p>Generate a short image, video, or audio sample using this setup in the selected app, then record the result.</p><div class="fields"><label>Application<select id="validation-app">${mediaState.profiles.map((p) => `<option value="${esc(p.id)}">${esc(p.name)}</option>`).join("")}</select></label><label>Installed version<input id="validation-version" required></label><label>Generation result and output location<textarea id="validation-evidence" rows="4" required></textarea></label></div>`,
    "Save validation",
    async () => {
      await invoke("media_validate", {
        library: state.library,
        setupId: setup.id,
        app: $("#validation-app").value,
        version: $("#validation-version").value,
        evidence: $("#validation-evidence").value,
      });
      await refreshMedia();
    },
  );
}
async function generateMedia() {
  if (mediaState.running) return;
  const setup = selectedMediaSetup()?.setup;
  if (!setup) return;
  mediaState.request = mediaFormSnapshot();
  const request = {
    setup_id: setup.id,
    runtime: $("#media-runtime").value,
    executable: $("#media-python").value.trim() || null,
    endpoint: $("#media-endpoint").value.trim() || null,
    parameters: mediaParameters(),
    workflow: $("#media-workflow").value.trim()
      ? JSON.parse($("#media-workflow").value)
      : null,
  };
  mediaState.running = true;
  mediaState.error = "";
  render();
  try {
    const result = await invoke("media_generate", {
      library: state.library,
      request,
    });
    if (result.error) mediaState.error = result.error;
  } catch (e) {
    mediaState.error = String(e);
  } finally {
    mediaState.running = false;
    const error = mediaState.error;
    await refreshMedia();
    mediaState.error = error;
    if (isMediaPage(state.page)) render();
  }
}
function mediaDownloadDialog(repo = "") {
  if (!state.library) {
    notice("Choose a library first.", true);
    return;
  }
  modal(
    `<h2>Find media models</h2><div class="fields"><label>Search<input id="media-search-query"></label><label>Type<select id="media-search-type">${(mediaMode() ===
    "audio"
      ? [
          ["audio", "Music / sound"],
          ["speech", "Speech"],
        ]
      : [[mediaMode(), mediaMode() === "video" ? "Video" : "Image"]]
    )
      .map(([value, label]) => `<option value="${value}">${label}</option>`)
      .join(
        "",
      )}</select></label><button type="button" id="media-search-button">Search Hugging Face</button><div id="media-search-results"></div><label>Repository<input id="media-repo" value="${esc(repo)}" placeholder="owner/model"></label><label>Revision<input id="media-revision" value="main"></label><label>Access token (optional)<input type="password" id="media-token" autocomplete="off"></label></div>`,
    "Inspect files",
    async () => {
      const token = $("#media-token").value;
      $("#media-token").value = "";
      const info = await invoke("hf_list", {
        repo: $("#media-repo").value.trim(),
        revision: $("#media-revision").value.trim(),
        token,
      });
      selectMediaFiles(info, token);
    },
  );
  $("#media-search-button").onclick = async () => {
    const area = $("#media-search-results");
    area.textContent = "Searching…";
    try {
      const models = await invoke("media_search", {
        query: $("#media-search-query").value,
        modality: $("#media-search-type").value,
      });
      area.innerHTML = models
        .map(
          (m, i) =>
            `<button type="button" data-media-repo="${i}">${esc(m.id)}</button>`,
        )
        .join("");
      area.querySelectorAll("button").forEach(
        (b) =>
          (b.onclick = () => {
            $("#media-repo").value = models[Number(b.dataset.mediaRepo)].id;
          }),
      );
    } catch (e) {
      area.textContent = String(e);
    }
  };
}
function selectMediaFiles(info, token) {
  const files = info.files.filter(
    (f) =>
      /\.(safetensors|gguf|ckpt|pt|pth|bin|onnx|json|yaml|yml|txt|model|vocab|merges|index|bpe|md)$/i.test(
        f.name,
      ) || /LICENSE/i.test(f.name),
  );
  modal(
    `<h2>Select components and variant</h2><p>${esc(info.repo)} · ${esc(info.license)}</p><p class="path">Pinned revision ${esc(info.revision)}</p><p>Select the desired precision and every required config, encoder, VAE, tokenizer, and shard. For a Diffusers pipeline include model_index.json and its component folders. Alternate precisions remain separate variants.</p><div class="media-file-list">${files.map((f, i) => `<label><input type="checkbox" data-media-file="${i}"> ${esc(f.name)} · ${f.bytes == null ? "Unknown size" : size(f.bytes)}</label>`).join("")}</div>`,
    "Review download",
    async () => {
      const selected = [
        ...document.querySelectorAll("[data-media-file]:checked"),
      ].map((e) => files[Number(e.dataset.mediaFile)]);
      if (!selected.length)
        throw Error("Choose model and component files first");
      const filename = "media:" + JSON.stringify(selected.map((f) => f.name));
      await invoke("hf_selection", { repository: info, filename });
      modal(
        `<h2>Review media download</h2><p>${selected.length} files · at least ${size(selected.reduce((n, f) => n + (f.bytes || 0), 0))}</p><p>License: ${esc(info.license)}</p><p>Selected bytes are not a generation memory estimate. Complete dependencies and runtime support are checked before generation.</p><div class="media-file-list">${selected.map((f) => `<p>${esc(f.name)}</p>`).join("")}</div>`,
        "Download verified files",
        () =>
          startDownload("hf_download", {
            repo: info.repo,
            revision: info.revision,
            filename,
            token,
          }),
      );
    },
  );
}
function wireMedia() {
  if (!isMediaPage(state.page)) return;
  restoreMediaForm();
  $("#media-runtime-setup")?.addEventListener("click", () => {
    modal(
      `<h2>Set up isolated Diffusers tools</h2><p>This creates a virtual environment under your library's tools folder and downloads Diffusers 0.44.0, PyTorch, Transformers, PEFT, and media dependencies. Downloads can require several GB. Existing app environments stay intact; installed versions are recorded.</p><p>Use an existing CUDA environment for a platform-specific GPU build. Model generation remains offline after installation.</p><label>Installed Python 3.10+ executable<input id="media-setup-python"></label>`,
      "Install isolated tools",
      async () => {
        const python = $("#media-setup-python").value.trim();
        mediaState.running = true;
        render();
        try {
          const result = await invoke("media_setup_runtime", {
            library: state.library,
            python,
          });
          mediaState.request = {
            ...(mediaState.request || {}),
            "media-python": result.executable,
          };
          notice(
            "Isolated runtime installed. Versions: " + result.requirements,
          );
        } finally {
          mediaState.running = false;
          render();
        }
      },
    );
  });

  $("#media-generation").oninput = () => {
    mediaState.request = mediaFormSnapshot();
  };
  $("#media-generation").onsubmit = (e) => {
    e.preventDefault();
    generateMedia().catch((e) => notice(String(e), true));
  };
  $("#media-runtime").onchange = () => {
    const runtime = $("#media-runtime").value;
    if (runtime === "a1111")
      $("#media-endpoint").value = "http://127.0.0.1:7860";
    if (runtime === "comfyui")
      $("#media-endpoint").value = "http://127.0.0.1:8188";
    mediaState.request = mediaFormSnapshot();
  };
  $("#media-new-setup").onclick = () => mediaSetupDialog();
  $("#media-edit-setup")?.addEventListener("click", () =>
    mediaSetupDialog(selectedMediaSetup()?.setup),
  );
  $("#media-setup")?.addEventListener("change", (e) => {
    mediaState.setup = e.target.value;
    mediaState.estimate = null;
    render();
  });
  $("#media-filter").oninput = (e) => {
    const position = e.target.selectionStart;
    mediaState.filter = e.target.value;
    render();
    $("#media-filter").focus();
    $("#media-filter").setSelectionRange(position, position);
  };
  $("#media-download").onclick = () => {
    mediaDownloadDialog();
    $("#media-search-type").value = mediaMode();
  };
  $("#media-refresh").onclick = () =>
    run(async () => {
      await refresh();
      await refreshMedia();
    });
  $("#media-guided")?.addEventListener("click", guidedMedia);
  $("#media-export")?.addEventListener("click", () =>
    run(async () => {
      const setup = selectedMediaSetup()?.setup;
      const destination = await pick(
        "Choose a folder for an independent copy of the complete setup",
      );
      if (!destination) return;
      const path = await invoke("media_export", {
        library: state.library,
        setupId: setup.id,
        destination,
      });
      notice("Verified setup exported to " + path);
    }),
  );
  $("#media-derive")?.addEventListener("click", () => {
    const setup = selectedMediaSetup()?.setup;
    modal(
      `<h2>Create independent optimized variant</h2><p>Sources stay intact. Precision conversion requires SafeTensors or a complete Diffusers pipeline; LoRA merging requires a compatible complete pipeline. Outputs must be tested with real generation before relying on them.</p><p>Allow space for source weights, an independent working copy, and derived output. Failed or canceled working files remain in the job folder.</p><label>Recipe<select id="media-recipe"><option value="fp16">FP16 precision variant</option><option value="bf16">BF16 precision variant</option><option value="int8">FLUX transformer INT8 (CUDA + bitsandbytes)</option><option value="nf4">FLUX transformer NF4 (CUDA + bitsandbytes)</option><option value="merge_lora">Merge setup LoRAs into pipeline</option></select></label><label>Python environment<input id="media-recipe-python" placeholder="Python with torch, diffusers, safetensors, and pipeline dependencies"></label>`,
      "Create variant",
      async () => {
        const recipe = $("#media-recipe").value,
          executable = $("#media-recipe-python").value.trim();
        mediaState.running = true;
        render();
        try {
          const result = await invoke("media_derive", {
            library: state.library,
            setupId: setup.id,
            recipe,
            executable,
          });
          if (result.error) throw Error(result.error);
          notice(
            "Derived assets added. Create a setup and verify actual generation before cleanup.",
          );
        } finally {
          mediaState.running = false;
          await refresh();
          await refreshMedia();
        }
      },
    );
  });

  $("#media-estimate").onclick = () =>
    run(async () => {
      const setup = selectedMediaSetup()?.setup;
      if (!setup) throw Error("Create a setup first");
      mediaState.request = mediaFormSnapshot();
      mediaState.estimate = await invoke("media_estimate", {
        library: state.library,
        setup,
        parameters: mediaParameters(),
      });
    });
  $("#media-cancel").onclick = () =>
    invoke("media_cancel").catch((e) => notice(String(e), true));
  document.querySelectorAll("[data-media-identity]").forEach(
    (b) =>
      (b.onclick = () => {
        const model = mediaAssets().find(
            (m) => m.id === b.dataset.mediaIdentity,
          ),
          identity = model.media;
        modal(
          `<h2>Confirm asset identity</h2><p>${esc(model.name)}. Filename hints may be incomplete. This updates catalog metadata and preserves the original files.</p><label>Modality<select id="asset-modality">${["image", "video", "audio", "unknown"].map((m) => `<option ${m === identity.modality ? "selected" : ""}>${m}</option>`).join("")}</select></label><label>Role<select id="asset-role">${mediaRoles.map((r) => `<option ${r === identity.role ? "selected" : ""}>${r}</option>`).join("")}</select></label><label>Base family (blank if unknown)<input id="asset-family" value="${esc(identity.family || "")}"></label><label>Documentation or working setup evidence<textarea id="asset-evidence" rows="3"></textarea></label>`,
          "Save identity",
          async () => {
            await invoke("media_update_asset", {
              library: state.library,
              id: model.id,
              identity: {
                modality: $("#asset-modality").value,
                role: $("#asset-role").value,
                family: $("#asset-family").value || null,
                evidence: [$("#asset-evidence").value],
                confidence: "user_confirmed",
              },
            });
            await refresh();
            await refreshMedia();
          },
        );
      }),
  );
  document
    .querySelectorAll("[data-media-share]")
    .forEach(
      (b) =>
        (b.onclick = () =>
          shareMedia(mediaAssets().find((m) => m.id === b.dataset.mediaShare))),
    );
  document.querySelectorAll("[data-media-discard]").forEach(
    (b) =>
      (b.onclick = () =>
        modal(
          "<h2>Discard derivation working copy?</h2><p>This removes only this job's temporary derived files. Central derived assets, source models, generation outputs, and logs remain available.</p>",
          "Discard working copy",
          async () => {
            await invoke("media_discard_work", {
              library: state.library,
              id: b.dataset.mediaDiscard,
            });
            notice("Derivation working copy discarded.");
          },
        )),
  );
  document.querySelectorAll("[data-media-retry]").forEach(
    (b) =>
      (b.onclick = () => {
        const job = mediaState.data.jobs.find(
          (j) => j.id === b.dataset.mediaRetry,
        );
        const entry = mediaState.data.setups.find(
          (s) => s.setup.id === job.setup.id,
        );
        if (!entry) {
          notice(
            "This setup was removed; create it again from the recorded components first.",
            true,
          );
          return;
        }
        mediaState.setup = job.setup.id;
        const p = job.parameters;
        mediaState.request = {
          ...(mediaState.request || {}),
          "media-prompt": p.prompt,
          "media-negative": p.negative_prompt,
          "media-width": p.width,
          "media-height": p.height,
          "media-frames": p.frames,
          "media-seconds": p.seconds,
          "media-steps": p.steps,
          "media-seed": p.seed,
          "media-batch": p.batch || 1,
          "media-device": p.device || "auto",
          "media-offload": p.offload,
          "media-tiled": p.tiled,
        };
        if (["diffusers", "comfyui", "a1111"].includes(job.runtime))
          mediaState.request["media-runtime"] = job.runtime;
        render();
        notice(
          "Parameters restored for review. Confirm the current setup, runtime, and workflow before starting a new job.",
        );
        $("#media-generation").scrollIntoView({ behavior: "smooth" });
      }),
  );
  document.querySelectorAll("[data-media-output]").forEach(
    (b) =>
      (b.onclick = () =>
        run(async () => {
          const url = await invoke("media_output", {
            library: state.library,
            job: b.dataset.mediaOutput,
            index: Number(b.dataset.outputIndex),
          });
          const type = url.split(";")[0];
          modal(
            `<h2>Generation output</h2>${type.startsWith("data:image/") ? `<img class="media-preview" src="${esc(url)}" alt="Generated output">` : type.startsWith("data:audio/") ? `<audio controls src="${esc(url)}"></audio>` : `<video class="media-preview" controls src="${esc(url)}"></video>`}`,
            "Close",
            null,
          );
        })),
  );
}
