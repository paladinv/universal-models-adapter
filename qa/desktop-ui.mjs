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
          case "hf_list":
            if (args.repo !== repo) throw new Error("Unexpected repository");
            return {
              repo,
              revision,
              license: "MIT",
              files: [{ name: filename, bytes: 1024 ** 3 }],
            };
          case "hf_selection":
            return args.repository.files;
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
  assert.deepEqual(await page.evaluate(() => window.fixtureActions), [
    "apply",
    "finalize",
    "rollback",
  ]);
  await button("Models").click();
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
  await button("Downloads & Activity").click();
  await heading("No downloads yet").waitFor();
  await button("Download model").click();
  await page.getByLabel("Repository").fill("qa/download");
  await page.getByLabel(/Access token/).fill("fixture-initial-token");
  await button("Inspect repository").click();
  await page.getByLabel("Model variant").selectOption("test-model.gguf");
  await button("Preview download").click();
  await button("Download verified files").click();
  await page.getByText("Downloading", { exact: true }).waitFor();
  await page
    .getByText("Current file · test-model.gguf", { exact: true })
    .waitFor();
  assert.equal(
    await page.getByRole("progressbar").getAttribute("value"),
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
    "Passed desktop GUI setup, duplicate discovery, migration preview, per-app verification, recovery totals, undo, settings, integrity reference repair, download progress, restart, and retry.",
  );
} finally {
  await browser.close();
}
