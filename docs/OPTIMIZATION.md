# Optimize existing models

The desktop **Optimize LLMs** page scans app model stores, saves an editable plan, and executes only selected actions. Existing discovery, playground, benchmarks, downloads, Unsloth archives, and manual migrations remain available.

A saved plan can also be opened directly with `uma --review-plan /absolute/library/path PLAN_ID`. This launch loads the plan without changing the remembered library and allows read-only source rescans while disabling optimization execution, cleanup, rollback, and verification. A temporary preview library can be used to inventory files before choosing a permanent destination; reopen UMA normally, choose that destination, and rescan before execution.

## Discovery and inventory

The first integrations are LM Studio, Ollama, Unsloth, and Hugging Face caches. Discovery checks executable/application evidence independently from known folders, environment overrides, and recognized LM Studio settings. Custom and portable locations can be added explicitly. Finding a cache does not establish that every runtime using it is installed.

Inventory preserves complete GGUF, SafeTensors, and MLX bundles, including shards and metadata. Overlapping scans are merged. Physical backing identities, links, and caches are considered when estimating recovery. Byte differences remain separate variants even when model names match.

**Folders to scan** is a shared, persistent list used by **Scan folders**, duplicate discovery, and optimization. Add several folders in one picker, edit their app/source labels, temporarily deselect entries, or remove entries without touching their files. The list is saved locally across launches, including an intentionally empty list. Refreshing app detection does not restore removed folders; **Add detected folders** adds them explicitly. Changing the central library leaves this source list intact.

The review opens with one batch: affected models, recovery after cleanup, staging space, and any new Ollama copies. Duplicate groups come first, followed by reference sharing, with a staging target of 32 GiB per batch. Larger individual bundles stay intact. Saving recalculates actual space; batches are suggestions, not automatic execution. Finish app checks and recovery backup cleanup before selecting the next batch. A permanent destination and fresh scan are required before executing a temporary preview.

**Adjust which apps can use each model** opens the sharing matrix on demand. Selecting a target also selects its required centralization action. **Suggest reference sharing** includes supported detected installations except new Ollama imports. Existing Ollama blobs and manifests remain usable through preserved paths; new native imports can add another copy and require explicit selection. Advanced action, path, conversion, and setup controls are collapsed separately.
Foreground actions have progress bars throughout the app. Scans and file operations report the current folder or file and measured byte progress; these percentages describe that file, not an estimated whole-scan completion. Every optimization action also has its own bar and the plan shows selected actions processed. External conversions, quantization, merging, installation, and native imports use an indeterminate bar when their tools expose no reliable total. File work awaiting inference/setup is labeled separately from completion. Verification, cleanup, rollback, health checks, downloads, benchmarks, and checkpoint operations also show progress. Percentages and time estimates are never fabricated.

Adapters are inventoried separately from inference bundles. Adapter SafeTensors and matching tokenizer/processor assets are copied independently before a merge; active training state and independent Unsloth archives are preserved.

## Review and controls

Select or skip each action. Model destinations are relative folders beneath `models/` in the chosen library. LM Studio registration uses an explicitly chosen app models folder. Conversion output presets and the original adapter base are editable. Saving recalculates prerequisites, estimates, and blocked reasons; optimistic revision checks prevent stale edits from replacing a newer plan.

Conversion and merging are opt-in. Presets use detected RAM as a rough starting point and remain adjustable. Estimates do not establish model quality, architecture support, actual conversion memory peaks, or target-app support. Tool setup displays that download/build sizes are unknown and can be several GB.

## Execution and recovery

Plans live in `optimization_plans` in the existing library SQLite catalog. Creating or editing a plan does not create migration jobs or change source models. Actual jobs are created from the approved plan when execution starts.

- Centralization rechecks source hashes, stages verified central objects, and retains independent recovery backups before replacing app paths. GGUF model views use readable publisher/model folders and `.gguf` filenames so custom-folder apps do not display catalog hashes as model names or misread them as parameter counts. Internal catalog IDs and object hashes remain independent of display paths.
- Same-volume references use hard links. Between drives, verified copying plus symbolic references is supported where the filesystem, app and permissions permit it. Windows may need Developer Mode for symbolic links. The central object store itself needs hard-link support, such as APFS or NTFS.
- Keep required drives connected. A missing drive or unsupported reference leaves recoverable originals intact and the action needing attention.
- Pause cancels converter process trees; an in-progress file migration can finish its current action first. Restarting an interrupted conversion rebuilds its staging files. A reopened abandoned plan is marked paused and can be reviewed before resuming.
- A failed action blocks its dependents; independent actions can continue. Logs and derived provenance are available from each tool action.
- Successful conversions release independent input snapshots and duplicate staging output after verified publication. Failed or interrupted conversion staging can be discarded explicitly while retaining logs and originals.
- Record actual app inference before releasing migration backups. Multimodal checks require an actual relevant image/audio input. Structural reload and successful prompting do not establish equivalent quality or training resumability.
- Rollback restores source references and removes owned LM Studio attachments. Central/derived weights and installed tools are retained because other consumers may use them. Native Ollama tags are retained; use Ollama to remove a tag after checking other uses.

Original full-precision files stay by default. Optional **Retire standalone source** requires an already verified derived variant in every affected source app. It moves eligible independent files into recoverable backups first, with separate backup release. It refuses shared files, cataloged models, cache-managed models, and training state. Skip centralizing a full-precision source if you intend to retire that standalone export. Use owning apps to remove cache-managed models and preserve their manifests.

## App integration

| Integration | Behavior |
| --- | --- |
| LM Studio | Create owned references under `<publisher>/<model>` in the selected models folder. Prefer the GGUF repository URL for publisher and repository labels, and readable filenames from identical source copies; digest-only sources receive a `.gguf` extension. Missing publisher evidence is labeled Local rather than attributed to UMA. Complete MLX checkpoints require Apple Silicon. Unrelated files are never overwritten. |
| Ollama | Existing blob migration keeps original digest paths and manifests. A new text GGUF variant uses a reserved `uma-<action UUID>` tag through the selected Ollama CLI. Native imports may retain another physical copy. New multimodal tags stay blocked until an appropriate projector/encoder import recipe exists. |
| Unsloth | Present the central `models` folder for **On Device → Custom folders**, with subfolder scanning enabled. Publisher names are included in the readable model view names; Unsloth’s **Custom folder** badge identifies the storage source and remains unchanged. The action remains awaiting setup until the user adds it and verifies inference. UMA does not write undocumented app databases. |
| Hugging Face | Preserve existing cache relationships; expose complete central checkpoints as explicit local model paths. A central `models` folder is not a Hugging Face cache and is not substituted for `HF_HUB_CACHE`. |

Compatibility remains a candidate until the selected model loads in the intended app. Converter support, app versions, architecture, modality, and platform all matter.

## Conversion recipes and managed tools

| Recipe | Inputs and result |
| --- | --- |
| GGUF F16 / Q4_K_M / Q5_K_M / Q8_0 | A complete supported floating-point checkpoint, or a standalone floating-point GGUF. Requantizing already quantized weights is not offered. The selected llama.cpp checkout must contain its adjacent conversion modules. |
| Multimodal GGUF | Supported architecture; convert language weights and the corresponding `mmproj` encoders/projectors from the same source. Keep them together as one bundle with recorded component roles. Unsupported architecture or tokenizer combinations stop without replacing the source. |
| MLX 4/8-bit | Supported floating-point SafeTensors on Apple Silicon. Text uses MLX-LM; multimodal uses MLX-VLM. Conversion runs on CPU and structurally reloads its output. |
| Adapter merge | A completed LoRA or IA3 SafeTensors adapter and the original complete full-precision base. Require its original revision/provenance; never substitute the current repository `main`. Publish an independent merged checkpoint and preserve preprocessing assets. |

Managed setup creates separate environments in `optimization-tools/<profile>`, outside app environments. GGUF setup checks out llama.cpp commit `7b923e60af99239b876f33c192b736623ab573cf`, installs its conversion requirements, and builds `llama-quantize`; Git and a C/C++ toolchain are needed. CMake can be installed into the isolated environment. The merge profile uses Torch 2.16.0, Transformers 4.57.6, PEFT 0.17.1, SafeTensors 0.8.0, Accelerate 1.16.0, and Pillow 13.0.0. Managed MLX profiles use MLX-LM 0.32.2 and MLX-VLM 0.8.6. Resolved transitive versions are frozen in `ready.json`.

Installed compatible environments can be selected instead. Managed wheel availability and recipe support vary across macOS, Windows, Python versions, and architectures. Unsupported combinations need a compatible existing environment. Windows/WSL paths must refer to files visible to the selected executable; UMA does not invent path mappings.

Converters run offline with local model paths and remote model code disabled. Model inputs are copied and hash checked before use. Provenance records the source identity, recipe, packages, output hashes and component roles in `optimization-work/<plan>/<action>/provenance.json`. Actual target-app inference is recorded separately.

## Verification

Run routine tests:

```sh
cargo test --locked --manifest-path desktop/src-tauri/Cargo.toml
```

`desktop/src-tauri/tests/optimization.rs` checks review-only scans, unique models, edits, stale revisions, path containment, physical duplicate accounting, interrupted execution, source-change rejection, verification gates, rollback, symbolic references, and retirement recovery. `qa/optimization-ui.mjs` checks the UI using controlled IPC and a real browser; filesystem checks are independent.

Optional real-tool tests use only explicitly supplied local fixtures. `qa/optimization-fixtures.py` creates tiny random text or vision checkpoints and LoRA adapters, without downloading model weights. Set `UMA_OPTIMIZATION_SOURCE`, `UMA_OPTIMIZATION_ADAPTER`, `UMA_OPTIMIZATION_PYTHON`, `UMA_GGUF_CONVERTER`, and `UMA_GGUF_QUANTIZER`, then run:

```sh
cargo test --manifest-path desktop/src-tauri/Cargo.toml --test optimization installed_ -- --ignored --nocapture
```

These tiny fixtures establish that the local tool path can execute; they do not establish support or quality for arbitrary downloaded models. Real app-version and hardware checks remain required before backup cleanup.

**Optimize media** is a separate review page for media centralization. Plans keep one persisted action graph, but each page shows its own models and actions. A warning exposes selections outside the workspace and execution is blocked until those unstarted actions are deselected. Scan previews save only the active workspace’s initial recommendation. Actual generation, media setup composition, derivation, and app sharing live on the image, video, and audio pages.

Shared text encoders remain visible in the LLM storage workflow even when classified as media assets. **Used by** lists include media setups that reference the same asset or exact underlying weight bytes. LLM conversions produce independent variants; they never rewrite encoder dependencies. Retirement is blocked while media consumers remain, and backup cleanup requires their setup generation validation as well as the existing per-app checks.
