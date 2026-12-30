// Browser-driven GUI workflow with controlled Tauri IPC replies. Real filesystem
// behavior and TLS are covered independently by the Rust workflow tests.
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const playwrightModule = process.env.PLAYWRIGHT_MODULE;
const { chromium } = await import(
  playwrightModule ? pathToFileURL(playwrightModule) : "playwright"
);
const root = resolve(import.meta.dirname, "..");
const output = resolve(root, ".build/output/playwright");
await mkdir(output, { recursive: true });
const browser = await chromium.launch({
  headless: true,
  executablePath: process.env.CHROMIUM_EXECUTABLE,
});
const page = await browser.newPage({ viewport: { width: 1200, height: 820 } });
const errors = [];
page.on("pageerror", (error) => errors.push(error.message));
await page.addInitScript(() => {
  const model = {
    id: "fixture-model",
    name: "QA <model>.gguf",
    format: "gguf",
    root: "/fixture/source",
    bytes: 1073741824,
    files: [],
  };
  const job = {
    id: "fixture-job",
    root: "/fixture/library",
    model,
    state: "preview",
    logical_bytes: model.bytes,
    temporary_bytes: model.bytes,
    already_stored_bytes: 0,
    potential_reclaim_bytes: model.bytes,
    verification: [
      {
        app: "LM Studio",
        paths: ["/fixture/source/model.gguf"],
        confirmed: false,
      },
      {
        app: "Ollama",
        paths: ["/fixture/ollama/sha256-model"],
        confirmed: false,
      },
    ],
    available_before: 4294967296,
    entries: [],
  };
  const benchmarks = [];
  const measurement = {
    id: "fixture-benchmark",
    model_id: model.id,
    model_name: model.name,
    runtime: "llama_cpp",
    executable: "/fixture/bin/llama-completion",
    mode: "gpu",
    requested_tokens: 128,
    generated_tokens: 127,
    load_ms: 2400,
    tokens_per_second: 42.5,
    throughput_kind: "decode",
    peak_ram_bytes: 2 * 1024 ** 3,
    unified_memory: true,
    peak_unified_bytes: 3 * 1024 ** 3,
    peak_vram_bytes: null,
    gpu_peak_bytes: null,
    gpu_peak_source: null,
    elapsed_ms: 5600,
    timestamp: 1798543486,
  };
  const catalog = { models: [], jobs: [], attachments: [] };
  const health = {
    model_id: model.id,
    name: model.name,
    healthy: false,
    payload_issues: [],
    references: [
      {
        kind: "migration",
        path: "/fixture/source/model.gguf",
        problem: "missing",
        repair: { kind: "migration", id: job.id, index: 0 },
      },
      {
        kind: "attachment",
        path: "/fixture/other/model.gguf",
        problem: "occupied",
        repair: null,
      },
    ],
  };
  const hardware = {
    ram_bytes: 16 * 1024 ** 3,
    gpus: [
      {
        name: "Fixture GPU",
        unified: true,
        dedicated_vram_bytes: null,
        shared_memory_bytes: 16 * 1024 ** 3,
      },
    ],
  };
  const repo = "qa/download";
  const revision = "a".repeat(40);
  const filename = "test-model.gguf";
  const storedDownload = () =>
    JSON.parse(sessionStorage.getItem("fixtureDownload") || "null");
  const storeDownload = (download) =>
    sessionStorage.setItem("fixtureDownload", JSON.stringify(download));
  let download = storedDownload();
  if (download?.phase === "downloading") {
    download.phase = "interrupted";
    storeDownload(download);
  }
  window.fixtureActions = [];
  window.__TAURI__ = {
    core: {
      Channel: class {
        onmessage = () => {};
      },
      invoke: async (command, args) => {
        switch (command) {
          case "plugin:dialog|open":
            return args.options.title.includes("central")
              ? "/fixture/library"
              : "/fixture/source";
          case "library_catalog":
            return structuredClone(catalog);
          case "detect_engines":
            return [
              {
                id: "lmstudio",
                name: "LM Studio",
                detected: true,
                root: "/fixture/source",
                note: "GGUF",
              },
              {
                id: "ollama",
                name: "Ollama",
                detected: true,
                root: "/fixture/ollama",
                note: "GGUF",
              },
            ];
          case "companion_status":
            return null;
          case "check_health":
            return [structuredClone(health)];
          case "repair_reference":
            if (
              args.repair.kind !== "migration" ||
              args.repair.id !== job.id ||
              args.repair.index !== 0
            )
              throw new Error("Expected the specific missing reference");
            health.references.shift();
            return structuredClone(health);
          case "playground_runtime_paths":
            return { llama_server: "/fixture/bin/llama-server", python: null };
          case "playground_generate": {
            const { request, onEvent } = args;
            if (
              request.model.id !== model.id ||
              request.executable !== "/fixture/bin/llama-server" ||
              request.runtime !== "llama_cpp"
            )
              throw new Error(
                "Playground did not use the selected model and runtime",
              );
            onEvent.onmessage({
              type: "phase",
              message: "Generating response",
            });
            if (request.messages.length === 1) {
              if (request.messages[0].content !== "Tell me a story")
                throw new Error("Unexpected prompt");
              onEvent.onmessage({ type: "delta", text: "A rabbit" });
              await new Promise((resolve) => {
                window.finishPlayground = resolve;
              });
              onEvent.onmessage({ type: "delta", text: " found a garden." });
              return {
                text: "A rabbit found a garden.",
                reasoning: "",
                stopped: false,
              };
            }
            if (
              request.messages.length !== 3 ||
              request.messages[1].role !== "assistant" ||
              request.messages[1].content !== "A rabbit found a garden." ||
              request.messages[2].content !== "What happened next?"
            )
              throw new Error("Conversation history was not preserved");
            onEvent.onmessage({ type: "delta", text: "It grew" });
            await new Promise((resolve) => {
              window.stopPlaygroundFixture = resolve;
            });
            return { text: "It grew", reasoning: "", stopped: true };
          }
          case "playground_stop":
            window.stopPlaygroundFixture();
            return true;
          case "benchmark_runtime_paths":
            return { llama_cpp: "/fixture/bin/llama-completion", python: null };
          case "benchmark_history":
            return structuredClone(benchmarks);
          case "run_benchmark":
            if (
              args.request.model.id !== model.id ||
              args.request.runtime !== "llama_cpp" ||
              args.request.executable !== "/fixture/bin/llama-completion" ||
              args.request.tokens !== 128
            )
              throw new Error("Unexpected benchmark model or settings");
            await new Promise((resolve, reject) => {
              window.finishBenchmark = resolve;
              window.stopBenchmark = () => reject("Benchmark cancelled");
            });
            benchmarks.unshift(measurement);
            return structuredClone(measurement);
          case "cancel_benchmark":
            window.stopBenchmark();
            return true;
          case "hf_search": {
            const fitting = {
              repo,
              revision,
              downloads: 200,
              pipeline: "text-generation",
              gated: false,
              license: "MIT",
              variant: {
                filename,
                weight_bytes: 1024 ** 3,
                comfortable_bytes: 3 * 1024 ** 3,
                rank: 0,
              },
              variant_count: 2,
              rank: 0,
            };
            const large = {
              ...fitting,
              repo: "qa/large",
              rank: 4,
              downloads: 500,
              variant: {
                ...fitting.variant,
                filename: "large.gguf",
                weight_bytes: 40 * 1024 ** 3,
                comfortable_bytes: 52 * 1024 ** 3,
                rank: 4,
              },
            };
            if (args.cursor) {
              if (args.format !== "gguf" || args.query !== "qa")
                throw new Error("Search pagination lost its query");
              return {
                hardware,
                models: [{ ...fitting, repo: "qa/other", downloads: 100 }],
                next: null,
                warnings: [],
              };
            }
            if (args.query === "qa" && args.format !== "gguf")
              throw new Error("Expected GGUF filter");
            return {
              hardware,
              models: [large, fitting],
              next: { gguf: "next-cursor" },
              warnings: [],
            };
          }
          case "hf_compare": {
            if (
              args.selections.length !== 2 ||
              args.selections[0].repo !== repo ||
              args.selections[1].repo !== "qa/large"
            )
              throw new Error(
                "Expected both selected repositories, including the earlier search selection",
              );
            const variant = (name, gib, quantization) => {
              const status = gib > 12 ? "unlikely" : "comfortable";
              const fit = { budget_bytes: 12 * 1024 ** 3, status };
              return {
                filename: name,
                format: "gguf",
                quantization,
                quantization_source: "Filename estimate",
                download_bytes: gib * 1024 ** 3,
                weight_bytes: gib * 1024 ** 3,
                minimum_bytes: (gib + 1) * 1024 ** 3,
                comfortable_bytes: (gib + 2) * 1024 ** 3,
                cpu: fit,
                gpus: [fit],
                compatibility: {
                  lmstudio: "candidate",
                  transformers: "unsupported",
                },
              };
            };
            return {
              hardware,
              engines: [
                { id: "lmstudio", name: "LM Studio" },
                { id: "transformers", name: "Transformers" },
              ],
              models: [
                {
                  repo,
                  revision,
                  preferred: filename,
                  variants: [
                    variant(filename, 1, "Q4_K_M"),
                    variant("large-model.gguf", 32, "Q8_0"),
                  ],
                },
                {
                  repo: "qa/large",
                  revision,
                  preferred: "large.gguf",
                  variants: [variant("large.gguf", 40, "F16")],
                },
              ],
            };
          }
          case "hf_list":
            if (args.repo !== repo) throw new Error("Unexpected repository");
            return {
              repo,
              revision,
              license: "MIT",
              files: [
                { name: filename, bytes: 1024 ** 3 },
                { name: "large-model.gguf", bytes: 32 * 1024 ** 3 },
              ],
            };
          case "hf_selection":
            return args.repository.files.filter(
              (file) => file.name === args.filename,
            );
          case "detect_hardware":
            return hardware;
          case "model_memory_preview": {
            const weights = args.files.reduce(
              (sum, file) => sum + file.bytes,
              0,
            );
            const status =
              weights > 12 * 1024 ** 3 ? "unlikely" : "comfortable";
            const fit = { budget_bytes: 12 * 1024 ** 3, status };
            return {
              hardware,
              known_weight_bytes: weights,
              complete_weight_sizes: true,
              minimum_bytes: weights + 1024 ** 3,
              comfortable_bytes: weights + 2 * 1024 ** 3,
              cpu: fit,
              gpus: [fit],
            };
          }
          case "hf_download":
            if (
              args.revision !== revision ||
              args.filename !== filename ||
              args.token !== "fixture-initial-token"
            )
              throw new Error("Download did not use the confirmed revision");
            download = {
              id: "fixture-download",
              repo,
              revision,
              filename,
              phase: "downloading",
              current_file: filename,
              verified_bytes: 256 * 1024 ** 2,
              file_bytes: 256 * 1024 ** 2,
              total_bytes: 1024 ** 3,
              total_files: 2,
              verified_files: 1,
              needs_token: true,
            };
            storeDownload(download);
            // Simulate closing the app during the download by leaving this request pending.
            return new Promise(() => {});
          case "hf_download_jobs":
            return download ? [structuredClone(download)] : [];
          case "hf_retry_download":
            if (
              args.id !== "fixture-download" ||
              args.token !== "fixture-retry-token"
            )
              throw new Error(
                "Retry did not use the existing job and fresh token",
              );
            download.phase = "verifying";
            storeDownload(download);
            await new Promise((resolve) => {
              window.finishDownload = resolve;
            });
            download.phase = "complete";
            download.current_file = null;
            download.verified_bytes = download.total_bytes;
            download.file_bytes = 0;
            download.verified_files = 2;
            storeDownload(download);
            return [model];
          case "scan_models":
            return { models: [model], warnings: [] };
          case "scan_duplicates":
            return {
              groups: [
                {
                  copies: args.folders.map((folder) => ({
                    model: { ...model, root: folder.path },
                    apps: [folder.app],
                    on_library_volume: true,
                  })),
                  already_in_library: false,
                  estimated_recovery: model.bytes,
                },
              ],
              warnings: [],
            };
          case "preview_migration":
            if (args.copies.length !== 2)
              throw new Error("Expected both app copies");
            catalog.jobs = [job];
            return structuredClone(job);
          case "record_verification":
            job.verification.forEach((check, index) => {
              check.confirmed = args.confirmed.includes(index);
            });
            return structuredClone(job);
          case "execute_job":
            window.fixtureActions.push(args.action);
            if (args.action === "apply") {
              job.state = "awaiting_verification";
              catalog.models = [model];
              catalog.backup_bytes = 2 * model.bytes;
            } else if (args.action === "finalize") {
              job.state = "complete";
              job.allocation = {
                staged_bytes: model.bytes,
                released_bytes: 2 * model.bytes,
              };
              catalog.backup_bytes = 0;
            } else if (args.action === "rollback") {
              job.state = "rolled_back";
            }
            return structuredClone(job);
          default:
            throw new Error(`Unimplemented fixture call: ${command}`);
        }
      },
    },
  };
});

const button = (name) => page.getByRole("button", { name, exact: true });
const heading = (name) => page.getByRole("heading", { name, exact: true });
try {
  await page.goto(pathToFileURL(resolve(root, "desktop/ui/index.html")).href);
  await heading("Overview").waitFor();
  await page.screenshot({ path: resolve(output, "overview.png") });
  await button("Choose library").click();
  await page.getByText("/fixture/library", { exact: true }).waitFor();
  await button("Find duplicate models").click();
  await heading("Choose folders to scan").waitFor();
  assert.equal(
    await page.getByRole("checkbox", { name: /LM Studio/ }).isChecked(),
    true,
  );
  assert.equal(
    await page.getByRole("checkbox", { name: /Ollama/ }).isChecked(),
    true,
  );
  await button("Scan for duplicates").click();
  await heading("Duplicate groups").waitFor();
  await heading("QA <model>.gguf").waitFor();
  await button("Preview migration").click();
  await heading("Preview migration").waitFor();
  assert.deepEqual(await page.evaluate(() => window.fixtureActions), []);
  await page.screenshot({ path: resolve(output, "migration-preview.png") });
  await button("Stage migration").click();
  await page.getByText("awaiting verification", { exact: true }).waitFor();
  assert.equal(await button("Release backups").isDisabled(), true);
  await button("Verify apps (0/2)").click();
  await heading("Verify each app").waitFor();
  await page.getByRole("checkbox", { name: /LM Studio/ }).check();
  await button("Save verification").click();
  await button("Verify apps (1/2)").waitFor();
  assert.equal(await button("Release backups").isDisabled(), true);
  await button("Verify apps (1/2)").click();
  assert.equal(
    await page.getByRole("checkbox", { name: /LM Studio/ }).isChecked(),
    true,
  );
  await page.getByRole("checkbox", { name: /Ollama/ }).check();
  await button("Save verification").click();
  await button("Verify apps (2/2)").waitFor();
  await button("Release backups").click();
  await heading("Release recovery backups?").waitFor();
  await page.keyboard.press("Escape");
  assert.deepEqual(await page.evaluate(() => window.fixtureActions), ["apply"]);
  await button("Release backups").click();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Release backups" })
    .click();
  await page.getByText("complete", { exact: true }).waitFor();
  await page
    .getByText("1.0 GB disk space recovered", { exact: true })
    .waitFor();
  await button("Overview").click();
  await page.getByText("1.0 GB", { exact: true }).waitFor();
  await button("View history").click();
  await button("Undo").click();
  await heading("Restore independent copies?").waitFor();
  await button("Restore copies").click();
  await page.getByText("rolled back", { exact: true }).waitFor();
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Settings" })
    .click();
  await heading("Desktop companion").waitFor();
  await button("Check hardware").click();
  await page.getByText("Fixture GPU", { exact: true }).waitFor();
  await page
    .getByText("16.0 GiB shared unified memory", { exact: true })
    .waitFor();
  assert.deepEqual(await page.evaluate(() => window.fixtureActions), [
    "apply",
    "finalize",
    "rollback",
  ]);
  await button("LLM models").click();
  await button("Verify library").click();
  await heading("Library integrity").waitFor();
  const integrity = page.getByRole("dialog");
  await integrity
    .getByRole("heading", { name: "QA <model>.gguf", exact: true })
    .waitFor();
  await integrity
    .getByText("/fixture/source/model.gguf", { exact: true })
    .waitFor();
  await integrity
    .getByText("/fixture/other/model.gguf", { exact: true })
    .waitFor();
  assert.equal(
    await integrity.getByRole("button", { name: /^Repair reference/ }).count(),
    1,
  );
  await integrity
    .getByRole("button", {
      name: "Repair reference at /fixture/source/model.gguf",
    })
    .click();
  await integrity
    .getByRole("status")
    .getByText("Repaired /fixture/source/model.gguf", { exact: true })
    .waitFor();
  assert.equal(
    await integrity
      .getByText("/fixture/source/model.gguf", { exact: true })
      .count(),
    0,
  );
  await integrity
    .getByText("/fixture/other/model.gguf", { exact: true })
    .waitFor();
  assert.equal(
    await integrity.getByRole("button", { name: /^Repair reference/ }).count(),
    0,
  );
  await integrity.getByRole("button", { name: "Close", exact: true }).click();
  await button("LLM benchmarks").click();
  await heading("Run a benchmark").waitFor();
  await page.getByLabel(/llama-completion executable/).waitFor();
  assert.equal(
    await page.getByLabel(/llama-completion executable/).inputValue(),
    "/fixture/bin/llama-completion",
  );
  await button("Run benchmark").click();
  await page
    .getByText("Loading model and measuring inference…", { exact: true })
    .waitFor();
  await button("Cancel benchmark").click();
  await page.getByText("Benchmark cancelled", { exact: true }).waitFor();
  await button("Run benchmark").click();
  await page
    .getByText("Loading model and measuring inference…", { exact: true })
    .waitFor();
  await page.evaluate(() => window.finishBenchmark());
  await page.getByText("2.40 s", { exact: true }).first().waitFor();
  await page.getByText("42.50", { exact: true }).first().waitFor();
  await page.getByText("3.0 GiB", { exact: true }).waitFor();
  await page.getByText("Shared memory", { exact: true }).waitFor();
  await heading("Benchmark history").waitFor();
  await button("View result").waitFor();
  await button("LLM playground").click();
  await heading("Local model playground").waitFor();
  await page
    .locator('#playground-executable[value="/fixture/bin/llama-server"]')
    .waitFor();
  await page.getByLabel("Message", { exact: true }).fill("Tell me a story");
  await button("Send prompt").click();
  await page.getByText("A rabbit", { exact: true }).waitFor();
  await button("Stop response").waitFor();
  assert.equal(
    await page.getByText("A rabbit found a garden.", { exact: true }).count(),
    0,
  );
  await page.evaluate(() => window.finishPlayground());
  await page.getByText("A rabbit found a garden.", { exact: true }).waitFor();
  await page.getByLabel("Message", { exact: true }).fill("What happened next?");
  await button("Send prompt").click();
  await page.getByText("It grew", { exact: true }).waitFor();
  await button("Stop response").click();
  await page.getByText("Response stopped", { exact: true }).waitFor();
  await page.getByText("A rabbit found a garden.", { exact: true }).waitFor();
  await button("New chat").click();
  await heading("Start a conversation").waitFor();
  await button("Discover LLMs").click();
  await heading("Popular models").waitFor();
  await heading("qa/download").waitFor();
  assert.equal(
    await page.locator(".discovery-model h3").first().textContent(),
    "qa/download",
  );
  await page
    .getByRole("checkbox", { name: "Compare qa/download", exact: true })
    .check();
  assert.equal(await button("Compare selected").isDisabled(), true);
  await page.getByLabel("Search Hugging Face").fill("qa");
  await page.getByLabel("Model format", { exact: true }).selectOption("gguf");
  await button("Search").click();
  await heading("Search results").waitFor();
  await heading("qa/download").waitFor();
  assert.equal(
    await page
      .getByRole("checkbox", { name: "Compare qa/download", exact: true })
      .isChecked(),
    true,
  );
  await page
    .getByRole("checkbox", { name: "Compare qa/large", exact: true })
    .check();
  await button("Compare selected").click();
  await heading("Compare models").waitFor();
  const comparison = page.getByRole("table", {
    name: "Selected model comparison",
  });
  await comparison.waitFor();
  await comparison
    .getByRole("row", { name: /Quantization/ })
    .getByText("Q4_K_M", { exact: true })
    .waitFor();
  await comparison
    .getByRole("row", { name: /Quantization/ })
    .getByText("F16", { exact: true })
    .waitFor();
  await comparison
    .getByRole("row", { name: /Download size/ })
    .getByText("1.0 GiB", { exact: true })
    .waitFor();
  await comparison
    .getByRole("row", { name: /CPU RAM requirement/ })
    .getByText("Comfortable memory fit", { exact: true })
    .waitFor();
  await comparison
    .getByRole("row", { name: /Fixture GPU unified memory/ })
    .waitFor();
  await comparison
    .getByRole("row", { name: /LM Studio/ })
    .getByText("Candidate support", { exact: true })
    .first()
    .waitFor();
  await comparison
    .getByRole("row", { name: /Transformers/ })
    .getByText("Unsupported format", { exact: true })
    .first()
    .waitFor();
  await page
    .getByLabel("Variant for qa/download")
    .selectOption("large-model.gguf");
  await comparison.getByText("Q8_0", { exact: true }).waitFor();
  await comparison
    .getByRole("row", { name: /Download size/ })
    .getByText("32.0 GiB", { exact: true })
    .waitFor();
  await comparison
    .getByRole("button", { name: "Inspect model" })
    .first()
    .click();
  assert.equal(await page.getByLabel("Repository").inputValue(), "qa/download");
  await button("Inspect repository").click();
  assert.equal(
    await page.getByLabel("Model variant").inputValue(),
    "large-model.gguf",
  );
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Close", exact: true })
    .click();
  await button("Back to discovery").click();
  await page
    .getByRole("button", { name: "Remove qa/large from comparison" })
    .click();
  assert.equal(await button("Compare selected").isDisabled(), true);
  await button("Load more models").click();
  await heading("qa/other").waitFor();
  await page.getByLabel("Comfortable fits only").check();
  assert.equal(await heading("qa/large").count(), 0);
  const discovered = page
    .locator(".discovery-model")
    .filter({ has: heading("qa/download") });
  await discovered.getByRole("button", { name: "Inspect model" }).click();
  assert.equal(await page.getByLabel("Repository").inputValue(), "qa/download");
  assert.equal(await page.getByLabel("Revision").inputValue(), "a".repeat(40));
  await button("Inspect repository").click();
  assert.equal(
    await page.getByLabel("Model variant").inputValue(),
    "test-model.gguf",
  );
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Close", exact: true })
    .click();
  await button("Downloads & Activity").click();
  await heading("No downloads yet").waitFor();
  await button("Download model").click();
  await page.getByLabel("Repository").fill("qa/download");
  await page.getByLabel(/Access token/).fill("fixture-initial-token");
  await button("Inspect repository").click();
  await page.getByLabel("Model variant").selectOption("large-model.gguf");
  await button("Preview download").click();
  await heading("Hardware compatibility").waitFor();
  assert.equal(
    await page.getByText("Unlikely to fit", { exact: true }).count(),
    2,
  );
  await button("Choose another variant").click();
  await page.getByLabel("Model variant").selectOption("test-model.gguf");
  await button("Preview download").click();
  await heading("Hardware compatibility").waitFor();
  assert.equal(
    await page.getByText("Comfortable memory fit", { exact: true }).count(),
    2,
  );
  await button("Download verified files").click();
  await page.getByText("Downloading", { exact: true }).waitFor();
  await page
    .getByText("Current file · test-model.gguf", { exact: true })
    .waitFor();
  assert.equal(
    await page.getByRole("progressbar", { name: "Download progress for qa/download", exact: true }).getAttribute("value"),
    String(512 * 1024 ** 2),
  );
  await button("Overview").click();
  await heading("Overview").waitFor();
  await page.reload();
  await button("Downloads & Activity").click();
  await page.getByText("Interrupted", { exact: true }).waitFor();
  await page.getByText(/1 of 2 files verified/).waitFor();
  await button("Retry download").click();
  assert.equal(await page.getByLabel("Access token").inputValue(), "");
  await page.getByLabel("Access token").fill("fixture-retry-token");
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Retry download" })
    .click();
  await page.getByText("Verifying", { exact: true }).waitFor();
  await page.evaluate(() => window.finishDownload());
  await page.getByText("Complete", { exact: true }).waitFor();
  await page.getByText(/2 of 2 files verified/).waitFor();
  assert.equal(
    await page.evaluate(() =>
      JSON.stringify({ ...localStorage, ...sessionStorage }).includes(
        "fixture-retry-token",
      ),
    ),
    false,
  );
  assert.deepEqual(errors, []);
  console.log(
    "Passed desktop GUI setup, duplicate discovery, migration preview, per-app verification, recovery totals, undo, settings, integrity reference repair, hardware compatibility preview, inference benchmarks, local streaming chat, model discovery, comparison and pagination, download progress, restart, and retry.",
  );
} finally {
  await browser.close();
}
