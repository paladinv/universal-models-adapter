// Browser workflow with synthetic IPC fixtures. Real file behavior is in tests/media.rs.
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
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
const page = await browser.newPage({ viewport: { width: 1200, height: 900 } });
const errors = [];
page.on("pageerror", (e) => errors.push(e.message));
await page.addInitScript(() => {
  localStorage.setItem("uma.library", "/fixture/library");
  const assets = ["weights", "vae"].map((role, i) => ({
    id: "fixture-" + role,
    name: "SDXL <fixture> " + role,
    format: "safe_tensors",
    root: "/fixture/library/" + role,
    bytes: 1024 ** 3,
    files: [],
    media: {
      modality: "image",
      role,
      family: "sdxl",
      confidence: "unverified",
    },
  }));
  assets.push(
    {
      ...structuredClone(assets[0]),
      id: "fixture-video",
      name: "Video-only fixture",
      media: { ...assets[0].media, modality: "video", family: "wan" },
    },
    {
      ...structuredClone(assets[0]),
      id: "fixture-audio",
      name: "Audio-only fixture",
      media: { ...assets[0].media, modality: "audio", family: "tts" },
    },
    {
      ...structuredClone(assets[0]),
      id: "fixture-llm",
      name: "Language-only fixture",
      media: null,
    },
  );
  const profiles = [
    "comfyui",
    "drawthings",
    "a1111",
    "invokeai",
    "wangp",
    "stabilitymatrix",
    "forge",
    "sdnext",
    "swarmui",
    "diffusers",
    "unsloth",
    "stable_audio",
    "audiocraft",
    "ace_step",
    "tts_webui",
    "rvc",
  ].map((id) => ({
    id,
    name: id === "comfyui" ? "ComfyUI" : id,
    integration: id === "comfyui" ? "role_folders" : "managed_import",
    generation: id === "comfyui" ? "comfyui" : "guided",
    note: "Choose the correct role directory and verify actual generation.",
  }));
  const videoSetup = {
    id: "video-setup",
    name: "Video workspace setup",
    modality: "video",
    family: "wan",
    family_confirmed: true,
    components: [
      { asset_id: "fixture-video", role: "weights", optional: false },
    ],
  };
  videoSetup.components.push({
    asset_id: "fixture-llm",
    role: "text_encoder",
    optional: false,
    compatibility_evidence:
      "Synthetic video binding with matching tokenizer and precision",
  });
  const setups = [
      {
        setup: videoSetup,
        check: {
          ready: true,
          issues: [],
          unknown: [],
          unique_bytes: 1024 ** 3,
        },
      },
    ],
    jobs = [
      {
        id: "previous-video-job",
        setup: videoSetup,
        runtime: "diffusers",
        state: "complete",
        elapsed_ms: 1000,
        outputs: [],
        metrics: {},
        error: null,
      },
    ];
  window.mediaFixtureCalls = [];
  window.__TAURI__ = {
    event: { listen: async () => () => {} },
    core: {
      invoke: async (command, args = {}) => {
        window.mediaFixtureCalls.push([command, args]);
        switch (command) {
          case "optimization_launch_review":
            return null;
          case "library_catalog":
            return {
              models: structuredClone(assets),
              jobs: [],
              attachments: [],
              model_uses: setups.flatMap(({ setup }) =>
                setup.components
                  .filter((c) => c.role === "text_encoder")
                  .map((c) => ({
                    asset_id: c.asset_id,
                    bound_asset_id: c.asset_id,
                    setup_id: setup.id,
                    setup_name: setup.name,
                    modality: setup.modality,
                    role: c.role,
                    validated: false,
                  })),
              ),
              backup_bytes: 0,
            };
          case "detect_engines":
            return [];
          case "companion_status":
            return null;
          case "media_profiles":
            return profiles;
          case "media_overview":
            return {
              apps: profiles,
              setups: structuredClone(setups),
              jobs: structuredClone(jobs),
            };
          case "media_save_setup": {
            const setup = {
              ...args.setup,
              id: args.setup.id || "setup-" + args.setup.modality,
            };
            const existingIndex = setups.findIndex(
              (s) => s.setup.id === setup.id,
            );
            setups.splice(
              existingIndex < 0 ? setups.length : existingIndex,
              existingIndex < 0 ? 0 : 1,
              {
                setup,
                check: {
                  ready: true,
                  issues: [],
                  unknown: [],
                  unique_bytes: 2 * 1024 ** 3,
                },
              },
            );
            return setup;
          }
          case "media_estimate":
            return {
              working_bytes_low: 3 * 1024 ** 3,
              working_bytes_high: 8 * 1024 ** 3,
              note: "Heuristic range; validate with measured generation.",
            };
          case "media_generate": {
            await new Promise((r) => setTimeout(r, 250));
            const job = {
              id: "job-fixture",
              setup: setups.find((s) => s.setup.id === args.request.setup_id)
                .setup,
              runtime: args.request.runtime,
              state: "complete",
              elapsed_ms: 500,
              outputs: ["/fixture/image.png"],
              metrics: { runtime_version: "fixture-1", images_per_second: 2 },
              error: null,
            };
            jobs.push(job);
            return job;
          }
          case "media_cancel":
            return null;
          case "media_output":
            return "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=";
          case "plugin:dialog|open":
            return "/fixture/ComfyUI/models/vae";
          case "media_share_preview":
            return {
              state: "preview",
              instructions: "Use the existing VAE directory.",
              suggested_folder: "vae",
              attachment: { id: "attachment-fixture", entries: [{}] },
            };
          case "attachment_action":
            return { state: "attached" };
          case "media_validate": {
            const job = {
              id: "guided-fixture",
              setup: setups.find((s) => s.setup.id === args.setupId).setup,
              runtime: args.app,
              app_version: args.version,
              evidence: args.evidence,
              state: "guided_verified",
              elapsed_ms: 0,
              outputs: [],
              metrics: { automated: false },
            };
            jobs.push(job);
            return job;
          }
          case "media_search":
            return [{ id: "fixture/media" }];
          case "hf_list":
            return {
              repo: "fixture/media",
              revision: "pinned-fixture",
              license: "fixture",
              files: [
                { name: "sdxl.safetensors", bytes: 1024 },
                { name: "vae.safetensors", bytes: 1024 },
                { name: "config.json", bytes: 20 },
              ],
            };
          case "hf_selection":
            return JSON.parse(args.filename.slice(6)).map((name) => ({
              name,
              bytes: 1024,
            }));
          case "hf_download":
            return assets;
          case "hf_download_jobs":
            return [];
          default:
            throw Error("Unexpected fixture command: " + command);
        }
      },
    },
  };
});
try {
  await page.goto(pathToFileURL(resolve(root, "desktop/ui/index.html")).href);
  await page.getByRole("button", { name: "LLM models", exact: true }).click();
  await page.getByText("Language-only fixture", { exact: true }).waitFor();
  assert.equal(await page.locator("[data-media-share]").count(), 0);
  assert.equal(
    await page.getByText("SDXL <fixture> weights", { exact: true }).count(),
    0,
  );
  await page.getByRole("button", { name: "Image models", exact: true }).click();
  await page.locator('[data-media-share="fixture-weights"]').waitFor();
  assert.equal(await page.locator("#media-frames").count(), 0);
  assert.equal(await page.locator("#media-seconds").count(), 0);
  assert.equal(
    await page.locator('[data-media-share="fixture-video"]').count(),
    0,
  );
  await page.locator("#media-prompt").fill("Image workspace draft");
  await page.getByRole("button", { name: "Video models", exact: true }).click();
  await page.locator('[data-media-share="fixture-video"]').waitFor();
  assert.equal(
    await page.locator('[data-media-share="fixture-weights"]').count(),
    0,
  );
  assert.equal(await page.locator("#media-frames").count(), 1);
  assert.ok(
    (await page.locator("#content").innerText()).includes(
      "Video workspace setup · diffusers · complete",
    ),
  );
  assert.equal(await page.locator("#media-batch").count(), 0);
  await page.locator("#media-prompt").fill("Video workspace draft");
  await page.getByRole("button", { name: "Create setup", exact: true }).click();
  assert.equal(await page.locator("#setup-modality").inputValue(), "video");
  assert.equal(await page.locator("#setup-modality option").count(), 1);
  await page.locator("#cancel-dialog").click();
  await page.getByRole("button", { name: "Audio models", exact: true }).click();
  await page.locator('[data-media-share="fixture-audio"]').waitFor();
  assert.equal(await page.locator("#media-width").count(), 0);
  assert.equal(await page.locator("#media-height").count(), 0);
  assert.equal(await page.locator("#media-seconds").count(), 1);
  assert.equal(
    await page.locator('#media-runtime option[value="a1111"]').count(),
    0,
  );
  await page.getByRole("button", { name: "Video models", exact: true }).click();
  assert.equal(
    await page.locator("#media-prompt").inputValue(),
    "Video workspace draft",
  );
  await page.getByRole("button", { name: "Image models", exact: true }).click();
  assert.equal(
    await page.locator("#media-prompt").inputValue(),
    "Image workspace draft",
  );
  assert.equal(
    await page.locator('#media-setup option[value="video-setup"]').count(),
    0,
  );
  assert.equal(
    (await page.locator("#content").innerText()).includes(
      "Video workspace setup · diffusers · complete",
    ),
    false,
  );
  assert.equal(await page.locator("script[data-fixture-injection]").count(), 0);
  await page.getByRole("button", { name: "Create setup", exact: true }).click();
  await page.locator("#setup-name").fill("Image studio");
  await page.locator("#setup-family").fill("sdxl");
  await page.locator("[data-setup-asset]").nth(0).check();
  await page.locator("[data-setup-asset]").nth(1).check();
  await page.locator("#setup-confirmed").check();
  await page.getByRole("button", { name: "Save setup", exact: true }).click();
  await page.locator("#media-setup").waitFor();
  await page
    .getByRole("button", { name: "Edit components", exact: true })
    .click();
  const encoderRow = page
    .locator(".media-component")
    .filter({ hasText: "Language-only fixture" });
  await encoderRow
    .getByRole("checkbox", { name: "Language-only fixture", exact: true })
    .check();
  assert.equal(await encoderRow.locator("select").inputValue(), "text_encoder");
  assert.equal(await encoderRow.locator("select option").count(), 1);
  await encoderRow
    .locator('[id^="setup-encoder-evidence-"]')
    .fill(
      "Synthetic image binding: exact original revision, tokenizer/config and supported precision",
    );
  await page.getByRole("button", { name: "Save setup", exact: true }).click();
  const binding = await page.evaluate(() =>
    window.mediaFixtureCalls
      .filter(([command]) => command === "media_save_setup")
      .at(-1)[1]
      .setup.components.find((c) => c.asset_id === "fixture-llm"),
  );
  assert.equal(binding.role, "text_encoder");
  assert.ok(binding.compatibility_evidence.includes("tokenizer/config"));
  await page.getByRole("button", { name: "LLM models", exact: true }).click();
  const languageRow = page
    .getByRole("row")
    .filter({ hasText: "Language-only fixture" });
  await languageRow
    .getByText("Used by 2 media setups", { exact: true })
    .click();
  assert.ok((await languageRow.innerText()).includes("Video workspace setup"));
  assert.ok((await languageRow.innerText()).includes("Image studio"));
  assert.equal(
    await languageRow
      .getByRole("button", {
        name: "Share encoder with media app",
        exact: true,
      })
      .count(),
    1,
  );
  await page.getByRole("button", { name: "Image models", exact: true }).click();

  await page.locator("#media-prompt").fill("Synthetic UI test prompt");
  await page.locator("#media-python").fill("/fixture/python");
  await page
    .getByRole("button", { name: "Estimate memory", exact: true })
    .click();
  await page.getByText(/Estimated working memory/).waitFor();
  assert.equal(
    await page.locator("#media-prompt").inputValue(),
    "Synthetic UI test prompt",
  );
  await page
    .getByRole("button", { name: "Generate and measure", exact: true })
    .click();
  await page.getByText(/Image studio · diffusers · complete/).waitFor();
  await page.getByText(/Image studio · diffusers · complete/).click();
  await page
    .getByRole("button", { name: "Preview / play", exact: true })
    .click();
  await page.getByAltText("Generated output").waitFor();
  await page.locator("#cancel-dialog").click();
  await page.locator("[data-media-share]").nth(1).click();
  await page
    .getByRole("button", { name: "Preview integration", exact: true })
    .click();
  await page.getByText(/1 verified references/).waitFor();
  await page
    .getByRole("button", { name: "Create references", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Record app validation", exact: true })
    .click();
  await page.locator("#validation-version").fill("fixture-1");
  await page
    .locator("#validation-evidence")
    .fill("Synthetic UI validation record, no real inference claim");
  await page
    .getByRole("button", { name: "Save validation", exact: true })
    .click();
  await page.getByText(/guided_verified/).waitFor();
  await page.screenshot({
    path: resolve(output, "media-models.png"),
    fullPage: true,
  });
  await page
    .getByRole("button", { name: "Download components", exact: true })
    .click();
  await page.locator("#media-search-query").fill("fixture");
  await page
    .getByRole("button", { name: "Search Hugging Face", exact: true })
    .click();
  await page
    .getByRole("button", { name: "fixture/media", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Inspect files", exact: true })
    .click();
  await page.locator("[data-media-file]").nth(0).check();
  await page.locator("[data-media-file]").nth(2).check();
  await page
    .getByRole("button", { name: "Review download", exact: true })
    .click();
  await page.getByText(/2 files · at least/).waitFor();
  const selected = await page.evaluate(
    () =>
      window.mediaFixtureCalls.find(([name]) => name === "hf_selection")[1]
        .filename,
  );
  assert.deepEqual(JSON.parse(selected.slice(6)), [
    "sdxl.safetensors",
    "config.json",
  ]);
  assert.deepEqual(errors, []);
  console.log(
    "Media UI: setup composition, prompt preservation, memory estimate, generation history, output preview, native sharing, guided validation, and explicit downloads passed.",
  );
} catch (error) {
  console.error(await page.locator("body").innerText());
  console.error(errors);
  await page.screenshot({
    path: resolve(output, "media-ui-failure.png"),
    fullPage: true,
  });
  throw error;
} finally {
  await browser.close();
}
