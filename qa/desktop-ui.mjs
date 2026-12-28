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
const browser = await chromium.launch({ headless: true });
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
    potential_reclaim_bytes: 0,
    available_before: 4294967296,
    entries: [],
  };
  const catalog = { models: [], jobs: [], attachments: [] };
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
            ];
          case "companion_status":
            return null;
          case "scan_models":
            return { models: [model], warnings: [] };
          case "preview_migration":
            catalog.jobs = [job];
            return structuredClone(job);
          case "execute_job":
            window.fixtureActions.push(args.action);
            if (args.action === "apply") {
              job.state = "awaiting_verification";
              catalog.models = [model];
            } else if (args.action === "finalize") {
              job.state = "complete";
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
  await button("＋ Scan folder").click();
  await heading("Discovered models").waitFor();
  await page.getByText("QA <model>.gguf", { exact: true }).waitFor();
  await button("Preview").click();
  await heading("Preview migration").waitFor();
  assert.deepEqual(await page.evaluate(() => window.fixtureActions), []);
  await page.screenshot({ path: resolve(output, "migration-preview.png") });
  await button("Stage migration").click();
  await page.getByText("awaiting verification", { exact: true }).waitFor();
  await button("I verified inference").click();
  await heading("Release recovery backups?").waitFor();
  await page.keyboard.press("Escape");
  assert.deepEqual(await page.evaluate(() => window.fixtureActions), ["apply"]);
  await button("I verified inference").click();
  await button("Release backups").click();
  await page.getByText("complete", { exact: true }).waitFor();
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
  assert.deepEqual(errors, []);
  console.log(
    "Passed desktop GUI first run, discovery, preview, verification gate, undo, and settings.",
  );
} finally {
  await browser.close();
}
