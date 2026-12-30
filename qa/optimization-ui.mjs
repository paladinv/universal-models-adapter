// Controlled IPC UI checks; filesystem recovery is covered by Rust tests.
import assert from "node:assert/strict";
import { mkdir, readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
const { chromium } = await import(
  process.env.PLAYWRIGHT_MODULE
    ? pathToFileURL(process.env.PLAYWRIGHT_MODULE)
    : "playwright"
);
const root = resolve(import.meta.dirname, "..");
const output = resolve(root, ".build/output/playwright");
await mkdir(output, { recursive: true });
const browser = await chromium.launch({
  headless: true,
  executablePath: process.env.CHROMIUM_EXECUTABLE,
});
const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
const errors = [];
page.on("pageerror", (error) => errors.push(error.message));
await page.addInitScript(() => {
  const apps = [
    {
      id: "lmstudio",
      name: "LM Studio",
      installed: false,
      evidence: [],
      folders: [{ path: "/fixture/lmstudio", exists: true }],
    },
    {
      id: "ollama",
      name: "Ollama",
      installed: true,
      evidence: ["Executable: /fixture/bin/ollama"],
      folders: [{ path: "/fixture/ollama", exists: true }],
    },
    {
      id: "unsloth",
      name: "Unsloth",
      installed: false,
      evidence: [],
      folders: [],
    },
    {
      id: "huggingface",
      name: "Hugging Face cache",
      installed: false,
      evidence: [],
      folders: [{ path: "/fixture/hf", exists: true }],
    },
  ];
  const model = {
    id: "weights",
    name: "Qwen3 8B <model>.gguf",
    format: "gguf",
    root: "/fixture/lmstudio/qwen",
    bytes: 6 * 1024 ** 3,
    files: [],
  };
  const settings = {
    destination: "models/qwen3",
    recipe: "gguf_q4_k_m",
    base_key: "",
    base_provenance: "",
  };
  const action = (id, kind, title, selected = false) => ({
    id,
    kind,
    title,
    reason: "Review source, destination and compatibility before execution.",
    model_key: "weights",
    selected,
    state: "pending",
    depends_on: [],
    settings: { ...settings },
    source_action: null,
    target_app: null,
    verified_apps: [],
    retired_files: [],
    cleanup_complete: false,
  });
  const central = action(
    "central",
    "centralize",
    "Consolidate copies: Qwen3 8B",
    true,
  );
  const convert = action(
    "convert",
    "convert",
    "Create optimized variant: Qwen3 8B",
  );
  const setup = action("setup", "setup", "Set up isolated GGUF tools");
  setup.settings.recipe = "gguf";
  setup.model_key = "";
  const uniqueModel = {
    ...model,
    id: "unique",
    name: "Single downloaded model.gguf",
    root: "/fixture/custom/unique",
  };
  const uniqueCentral = {
    ...action("unique-central", "centralize", "Centralize single model"),
    model_key: "unique",
  };
  const uniqueShare = {
    ...action("unique-share", "register", "Use single model in Ollama"),
    model_key: "unique",
    target_app: "ollama",
    depends_on: ["unique-central"],
  };
  const plan = {
    id: "plan-fixture",
    revision: 1,
    created: 1798563996,
    state: "draft",
    library: "/fixture/library",
    apps,
    folders: [],
    models: [
      {
        key: "weights",
        copies: [
          { model, apps: ["LM Studio"], on_library_volume: true },
          {
            model: { ...model, root: "/fixture/ollama/blobs" },
            apps: ["Ollama"],
            on_library_volume: true,
          },
        ],
        central: null,
        floating_point: true,
        architecture: "qwen3",
        multimodal: false,
      },
    ],
    adapters: [],
    actions: [setup, central, convert, uniqueCentral, uniqueShare],
    tools: {
      python: "/fixture/python",
      converter: null,
      quantizer: null,
      ollama: "/fixture/bin/ollama",
    },
    warnings: ["One inaccessible custom folder was skipped."],
    estimates: {
      staging_bytes: 6 * 1024 ** 3,
      recoverable_after_cleanup: 6 * 1024 ** 3,
      available_bytes: 80 * 1024 ** 3,
      derived_bytes_estimate: 0,
      conversion_working_bytes_estimate: 0,
      note: "Already shared backing files count once. Originals remain retained.",
    },
  };
  plan.models.push({
    key: "unique",
    copies: [
      { model: uniqueModel, apps: ["Custom runtime"], on_library_volume: true },
    ],
    central: null,
    floating_point: false,
    architecture: "llama",
    multimodal: false,
  });
  const mediaBundle = {
    ...model,
    id: "media-fixture",
    name: "Image-only optimization fixture",
    media: { modality: "image", role: "weights", family: "sdxl" },
  };
  plan.models.push({
    key: "media",
    copies: [
      { model: mediaBundle, apps: ["ComfyUI"] },
      {
        model: { ...mediaBundle, root: "/fixture/media-copy" },
        apps: ["Custom media"],
      },
    ],
    central: null,
    multimodal: false,
    floating_point: false,
  });
  plan.actions.push({
    ...action("media-central", "centralize", "Consolidate image weights", true),
    model_key: "media",
  });
  window.optimizationRequests = [];
  window.progressListeners = [];
  window.__TAURI__ = {
    event: {
      listen: async (name, handler) => {
        if (name === "uma-progress") window.progressListeners.push(handler);
        return () => {};
      },
    },
    core: {
      invoke: async (command, args = {}) => {
        if (command === "optimization_launch_review")
          return localStorage.getItem("uma.qa.review")
            ? structuredClone(plan)
            : null;
        if (command === "plugin:dialog|open")
          return args.options.title.includes("central")
            ? "/fixture/library"
            : ["/fixture/custom", "/fixture/removed"];
        if (command === "library_catalog")
          return { models: [], jobs: [], attachments: [], backup_bytes: 0 };
        if (command === "detect_engines") return [];
        if (command === "companion_status") return null;
        if (command === "unsloth_command")
          return { sources: [], snapshots: [], warnings: [] };
        if (command !== "optimization_command")
          throw new Error(`Unexpected command: ${command}`);
        const request = args.request;
        window.optimizationRequests.push(structuredClone(request));
        if (request.action === "discover") return { apps, tools: plan.tools };
        if (request.action === "list")
          return [
            {
              id: plan.id,
              state: plan.state,
              revision: plan.revision,
              created: plan.created,
              actions: plan.actions.length,
            },
          ];
        if (request.action === "scan") {
          plan.folders = request.folders;
          window.scanProgressToken = args.progressId;
          return new Promise((resolve) => {
            window.finishScan = () => resolve(structuredClone(plan));
          });
        }
        if (request.action === "get") return structuredClone(plan);
        if (request.action === "edit") {
          assertRevision(request.revision);
          for (const edit of request.edits)
            Object.assign(
              plan.actions.find((a) => a.id === edit.id),
              edit,
            );
          plan.tools = request.tools;
          plan.estimates.derived_bytes_estimate = plan.actions.find(
            (a) => a.id === "convert",
          ).selected
            ? 3 * 1024 ** 3
            : 0;
          plan.revision++;
          return structuredClone(plan);
        }
        if (request.action === "execute") {
          assertRevision(request.revision);
          if (!request.apps_closed) throw new Error("Models must be idle");
          window.executeProgressToken = args.progressId;
          return new Promise((resolve) => {
            window.finishExecution = () => {
              for (const a of plan.actions.filter((a) => a.selected)) {
                a.state = "awaiting_verification";
                a.output = { ...model, root: "/fixture/library/models/qwen3" };
                if (a.kind === "centralize") a.job_id = "job";
              }
              plan.state = "awaiting_verification";
              plan.revision++;
              resolve(structuredClone(plan));
            };
          });
        }
        if (request.action === "verify") {
          const a = plan.actions.find((a) => a.id === request.action_id);
          if (a.kind === "centralize" && request.apps.length !== 2)
            throw new Error("Verify every affected app");
          a.state = "complete";
          a.verified_apps = request.apps;
          plan.revision++;
          return structuredClone(plan);
        }
        if (request.action === "cleanup") {
          const a = plan.actions.find((a) => a.id === request.action_id);
          a.cleanup_complete = true;
          plan.revision++;
          return structuredClone(plan);
        }
        throw new Error(`Unexpected optimization action: ${request.action}`);
        function assertRevision(revision) {
          if (revision !== plan.revision) throw new Error("Stale plan");
        }
      },
    },
  };
});
try {
  await page.goto(pathToFileURL(resolve(root, "desktop/ui/index.html")).href);
  await page
    .getByRole("button", { name: "Optimize LLMs", exact: true })
    .click();
  await page
    .getByText("Installation unconfirmed", { exact: true })
    .first()
    .waitFor();
  await page.getByRole("button", { name: "Choose central library" }).click();
  await page.getByRole("button", { name: "Add custom folder" }).click();
  await page.locator('[data-scan-label="3"]').fill("Custom runtime");
  await page
    .getByRole("button", { name: "Remove /fixture/removed", exact: true })
    .click();
  await page.locator('[data-scan-selected="2"]').uncheck();
  await page.reload();
  await page
    .getByRole("button", { name: "Optimize LLMs", exact: true })
    .click();
  await page.locator('[data-scan-label="3"]').waitFor();
  assert.equal(
    await page.locator('[data-scan-label="3"]').inputValue(),
    "Custom runtime",
  );
  assert.equal(
    await page.locator('[data-scan-selected="2"]').isChecked(),
    false,
  );
  assert.equal(
    await page
      .getByRole("button", { name: "Remove /fixture/removed", exact: true })
      .count(),
    0,
  );
  await page.getByRole("button", { name: "Refresh apps" }).click();
  assert.equal(await page.locator("[data-scan-label]").count(), 4);
  await page.locator('[data-scan-selected="2"]').check();
  await page.locator("#scan-button").click();
  await page
    .getByRole("heading", { name: "Choose folders to scan", exact: true })
    .waitFor();
  assert.equal(
    await page.locator('#dialog [data-scan-label="3"]').inputValue(),
    "Custom runtime",
  );
  await page.locator("#cancel-dialog").click();
  await page.getByRole("button", { name: "Scan and suggest plan" }).click();
  await page
    .getByRole("progressbar", {
      name: "Scanning and planning cross-app sharing",
      exact: true,
    })
    .waitFor();
  await page.evaluate(() =>
    window.progressListeners.forEach((handler) =>
      handler({
        payload: {
          token: window.scanProgressToken,
          progress: {
            phase: "hashing",
            label: "Checking a model file",
            completed: 512,
            total: 1024,
            unit: "bytes",
          },
        },
      }),
    ),
  );
  assert.equal(
    await page
      .getByRole("progressbar", { name: "Checking a model file", exact: true })
      .getAttribute("value"),
    "512",
  );
  await page.evaluate(() => window.finishScan());
  await page
    .getByRole("heading", { name: "Your suggested action plan" })
    .waitFor();
  assert.equal(await page.locator("script script").count(), 0);
  assert.equal(
    await page.evaluate(async () => {
      try {
        await invokeWithProgress("repair_reference");
      } catch {}
      return operationProgress.size;
    }),
    0,
  );
  await page.evaluate(() =>
    window.progressListeners.forEach((handler) =>
      handler({
        payload: {
          token: window.scanProgressToken,
          progress: {
            label: "Late progress must be ignored",
            completed: 1,
            total: 1,
          },
        },
      }),
    ),
  );
  assert.equal(
    await page
      .getByRole("progressbar", {
        name: "Late progress must be ignored",
        exact: true,
      })
      .count(),
    0,
  );
  // Workspace separation also guards execution of a mixed saved selection.
  assert.equal(await page.locator('[data-opt-model="media"]').count(), 0);
  assert.equal(
    await page.evaluate(
      () =>
        optimizationState.plan.actions.find((a) => a.id === "media-central")
          .selected,
    ),
    false,
  );
  await page
    .getByRole("button", { name: "Optimize media", exact: true })
    .click();
  assert.equal(await page.locator('[data-opt-model="weights"]').count(), 0);
  assert.equal(await page.locator('[data-opt-model="media"]').count(), 1);
  assert.equal(await page.locator("[data-opt-tool]").count(), 0);
  assert.equal(await page.locator("#opt-sharing-details").count(), 0);
  await page
    .getByText("Choose a different batch · 1 available", { exact: true })
    .click();
  await page
    .getByRole("button", { name: "Choose batch 1", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Optimize LLMs", exact: true })
    .click();
  await page
    .getByRole("button", {
      name: "Use only language-model actions",
      exact: true,
    })
    .waitFor();
  await page
    .getByRole("button", { name: "Review and execute", exact: true })
    .click();
  await page
    .getByRole("status")
    .filter({
      hasText: "This selection includes actions from the other workspace",
    })
    .waitFor();
  assert.equal(
    await page.evaluate(
      () =>
        window.optimizationRequests.filter((r) => r.action === "execute")
          .length,
    ),
    0,
  );
  await page
    .getByRole("button", {
      name: "Use only language-model actions",
      exact: true,
    })
    .click();
  await page.screenshot({
    path: resolve(output, "optimization-concise-review.png"),
    fullPage: true,
  });
  await page
    .getByText("Choose a different batch · 1 available", { exact: true })
    .click();
  await page
    .getByRole("button", { name: "Choose batch 1", exact: true })
    .click();
  assert.equal(
    await page
      .locator('[data-opt-action="unique-share"] [data-opt-select]')
      .isChecked(),
    false,
  );
  // The default review focuses on the current batch; repeated controls are hidden.
  assert.equal(
    await page.locator("#opt-model-details").getAttribute("open"),
    null,
  );
  assert.equal(
    await page.locator("#opt-sharing-details").getAttribute("open"),
    null,
  );
  assert.ok(
    (await page.locator(".opt-review").innerText()).includes(
      "New Ollama copies",
    ),
  );
  await page.locator("#opt-sharing-details > summary").click();
  await page.locator("#opt-model-details > summary").click();
  for (const key of ["weights", "unique"])
    await page.locator(`[data-opt-model="${key}"] > summary`).click();
  await page
    .getByRole("table", { name: "Model sharing opportunities" })
    .waitFor();
  await page
    .getByRole("button", { name: "Suggest reference sharing", exact: true })
    .click();
  assert.equal(
    await page
      .getByRole("checkbox", {
        name: "Use Single downloaded model.gguf in Ollama",
        exact: true,
      })
      .isChecked(),
    false,
  );
  await page
    .getByRole("checkbox", {
      name: "Use Single downloaded model.gguf in Ollama",
      exact: true,
    })
    .check();
  assert.ok(
    await page
      .locator('[data-opt-action="unique-central"] [data-opt-select]')
      .isChecked(),
  );
  assert.equal(
    await page
      .locator('[data-opt-action="convert"] [data-opt-select]')
      .isChecked(),
    false,
  );
  await page
    .getByRole("checkbox", {
      name: "Use Single downloaded model.gguf in Ollama",
      exact: true,
    })
    .uncheck();
  await page
    .locator('[data-opt-action="unique-central"] [data-opt-select]')
    .uncheck();
  assert.ok(
    (await page.locator("#content").innerText()).includes(
      "Qwen3 8B <model>.gguf",
    ),
  );
  const scan = await page.evaluate(() =>
    window.optimizationRequests.find((r) => r.action === "scan"),
  );
  assert.equal(
    scan.folders.find((f) => f.path === "/fixture/custom").app,
    "Custom runtime",
  );
  await page.screenshot({
    path: resolve(output, "optimization-plan.png"),
    fullPage: true,
  });
  await page
    .locator(".opt-optional > summary", { hasText: "Create optimized variant" })
    .click();
  await page.locator('[data-opt-action="convert"] [data-opt-select]').check();
  await page
    .locator('[data-opt-action="convert"] select')
    .selectOption("gguf_q5_k_m");
  await page.getByRole("button", { name: "Overview", exact: true }).click();
  await page
    .getByRole("button", { name: "Optimize LLMs", exact: true })
    .click();
  await page.locator('[data-opt-action="convert"] select').waitFor();
  assert.equal(
    await page.locator('[data-opt-action="convert"] select').inputValue(),
    "gguf_q5_k_m",
  );
  assert.ok(
    await page
      .locator('[data-opt-action="convert"] [data-opt-select]')
      .isChecked(),
  );
  await page
    .getByRole("button", { name: "Save adjustments", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Save adjustments", exact: true })
    .waitFor();
  const edited = await page.evaluate(() =>
    window.optimizationRequests.filter((r) => r.action === "edit").at(-1),
  );
  assert.equal(
    edited.edits.find((a) => a.id === "convert").settings.recipe,
    "gguf_q5_k_m",
  );
  assert.ok(edited.edits.find((a) => a.id === "convert").selected);
  await page.getByRole("button", { name: "Review and execute" }).click();
  await page.getByRole("button", { name: "Execute selected plan" }).click();
  await page
    .getByRole("status")
    .filter({ hasText: "Confirm the source files are idle" })
    .waitFor();
  assert.equal(
    await page.evaluate(
      () =>
        window.optimizationRequests.filter((r) => r.action === "execute")
          .length,
    ),
    0,
  );
  await page.getByRole("button", { name: "Review and execute" }).click();
  await page.locator("#opt-idle").check();
  await page.getByRole("button", { name: "Execute selected plan" }).click();
  await page
    .getByRole("progressbar", {
      name: "Executing selected model actions",
      exact: true,
    })
    .waitFor();
  await page.evaluate(() =>
    window.progressListeners.forEach((handler) =>
      handler({
        payload: {
          token: window.executeProgressToken,
          progress: {
            action_id: "central",
            phase: "copying",
            label: "Copying selected weights",
            completed: 20,
            total: 100,
            unit: "bytes",
          },
        },
      }),
    ),
  );
  assert.equal(
    await page
      .locator('[data-opt-progress="central"] progress')
      .getAttribute("value"),
    "20",
  );
  await page.evaluate(() => window.finishExecution());
  await page.locator('[data-opt-action="central"] [data-opt-verify]').waitFor();
  await page.locator('[data-opt-action="central"] [data-opt-verify]').click();
  await page.locator('[data-opt-confirm-app="0"]').check();
  await page.locator('[data-opt-confirm-app="1"]').check();
  await page.getByRole("button", { name: "Save inference checks" }).click();
  await page.locator('[data-opt-cleanup="central"]').waitFor();
  await page.locator('[data-opt-cleanup="central"]').click();
  await page.getByRole("button", { name: "Release verified backups" }).click();
  await page
    .locator('[data-opt-cleanup="central"]')
    .waitFor({ state: "detached" });
  await page.setViewportSize({ width: 1000, height: 800 });
  await page.screenshot({
    path: resolve(output, "optimization-progress.png"),
    fullPage: true,
  });
  assert.ok(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
    "Page should fit the desktop viewport",
  );
  await page
    .getByText("Scan folders and detected apps", { exact: true })
    .click();
  await page.getByText("Folders to scan", { exact: true }).click();
  while (await page.locator("[data-scan-remove]").count())
    await page.locator("[data-scan-remove]").first().click();
  await page.reload();
  await page
    .getByRole("button", { name: "Optimize LLMs", exact: true })
    .click();
  await page
    .getByText("No folders in this list. Add folders to scan.", { exact: true })
    .waitFor();
  await page.getByRole("button", { name: "Refresh apps" }).click();
  assert.equal(await page.locator("[data-scan-remove]").count(), 0);
  await page
    .getByRole("button", { name: "Add detected folders", exact: true })
    .click();
  assert.equal(await page.locator("[data-scan-remove]").count(), 3);
  await page.evaluate(() => localStorage.setItem("uma.qa.review", "1"));
  await page.reload();
  await page
    .getByRole("heading", { name: "Review only · execution disabled" })
    .waitFor();
  await page
    .getByRole("heading", { name: "Your suggested action plan" })
    .waitFor();
  assert.equal(
    await page
      .getByRole("button", { name: "Review and execute", exact: true })
      .count(),
    0,
  );
  assert.equal(
    await page.evaluate(
      () =>
        window.optimizationRequests.filter((r) => r.action === "execute")
          .length,
    ),
    0,
  );
  if (process.env.UMA_REVIEW_FIXTURE) {
    const actual = JSON.parse(
      await readFile(process.env.UMA_REVIEW_FIXTURE, "utf8"),
    );
    await page.evaluate((plan) => {
      state.library = plan.library;
      optimizationState.plan = plan;
      optimizationState.apps = plan.apps;
      optimizationState.dirty = false;
      optimizationState.detailsOpen = false;
      optimizationState.sharingOpen = false;
      optimizationState.sourcesOpen = false;
      render();
    }, actual);
    await page.screenshot({
      path: resolve(output, "adjusted-review.png"),
      fullPage: true,
    });
  }
  assert.deepEqual(errors, []);
  console.log(
    "Optimization UI: persistent multi-folder lists, unique-model sharing, measured progress, plan edits, review-only launch, verification, cleanup, and viewport checks passed.",
  );
} finally {
  await browser.close();
}
