# Image, video, and audio models

Open **Image models**, **Video models**, or **Audio models** for the corresponding assets, complete setups, sharing, generation, and history. Each workspace keeps its own setup selection and form draft, and shows relevant controls: image dimensions and batch size, video frames, or audio duration. Shared setup components such as VAEs and text encoders remain available when needed.

**LLM models**, **Optimize LLMs**, the language playground, and language benchmarks exclude media assets. **Optimize media** reviews media centralization separately. Mixed saved optimization selections must be restricted to the current workspace before execution; a hidden selection cannot silently run. Overview, downloads/activity, migration history, library health, and settings remain shared library tools.

## Add assets and create a setup

1. Choose a central library and scan your model folders. Portable installations and custom model directories can be added manually. Known model folders are evidence of storage; the app reports installation evidence separately.
2. Preview and stage centralization in the media workspace’s discovered assets or **Optimize media**. Original paths and recovery backups use the existing migration workflow. A format or filename hint is not verified application compatibility.
3. In the appropriate media workspace, select **Create setup**. The modality is fixed to that workspace; enter the base family; select the weights or pipeline and its components. Confirm the family and required dependencies against model documentation or a working application configuration.
4. Resolve missing components through **Download components** or another folder scan. Downloads use explicit file selection at a pinned Hugging Face revision. Choose one precision/variant and all necessary configs, tokenizers, indexes, encoders, VAEs, and other dependencies.
5. Share assets with compatible applications and generate a small sample before recording validation or releasing migration backups.

The catalog recognizes standalone SafeTensors, complete indexed SafeTensors components, GGUF, PyTorch checkpoint containers (`.ckpt`, `.pt`, `.pth`, `.bin`), ONNX candidates, native Draw Things SQLite checkpoints, and complete Diffusers pipelines. Container checks never deserialize PyTorch checkpoints. ONNX and native/checkpoint container recognition does not establish loader support. Training-state folders retain the existing Unsloth archive rules; completed media LoRA exports are handled separately when identified.

Assets have a modality, component role, candidate model family, and evidence. Uncertain identities stay unverified. VAEs, LoRAs, text encoders, conditioning/control models, embeddings, upscalers, audio codecs, vocoders, and feature encoders can be reused in setups. Exact backing bytes count once in setup storage totals.

Comfy Desktop discovery reads its installation list and per-instance model search-path YAML, including shared model directories and multiline role paths. Standalone ComfyUI's `extra_model_paths.yaml` is also read when found beside a discovered models directory. These configuration files remain unchanged. macOS privacy controls may prevent access to app containers even when the application itself is detected; select an accessible exported model folder or grant the host app the required Files and Folders/Full Disk Access permission.

A Diffusers pipeline is cataloged as one layout-preserving bundle, with its internal files stored through the existing content store. Scan a component subfolder separately when you want to manage that component as an individual asset. Incomplete shard indexes and missing pipeline components block publication. Optional components are optional only when the selected workflow does not require them.

## Application capabilities

Use **Edit identity** to correct a central asset's role, modality, or base family when filename hints are incomplete. A correction requires documentation or working-setup evidence and is labeled user-confirmed. It changes catalog metadata without changing the weights or automatically verifying an application.

| Application | Integration | Generation in UMA |
| --- | --- | --- |
| ComfyUI | References in an explicitly selected role folder; existing search-path configuration stays intact | Local API workflow |
| Draw Things | Guided native import or native models-directory configuration; native representations stay distinct | Guided app validation |
| A1111, Forge, SD.Next | References in supported role directories | Local A1111-compatible image API |
| InvokeAI | Guided Model Manager registration/in-place import | Guided app validation |
| WanGP | Supported weights/LoRA folders; preserve phase models, model definitions, and LoRA preset configuration | Guided app validation |
| Stability Matrix | Discover and reuse its existing shared library ownership | Validate in its consuming application |
| SwarmUI | Supported role folders or guided ModelRoot configuration | Guided validation, or an explicitly connected ComfyUI backend |
| Diffusers | Complete local pipeline paths | Installed Python environment |
| Unsloth Desktop / Studio | Guided custom-folder/native model selection; preserve backend-specific weights, VAEs, encoders/codecs, and LoRAs | Guided image/video/audio validation; record installed version and actual output |
| Stable Audio Tools | Guided checkpoint/config/pretransform paths | Guided app validation |
| AudioCraft | Guided cache, model, and codec paths | Guided app validation |
| ACE-Step | Guided checkpoint and dependency paths | Guided app validation |
| TTS-WebUI | Guided backend-specific model paths | Record backend and version |
| RVC | Weight folder references; retain matching index and feature/pitch models | Guided app validation |

**Share with app** previews references only for supported role mappings. For managed registries or an unmapped role, it shows the native steps and central path. Existing target files are not replaced. Managed references can be detached or repaired from the media workspace’s **app references**. No profile claims verified compatibility with every model family or extension.

**Record app validation** requires the installed application version and an actual generation result/output location. Guided records are labeled separately from automated measurements. These notes complement the existing per-migration app verification; they do not automatically release backups.

Unsloth's [desktop documentation](https://unsloth.ai/docs/desktop) describes local image, video, and audio generation. Select the backend and formats supported by your installed release; a shared path alone does not establish compatibility. UMA's existing [Unsloth checkpoint workflow](UNSLOTH.md) handles training-state archives and independent restore. Media sharing does not modify Unsloth's managed catalog or turn training checkpoints into inference exports.

## Generation and measurements

Choose a saved setup, runtime, and acceleration, then enter the generation parameters. Models and their files are verified before execution. Outputs, setup snapshots, parameters, errors, timing, and available measurements are saved in the library's `media-output` directory and catalog. History supports preview/playback and restoring parameters for a reviewed retry. Large outputs above the 64 MiB inline preview limit remain available at their displayed paths.

- **Diffusers:** use a complete supported local pipeline and a Python environment with PyTorch, Diffusers, Transformers, Accelerate, Pillow, and the pipeline's dependencies. Compatible standalone LoRAs can be added to a pipeline. Separate replacement VAE/encoder components need an explicit native application workflow. Image batches are supported; this video/audio worker exports one sample per job. Model loading is offline. Unsupported pipeline arguments or dependencies produce a recorded runtime error.
- **ComfyUI:** enter a loopback endpoint and paste an API-format workflow. The workflow's node values define the actual prompt, sampler, size, frames, and duration; form values do not rewrite custom graphs. Required setup weight filenames must appear in recognized loader inputs. Custom loaders without recognized filename bindings use guided validation. UMA saves the executed workflow and returned history. Existing app filenames and workflow references are preserved.
- **A1111-compatible API:** enable the application's local API. It must advertise the selected checkpoint's exact SHA-256 hash. The connector handles image generation from a single checkpoint; separate VAEs, encoders, and LoRAs use an explicit ComfyUI workflow or guided app validation. Python decodes returned images. Changes to the checkpoint selection use the API's restore-afterwards setting.

Diffusers cancellation terminates its isolated local process. ComfyUI cancellation removes this queued prompt and stops tracking; an already active prompt may finish in ComfyUI. A1111 has a global interruption API rather than a per-client cancel, so UMA waits for its submitted job and records cancellation intent. It does not globally interrupt other clients.

Diffusers records runtime version, loading time, generation time, actual output throughput, process peak RSS where available, and CUDA allocator peak where available. API connectors preserve server metadata and timing; they do not invent missing memory or runtime-version counters. Actual image/video/audio compatibility still needs validation with the selected application and model family.

**Estimate memory** uses complete setup weight sizes and generation dimensions, frames, duration, batch, offloading, and tiling. It shows a low-confidence working-memory range alongside device RAM/VRAM. The range is a planning aid rather than a fit guarantee; it does not measure free memory or predict every architecture's activations.

## Isolated tools and derived variants

**Set up isolated runtime** creates a virtual environment under `tools/media-diffusers` in the selected library. It installs Diffusers 0.44.0 and related packages, leaves existing app environments intact, and records resolved versions and setup logs. Downloads can require several GB. A platform-specific CUDA build or optional backend can instead be supplied through an existing Python environment. Canceled setup can be retried in the same isolated environment.

**Create optimized variant** supports:

- FP16 and BF16 SafeTensors or complete Diffusers pipeline variants.
- Compatible Diffusers pipeline LoRA fusion, with safe-fusing checks and an independent output reload.
- INT8 and NF4 FLUX transformer quantization for complete FLUX pipelines in a compatible CUDA/bitsandbytes environment. Other components retain their own precision. Install bitsandbytes in that selected environment; it is not installed automatically on unsupported hardware.

Recipes never replace the source. Outputs are structurally validated, hashed into independent catalog assets, and marked **awaiting validation**. Provenance records the source setup, recipe, and job. Generation quality, quantization hardware support, and arbitrary model-family conversions are not guaranteed. Failed/canceled working files and logs stay in the job directory. **Discard derivation working copy** removes only a finished derivation's temporary output; it preserves central assets, source models, and logs.

## Mobile

**Export complete setup** creates a separate folder with copied, hash-verified component files and `uma-setup.json`. It requires a destination outside the central library and preserves each component's layout. Import that folder through iOS or Android's existing **Import bundle folder** workflow.

Mobile validators accept standalone media weights, complete shard sets, pipeline layouts, and setup manifests. A manifest with a missing required component fails validation. Both platforms offer explicit media component selection for Hugging Face downloads. Local lists show media files and setup manifests; the paired desktop view includes media identities, setup completeness, and generation/validation states. Consumers that import their own copy still use additional storage.

Generation runs through supported desktop applications in this workflow. FLORA and other cloud generation integrations remain deferred.

## Verification

For a read-only scan using the same core scanner, run `cargo run --release --manifest-path desktop/src-tauri/Cargo.toml --example media-scan -- /path/to/models`. The JSON report includes application discovery, model identities, sizes, SHA-256 hashes, warnings, and access errors. With no folder arguments, it scans the existing discovered media folders. Use an optimized build when hashing large libraries.

`desktop/src-tauri/tests/media.rs` covers recognition, component/shard completeness, migration and references, rollback, dependency/family checks, independent setup export, explicit variant downloads, estimates, and validation records. `qa/media-ui.mjs` exercises the desktop UI with synthetic IPC fixtures. Swift and Kotlin validator fixtures include standalone components and missing manifest dependencies.

The opt-in `installed_diffusers_generates_and_derives_from_shared_pipeline` test runs a real local worker and FP16 recipe. `qa/media-pipeline.py` creates the tiny random-weight image pipeline used for that check; it fetches no pretrained model weights. This establishes worker execution, not production image quality or acceptance of every listed app. Follow-up random-weight video/audio and LoRA fusion checks passed; see QA-RESULTS.md. Production models, CUDA quantization, and each third-party app/version still require their own acceptance evidence.

## Shared language and text-encoding weights

A media setup can reference an existing central language model with the `text_encoder` component role. This is a dependency on the same asset, not a copy or a change to its chat/media classification. Dedicated CLIP/T5-style encoder assets also appear in the LLM storage workflow, without being offered automatically to chat or benchmark runtimes. Image, video, and audio generation controls remain in their own workspaces.

Each encoder binding requires evidence describing the exact revision, tokenizer/configuration, supported format/precision, and target workflow. A successful chat prompt or a matching model name does not establish encoder compatibility. Changing a binding invalidates the setup's prior generation evidence. Complete encoder/tokenizer/config bundles remain intact, and different quantizations/precisions stay separate variants. Separate-encoder setups use explicit workflows or guided native validation; the application does not silently substitute a chat model or quantized output into a Diffusers pipeline.

The catalog exposes setup dependency edges, including aliases sharing exact weight bytes. The LLM inventory and optimization review show **Used by** setup lists and links back to their media workspace. Bound language models can use **Share encoder with media app** for native role-folder references or guided local-path integration. Physical payload hashing remains independent of UI classification; one weight object can serve several bundles and setups.

Backup release requires both the existing source-app checks and generation validation for every dependent setup. Source retirement is blocked while a setup still references those weights; first explicitly rebind the setup to an appropriate replacement and validate it. Referencing a model as a text encoder does not authorize automatic cleanup, source replacement, new app-managed imports, or later-batch execution.
