# Unsloth Desktop and Studio

For image, video, and audio assets, use **Media models → Share with app → Unsloth Desktop / Studio** for native path-selection guidance. Keep the selected backend's required weights, VAE, encoders/codecs, and LoRAs together in a setup, then record the installed version and an actual generation result through **Record app validation**. This is guided integration; direct automated Unsloth media generation is not implemented. See the [media guide](MEDIA.md).

UMA can discover compatible Unsloth model folders, share inference models through guided folder setup, and keep independent archives of training checkpoints, adapters, and exports. The desktop integration targets macOS and Windows, including Studio in local WSL. Windows/WSL and specific Unsloth Desktop/Studio releases still require validation on those environments.

## Share inference models

1. Choose a central library and scan or download a compatible model in UMA.
2. Open **AI applications → Unsloth Desktop / Studio → Folder setup**.
3. In Unsloth's model picker, open **On Device → Custom folders** and add the library's `models` subfolder, or a model folder prepared with **Share with app**.
4. Load the model and run a short prompt before releasing migration backups.

GGUF and compatible complete SafeTensors checkpoints are candidates. MLX support is conditional on Apple Silicon and the installed runtime. Architecture, precision, quantization, and runtime versions still matter. Training outputs must use a separate destination; never train by writing into shared inference files.

Cache discovery checks `HF_HUB_CACHE`, then `HF_HOME/hub`, then `XDG_CACHE_HOME/huggingface/hub`, with `~/.cache/huggingface/hub` as the default. Unsloth workspace suggestions check `UNSLOTH_STUDIO_HOME`, `STUDIO_HOME`, and `UNSLOTH_HOME/studio`, then `~/.unsloth/studio`. Portable installations and per-account workspaces may need explicit folder selection. Duplicate discovery can show multiple Unsloth roots and preserves the app labels when several engines use the same cache.

## Archive a verified save

1. Open **Unsloth checkpoints**, choose a central library, and **Add workspace**. Select the parent containing the run/checkpoint or export folders. Workspace boundaries must not overlap each other or the central library.
2. Use **Inspect artifacts** to list checkpoints, adapters, and model/export folders. Folder existence or quiet modification times do not establish that saving finished.
3. In Unsloth, complete **Stop and Save**, or finish saving an adapter/export. Keep writers and checkpoint rotation stopped during the copy.
4. Choose **Capture saved artifact**. Supply its path relative to the workspace, the original run ID, base-model reference/revision, runtime version, and exported run configuration/provenance as a JSON object. Confirm that saving has finished.
5. UMA copies every regular checkpoint file, including optimizer, scheduler, RNG, hidden files, and other training state. It checks hashes and the source inventory, then publishes the archive. Symbolic links and special files are rejected; export ordinary files first.

A run context should include the original Unsloth run record/configuration and resource provenance needed to reconstruct the run. UMA preserves this supplied context without editing Unsloth's database. Include no access tokens or other credentials. A minimal context shape is:

```json
{
  "training_config": {"model_name": "owner/model", "max_steps": 1000},
  "original_run": {"id": "original-run-id", "output_dir": "original-runtime-path"}
}
```

This is an example shape, not a substitute for the actual complete run configuration. An adapter's recorded base reference must match `adapter_config.json`. A matching name does not prove the original base revision is available. Missing/unknown dependency identity stays unresolved; UMA never selects a replacement automatically.

Checkpoint completeness checks recognize ordinary Torch weights/shard indexes with optimizer, scheduler, RNG and trainer state, and MLX adapter/optimizer SafeTensors layouts. Unsupported distributed layouts fail closed. These checks preserve files; they do not execute pickles or establish that a runtime can resume them. Inference-only adapters and standalone exports remain distinct from resumable training checkpoints.

## Capture checkpoints during active training

The optional helper is [helpers/uma_unsloth.py](../helpers/uma_unsloth.py). **Setup guide → Save optional Python helper** exports the same script from the packaged desktop app; an existing script is never overwritten.

Add it only to a training script you control. UMA does not patch Unsloth Desktop/Studio or rely on a private API. For a synchronous, single-process Transformers Trainer save, add the callback before training:

```python
from uma_unsloth import make_callback

trainer.add_callback(make_callback(
    workspace="/absolute/runtime/path/to/registered/workspace",
    run_id="original-run-id",
    base_model={"reference": "owner/model", "revision": "exact-original-commit"},
    run_context={"original_run": exported_run_record,
                 "training_config": exported_training_configuration},
))
```

The callback captures `TrainingArguments` as additional context, omitting common credential fields. It runs at `on_save`, holds the writer while UMA copies the completed checkpoint, and allows training to continue after acknowledgement. Do not use it with asynchronous/background saves, model-only saves, or distributed trainers. Other runtimes can call `publish_completed` only from a verified completed-save boundary while holding **all** writers and checkpoint rotation. A filesystem watcher or process suspension cannot supply that guarantee.

To enable automatic capture:

1. Keep UMA open and choose **Capture next save** before the next checkpoint save.
2. Let the helper publish the completed checkpoint and wait for UMA's receipt.
3. Restore the captured archive, advance real training, and **Record resume test** with the runtime/version, later step, and observed result.
4. Turn automatic capture on. It applies only to the tested workspace, run ID, runtime metadata and base-model metadata. A changed combination needs another test. Qualification records survive normal snapshot retention.

Manual **Capture next save** works without qualifying a runtime first. Automatic capture does not. If the app closes or cannot finish before the helper deadline, the request is withdrawn; capture is not assumed successful. The helper defaults to a one-hour wait, configurable for large checkpoints. UMA refuses publication near an expired deadline. A missing or unsupported completion signal requires the guided verified-save fallback.

Stock Desktop/Studio builds may not expose a way to install the callback. In that case use the verified-save workflow. This release does not claim universal uninterrupted capture across Unsloth releases.

## Retention, verification, and restore

- Archives live under the central library's `.unsloth-snapshots` folder and are separate from its inference catalog. Sources are never hard-linked into archives.
- Retention keeps the latest three snapshots per registered workspace/run plus all pinned snapshots. It removes older unpinned UMA archives only after a verified new capture. It never prunes Unsloth originals. Unpinning takes effect on the next successful capture.
- **Verify archive** checks the manifest and all archived files. Altered archives are preserved for attention rather than automatically removed.
- **Restore working copy** requires an empty folder outside the library and registered training workspaces. It writes independent, writable files plus `uma-restore.json` and `RESTORE.md`. Existing runs are never overwritten.
- Resolve the exact base model and compatible runtime before resuming. For a controlled training script, use the runtime's explicit checkpoint-resume option. Unsloth's normal UI also requires an eligible original run record and output workspace; restoring files alone does not recreate that record. Use the original supported run flow or the exported script/configuration.
- A recorded resume result is the user's observation for that archive/runtime. It is not an automatic certification of another version. Interrupted staging copies and uncataloged published archives are preserved and reported for recovery.

For WSL, select its Windows-accessible workspace path in UMA and pass the corresponding Linux path to the helper inside that same distribution. The protocol uses relative checkpoint paths. UMA preserves historical runtime paths and does not invent a drive/distro mapping, move run databases, or assume cross-filesystem copies are atomic.

## Validation

Run the filesystem and helper protocol checks:

```sh
CARGO_HOME="$PWD/.build/cargo" CARGO_TARGET_DIR="$PWD/.build/rust" \
  cargo test --locked --manifest-path desktop/src-tauri/Cargo.toml --test unsloth
```

The suite covers independent full-tree capture/restore, retention and pinning, corrupt archive preservation, expired/changed requests, traversal/symlinks, inference-migration exclusion, automatic qualification, and an actual Python-helper/Rust-consumer file handshake. Its structural fixtures do not claim model inference.

An optional offline training test uses a tiny randomly initialized GPT-2 model, with no downloaded weights or dataset:

```sh
UMA_TRAINING_PYTHON=/path/to/existing/python \
CARGO_HOME="$PWD/.build/cargo" CARGO_TARGET_DIR="$PWD/.build/rust" \
  cargo test --locked --manifest-path desktop/src-tauri/Cargo.toml --test unsloth \
  real_training_advances_identically_after_archive_restore -- --ignored --nocapture
```

It needs PyTorch, Transformers, and SafeTensors. It archives after step one, restores the weights/optimizer/scheduler/RNG, and verifies that step two has exactly the same loss and model weights as uninterrupted training. This passed locally with PyTorch 2.16.0 and Transformers 4.57.6. It validates the archive mechanism, not Unsloth's private run database, Studio UI resume eligibility, Windows/WSL, or arbitrary callback installations. macOS sandbox restrictions may prevent the CPU runtime or Chromium QA from launching.

Browser/IPC tests are in [qa/unsloth-ui.mjs](../qa/unsloth-ui.mjs). They exercise workspace setup, capture controls, qualification errors, pinning, verification, restore, resume recording, helper export, and escaped metadata. They use controlled replies; the Rust suite checks real files.

References: [Unsloth Desktop](https://unsloth.ai/docs/desktop), [local model folders](https://unsloth.ai/docs/new/studio/chat#using-old-existing-gguf-models), [exports](https://unsloth.ai/docs/new/studio/export), [resume eligibility implementation](https://github.com/unslothai/unsloth/blob/main/studio/backend/core/training/resume.py). Internal APIs are implementation evidence, not a stable integration contract.
