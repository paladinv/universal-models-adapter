// Browser/IPC contract checks. Actual filesystem behavior lives in tests/unsloth.rs.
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
const page = await browser.newPage({ viewport: { width: 1280, height: 950 } });
const errors = [];
page.on("pageerror", (error) => errors.push(error.message));
await page.addInitScript(() => {
  localStorage.setItem("uma.library", "/fixture/library");
  const data = {
    sources: [],
    snapshots: [],
    warnings: [],
    suggested_roots: ["/fixture/workspace"],
  };
  const calls = [];
  window.umaCalls = calls;
  // A separate helper-capture scenario follows the manual-save workflow.
  window.installHelperScenario = () => {
    const previous = data.snapshots[0];
    data.snapshots = [
      {
        ...previous,
        id: "helper-fixture",
        boundary: "cooperative_helper",
        resume_test: null,
        restored_to: [],
        capture: {
          ...previous.capture,
          runtime: { backend: "transformers", version: "fixture" },
        },
      },
    ];
  };
  window.__TAURI__ = {
    core: {
      invoke: async (command, args) => {
        if (command === "library_catalog")
          return { models: [], jobs: [], attachments: [] };
        if (command === "companion_status") return null;
        if (command === "detect_engines")
          return [
            {
              id: "unsloth",
              name: "Unsloth Desktop / Studio",
              root: "/fixture/workspace",
              scan_roots: ["/fixture/workspace"],
              detected: true,
              note: "Custom folders and training archives",
            },
          ];
        if (command === "plugin:dialog|open")
          return args.options.title.includes("restore")
            ? "/fixture/restore"
            : "/fixture/workspace";
        if (command !== "unsloth_command")
          throw Error(`Unexpected command ${command}`);
        const r = args.request;
        calls.push(r);
        switch (r.action) {
          case "view":
          case "poll":
            return structuredClone(data);
          case "configure":
            data.sources.push({
              id: "source-1",
              root: r.path,
              automatic: false,
              pending: false,
              last_error: null,
              qualifications: [],
            });
            return data.sources[0];
          case "source": {
            const s = data.sources.find((s) => s.id === r.id);
            if (r.operation === "capture_next") s.pending = true;
            if (r.operation === "cancel_capture") s.pending = false;
            if (r.operation === "automatic_on") {
              if (
                !data.snapshots.some(
                  (s) => s.resume_test && s.boundary === "cooperative_helper",
                )
              )
                throw Error(
                  "Record a resume test before enabling automatic capture",
                );
              s.automatic = true;
            }
            if (r.operation === "automatic_off") s.automatic = false;
            if (r.operation === "remove") data.sources = [];
            return null;
          }
          case "inspect":
            return [
              {
                path: "/fixture/workspace/checkpoint-10",
                kind: "training_checkpoint",
                base_model: "test/<base>",
                step: 10,
                issues: ["Activity is unknown until a verified save"],
              },
            ];
          case "capture_saved": {
            if (!r.confirmed) throw Error("Save confirmation required");
            data.snapshots.push({
              id: "snapshot-1",
              source_id: "source-1",
              created_ms: 1798542616000,
              pinned: false,
              capture: {
                run_id: r.context.run_id,
                kind: "training_checkpoint",
                step: 10,
                base_model: r.context.base_model,
                runtime: r.context.runtime,
                files: [{ path: "optimizer.pt", bytes: 1024 }],
              },
              boundary: "user_verified_save",
              resume_test: null,
              restored_to: [],
            });
            return data.snapshots[0];
          }
          case "pin":
            data.snapshots[0].pinned = r.pinned;
            return null;
          case "verify":
            return null;
          case "restore":
            data.snapshots[0].restored_to.push("/fixture/restore/working");
            return "/fixture/restore/working";
          case "record_resume":
            data.snapshots[0].resume_test = {
              advanced_step: r.advanced_step,
              runtime: r.runtime,
              notes: r.notes,
            };
            return null;
          case "export_helper":
            return "/fixture/workspace/uma_unsloth.py";
          default:
            throw Error(`Unexpected Unsloth action ${r.action}`);
        }
      },
    },
  };
});
try {
  await page.goto(pathToFileURL(resolve(root, "desktop/ui/index.html")).href);
  await page
    .getByRole("button", { name: "Unsloth checkpoints", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Add workspace", exact: true })
    .click();
  await page.getByText("/fixture/workspace", { exact: true }).waitFor();
  await page
    .getByRole("button", { name: "Turn automatic on", exact: true })
    .click();
  await page.getByText(/Record a resume test before enabling/).waitFor();
  await page
    .getByRole("button", { name: "Capture next save", exact: true })
    .click();
  await page.getByText(/waiting for the next completed save/).waitFor();
  await page
    .getByRole("button", { name: "Cancel pending capture", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Inspect artifacts", exact: true })
    .click();
  await page
    .getByText("Base model: test/<base> · Step 10", { exact: true })
    .waitFor();
  await page
    .getByRole("button", { name: "Capture saved artifact", exact: true })
    .click();
  await page
    .getByLabel("Checkpoint or export folder relative to the workspace")
    .fill("outputs/run/checkpoint-10");
  await page.getByLabel("Original run ID", { exact: true }).fill("QA <run>");
  await page
    .getByLabel("Base model reference", { exact: true })
    .fill("test/base");
  await page.getByLabel("Exact base revision, if known").fill("exact-commit");
  await page
    .getByLabel("Original runtime and version")
    .fill("Fixture runtime 1");
  await page
    .getByLabel("Exported run configuration and provenance (JSON object)")
    .fill('{"config":{"max_steps":100},"run":{"id":"qa"}}');
  await page
    .getByText(
      "Saving has completed and no process will write or rotate these files during capture.",
      { exact: true },
    )
    .click();
  await page
    .getByRole("button", { name: "Capture independent archive", exact: true })
    .click();
  await page.getByText("Resume has not been tested", { exact: true }).waitFor();
  await page.getByRole("button", { name: "Pin", exact: true }).click();
  await page.getByRole("button", { name: "Unpin", exact: true }).waitFor();
  await page
    .getByRole("button", { name: "Verify archive", exact: true })
    .click();
  await page.getByText(/Archive checksums verified/).waitFor();
  await page
    .getByRole("button", { name: "Restore working copy", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Record resume test", exact: true })
    .click();
  await page.getByLabel("Training step reached").fill("11");
  await page.getByLabel("Runtime and version tested").fill("Fixture runtime 1");
  await page
    .getByLabel("Observed result")
    .fill("Synthetic IPC fixture; no training executed");
  await page
    .getByRole("button", { name: "Record result", exact: true })
    .click();
  await page.getByText(/User recorded resume to step 11/).waitFor();
  // A manual save's resume observation does not qualify automatic live capture.
  await page
    .getByRole("button", { name: "Turn automatic on", exact: true })
    .click();
  await page.getByText(/Record a resume test before enabling/).waitFor();
  await page.evaluate(() => window.installHelperScenario());
  await page.getByRole("button", { name: "Refresh", exact: true }).click();
  await page
    .getByText("Captured at a cooperative save boundary", { exact: true })
    .waitFor();
  await page
    .getByRole("button", { name: "Restore working copy", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Record resume test", exact: true })
    .click();
  await page.getByLabel("Training step reached").fill("11");
  await page
    .getByLabel("Runtime and version tested")
    .fill("Fixture Transformers");
  await page
    .getByLabel("Observed result")
    .fill("Cooperative-capture IPC scenario; no training executed");
  await page
    .getByRole("button", { name: "Record result", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Turn automatic on", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Turn automatic off", exact: true })
    .waitFor();
  await page.screenshot({
    path: resolve(output, "unsloth-checkpoints.png"),
    fullPage: true,
  });
  await page.getByRole("button", { name: "Setup guide", exact: true }).click();
  await page.getByText("On Device → Custom folders", { exact: true }).waitFor();
  await page
    .getByRole("button", { name: "Save optional Python helper", exact: true })
    .click();
  await page.getByText(/Helper saved to/).waitFor();
  const calls = await page.evaluate(() => window.umaCalls);
  assert(calls.some((c) => c.action === "capture_saved" && c.confirmed));
  assert(
    calls.some((c) => c.action === "record_resume" && c.advanced_step === 11),
  );
  assert.deepEqual(errors, []);
  console.log(
    "Passed Unsloth workspace setup, pending capture, manual capture, automatic gating, pinning, verification, restore, resume recording, helper export, and escaped metadata.",
  );
} finally {
  await browser.close();
}
