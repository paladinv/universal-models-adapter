# Universal Models Adapter

A local model library for macOS and Windows, with an iOS 17+ and Android companion. It identifies byte-identical AI model files and gives compatible applications access to the same backing files. The desktop catalog handles GGUF, SafeTensors, and MLX model bundles. The mobile apps work with user-selected shared folders and pair with a desktop over LAN or a private VPN.

![Universal Models Adapter logo](assets/logo.png)

## Desktop workflow

1. Choose a dedicated central library folder. Use APFS on macOS or NTFS on Windows. The guided duplicate workflow prefers the same volume; **Optimize LLMs** also supports transfers between drives with verified copies and supported references.
2. Open **Overview → Find duplicate models**. Select detected app folders or add folders used by other apps. Results group byte-identical bundles, show which locations are on the library volume, and rank groups by estimated space recovered. Use **Scan folder** for a single model or **Models → Download model** for Hugging Face.
3. Quit affected apps before staging a migration. Open **Preview migration** to review the participating app paths, staging space, and estimated recovery. Staging links the original paths to verified central files and keeps the independent originals as recovery backups.
4. Reopen each affected app and generate a short response using the model at its original location. In **Migration history → Verify apps**, save the result for each app, then select **Release backups**. **Undo** restores independent copies when space permits. The central copy stays available.
5. Check **Disk space recovered** on Overview and the result in Migration history. Recovery is the allocated bytes released from the last hard links to the originals, minus the allocation of newly created shared payloads. Filesystem snapshots and cloned extents can affect the change in volume free space.
6. To connect another app, use the central model path directly or choose **Share with app**. Open **Models → Verify library** to see missing or changed library files and broken app references grouped by model. Use **Repair** next to a missing reference to rebuild it from the verified library file. The results also show paths that need attention before a repair can run.

### Optimize existing downloaded models

Open **Optimize LLMs** to scan LM Studio, Ollama, Unsloth, Hugging Face caches, and custom folders. App installation evidence is shown separately from model folders. Choose the scan roots, then select **Scan and suggest plan**.

The scan roots form a saved list shared with **Scan folders** and duplicate discovery. Add multiple folders, edit labels, deselect or remove entries; the list persists across launches. The **Use your models across apps** table suggests compatible sharing for unique models as well as duplicates and selects required centralization with each target. Actions show progress bars, with measured file progress when available and indeterminate progress for external tools that do not report a total.

The saved plan includes unique models, exact duplicates, existing central models, optional sharing actions, conversion presets, adapter merging, and isolated tool setup. Adjust action selections, destinations, target apps, and presets, then **Save adjustments**. The preview separates central staging, derived variants, temporary working space, and recovery available after backup cleanup. Existing shared backing files count once.

Select **Review and execute** after affected models finish saving and are unloaded. Plans preserve progress and support pause, resume, and source-reference rollback. Record actual inference in each affected app; test image or audio inputs for multimodal outputs. **Release recovery backups** remains a separate action. Originals stay by default; optional retirement applies only to eligible independent source exports after the derived variant is verified.

Use installed converters, or select isolated UMA-managed setup in the plan. Supported recipes include full-precision checkpoints to GGUF, GGUF quantization, Apple Silicon MLX variants, compatible multimodal conversion, and LoRA/IA3 adapter merging with the verified original base. Unsupported combinations show a blocked reason or tool error. Incomplete conversions can be retried or their working files discarded. [Details, limitations, and verification](docs/OPTIMIZATION.md).

### Image, video, and audio models

Open **Image models**, **Video models**, or **Audio models** for model weights, VAEs, LoRAs, encoders, audio components, and complete dependency setups. Scan and consolidate media assets through the existing migration and recovery workflows; download explicitly selected variants, share through native app folders or guided imports, and record actual generation evidence. Each media workspace filters its assets, setups, and history and preserves its own form draft. Media centralization uses **Optimize media**; the LLM pages exclude media assets. The media workspaces include local ComfyUI, A1111-compatible, and Diffusers generation connectors, setup-aware memory estimates, derived variants, and mobile setup export/import. The application capability list covers ComfyUI, Draw Things, A1111, InvokeAI, WanGP, Stability Matrix, Forge, SD.Next, SwarmUI, Diffusers, Stable Audio Tools, AudioCraft, ACE-Step, TTS-WebUI, and RVC. Automation and tested compatibility vary by app and model family. [Media workflows, capabilities, and verification limits](docs/MEDIA.md).

### Discover models

Open **Discover models** to browse popular Hugging Face repositories or search by model name or author. Filter by GGUF or SafeTensors/MLX and optionally display only comfortable memory fits. Results are ranked locally using the same RAM and VRAM estimates as the download preview. Use **Load more models** to include and rank more search results. Each repository highlights its lowest-memory variant in the best available fit category. **Inspect model** opens the existing download workflow with the repository, revision, and suggested variant selected.

### Compare models

In **Discover models**, select two to four repositories and choose **Compare selected**. Selections remain available while searching or browsing. Each column can switch to another complete variant of that repository. Compare download and weight sizes, quantization or declared precision, CPU RAM and GPU memory estimates, and format-based engine compatibility. GGUF quantization hints come from filenames, and checkpoint details use the pinned configuration where available. **Inspect model** carries the selected variant into the download workflow.

### Local model playground

Open **Playground**, select a central-library or recently scanned model, and choose a local runtime executable. GGUF chat uses the installed llama.cpp `llama-server` executable, including the sibling of a configured benchmark executable when available. SafeTensors and MLX models use the installed Transformers or MLX-LM Python environment. Choose CPU or GPU acceleration and a response token limit.

Enter a prompt and select **Send prompt** to stream responses as the local model generates them. Follow-up prompts include previous completed chat turns. **Stop response** cancels local generation, and **New chat** clears the current conversation. Chats are kept in the current app session for each selected model. Each reply runs in an isolated local process that is shut down after generation. The llama.cpp server listens only on a temporary, authenticated loopback endpoint.

### Inference benchmarks

Open **Benchmarks** and select a central-library or recently scanned model. For GGUF, select a local llama.cpp `llama-completion` executable. For MLX on Apple Silicon and SafeTensors, select a Python interpreter with `mlx-lm` or `torch` and `transformers` installed, respectively. Choose CPU or GPU acceleration and an output token count. The runtime runs a fixed short prompt in a new local process; completed results are recorded in the library catalog.

The report includes runtime loading time, measured tokens per second, peak process resident RAM, and elapsed time. On Apple Silicon it reports the process unified-memory footprint when available. MLX and CUDA allocator peaks are reported separately when provided by the runtime. Windows samples per-process dedicated GPU memory when its performance counters are available. Hardware and runtime support determine which memory counters are available. GPU inference can require more memory than the selected model's file size.

### Hardware compatibility

Before downloading, the selected model variant includes a memory estimate based on its published weight-file sizes. The preview compares estimated working memory with the detected system RAM and individual graphics adapters, leaving room for the system. Apple Silicon unified memory is one shared pool. On systems with dedicated graphics memory, the GPU fit uses dedicated VRAM separately from RAM. Estimates assume short-context inference at the downloaded precision. Engine support, context size, memory availability, and speed depend on the runtime. Open **Settings → Device memory** to check the detected hardware independently.

### Downloads & Activity

Open **Downloads & Activity** to see transfer progress, the current file, and how many files have been verified. If the app closes during a download, reopen the same library and select **Retry download**. The retry uses the original revision, rechecks completed files on disk, and resumes partial files when their final checksum can be verified. Enter a new access token when prompted for a gated repository.

### Engine compatibility

A candidate format still needs a compatible model architecture, quantization, runtime, and operating system. Verify real inference before releasing a backup. GGUF, generic SafeTensors, and MLX-optimized checkpoints may represent the same model but have different weights. They remain separate when their bytes differ.

| Engine | Use with the central library |
| --- | --- |
| LM Studio | Link a compatible GGUF or Apple Silicon MLX bundle into the expected model layout, or use LM Studio’s linked import. Verify the model loads after restarting the app. [LM Studio documentation](https://lmstudio.ai/docs/cli/local-models/import) |
| Ollama | Migrate an existing compatible GGUF blob in place to preserve the original digest path and manifest. A new tag still requires Ollama’s normal import. Measure its storage before consolidating any exact duplicate. [Ollama import documentation](https://docs.ollama.com/import) |
| llama.cpp and KoboldCpp | Open the central GGUF weight path, including any required shards and projector files. [llama.cpp model documentation](https://github.com/ggml-org/llama.cpp/blob/master/docs/models.md), [KoboldCpp](https://github.com/LostRuins/koboldcpp) |
| vLLM and Transformers | Point a supported runtime at the complete SafeTensors checkpoint. vLLM GGUF requires a compatible runtime, configuration and tokenizer. Windows setups may need a Linux filesystem or WSL2 path mapping. [vLLM GGUF documentation](https://docs.vllm.ai/en/v0.35.0/features/quantization/gguf/) |
| MLX-LM | Open the complete MLX checkpoint on a compatible runtime. Use Apple Silicon to verify sharing with LM Studio. [MLX-LM](https://github.com/ml-explore/mlx-lm) |
| Unsloth Desktop and Studio | Add the library's `models` subfolder under **On Device → Custom folders**. GGUF and compatible SafeTensors are candidates; MLX depends on Apple Silicon and the runtime. Use **Unsloth checkpoints** for training artifacts. [Unsloth integration guide](docs/UNSLOTH.md) |

The linked Ollama/LM Studio bridges demonstrate existing approaches to link-based sharing and import. This project adds a central catalog, cross-engine workflows, verification, and recovery. [Ollama and LM Studio bridge](https://github.com/eelbaz/ollama-lmstudio-bridge), [Ollama to LM Studio symlinks](https://github.com/qaribhaider/ollama-to-lmstudio-symlinks), [LM Studio to Ollama import walkthrough](https://aravinda89.github.io/import-lm-studio-models-into-ollama/)

### Unsloth checkpoints and adapters

Open **Unsloth checkpoints** to register local workspaces, inspect training artifacts, and capture completed saves into independent archives. Checkpoints retain full training state and supplied run configuration/provenance. Restore a separate working copy and test actual training resume before enabling automatic capture for that run/runtime/base combination. The optional helper supports cooperative completed-save boundaries; other environments use guided verified saves. Retention keeps the latest three snapshots per run plus pinned snapshots and leaves training originals unchanged. See [setup, WSL paths, helper installation, and validation limits](docs/UNSLOTH.md).


## Mobile and desktop pairing

Choose a shared library folder using iOS Files or Android’s Storage Access Framework. **Import GGUF file** accepts a single standalone weight. **Import bundle folder** preserves the layout of split GGUF and SafeTensors or MLX checkpoints, including shard indexes, configuration, tokenizer files, and projector files. The app checks the bundle before publishing it. A destination provider must support creating and renaming staged documents. Export a checkpoint as ordinary files before importing a Hugging Face cache snapshot that contains symbolic links.

Use **Download from Hugging Face** to inspect an owner/model repository, enter an optional access token, select a variant, and review its pinned revision and license. The app checks published sizes and SHA-256 hashes when available, then verifies bytes read back from the library. Retry the same revision and variant to reuse finished weights with a published hash. An interrupted file starts again. Hidden staging folders stay outside the visible model list; a complete verified bundle becomes visible after publication. Open a model from another app with its document picker, or use **Open with compatible app** on Android. A consumer that imports its own copy uses additional storage.

In the desktop app, open **Settings → Desktop companion** and enter a private interface address such as `192.168.1.20:8443`. Select a TLS certificate chain and private key in PEM format. The certificate must be trusted by the phone and match the hostname or IP used in its HTTPS URL. For a private VPN, use the endpoint’s private address and a certificate matching it. Use your own trusted private CA or other trusted certificate. Keep its private key on the desktop.

Enter the HTTPS endpoint and short-lived pairing code in the mobile app. The phone can view desktop models and request actions on existing migration jobs. Review and approve the request on the desktop. Stopping the endpoint clears active pairings, and **Revoke devices** revokes them immediately. The app binds to an explicitly selected private address. Pairing uses no cloud relay.

## Build locally

Build scripts place generated artifacts under `.build/`. Keep caches, temporary files and logs within the workspace.

| Target | Command or project |
| --- | --- |
| macOS | `./scripts/build-macos.sh` with Rust (tested with 1.94.1) and Xcode command-line tools. Open `.build/products/Universal Models Adapter.app` after building. |
| Windows | `powershell -File scripts\build-windows.ps1` on Windows with Rust MSVC, Visual Studio Build Tools, Node.js/npm and WebView2. The installer is copied to `.build\products\windows-x64`. Use `-Architecture arm64` for ARM64 or `-IncludeMsi` to also produce an MSI. |
| iOS | `./scripts/build-ios.sh` for an unsigned simulator build, or open `mobile/ios/UniversalModelsAdapter.xcodeproj` in Xcode. Select a signing team for device builds. |
| Android | Set `JAVA_HOME` to JDK 17 and `ANDROID_HOME` to an installed Android SDK with platform 35. Run `./mobile/android/gradlew :app:assembleDebug` or open `mobile/android` in Android Studio. Minimum API 26. |

The Apple builds include `PrivacyInfo.xcprivacy` manifests. The iOS manifest declares app-only preferences and metadata access for user-selected documents. Review a signed archive’s privacy report and store disclosures before submission. [Apple privacy manifest documentation](https://developer.apple.com/documentation/BundleResources/privacy-manifest-files)

The Windows setup executable installs for the current user and registers an uninstaller under **Settings → Apps → Installed apps**. Uninstalling removes the application; the model library and migration files in the folders you selected remain on disk. The installer downloads the WebView2 bootstrapper if the runtime is missing. Builds are unsigned unless signing is configured. MSI builds additionally require the Windows VBSCRIPT optional feature.

## QA and development

- [Product plan and suggested improvements](docs/PLAN.md)
- [39 use cases and 48 functional QA scenarios](docs/QA.md)
- [Verification results, coverage and environment blockers](docs/QA-RESULTS.md)
- `./scripts/test-workflows.sh` exercises real files, hard-link identity, migrations, recovery, and format validation in isolated workspace fixtures.

## License

Project code and original assets are available under the [MIT and No Claude License](LICENSE). This is a custom license based on MIT, with an additional condition on supplying the project to Anthropic’s Claude models or using it for their training, fine-tuning, or evaluation.

Third-party dependencies retain their own licenses. The included Gradle wrapper carries its Apache 2.0 license in `META-INF/LICENSE`.

Language-model storage and media generation stay separate in the UI while sharing encoder weights. Media setups can bind an existing central language model as a text encoder with explicit revision/tokenizer/precision compatibility evidence. LLM inventory and optimization show dependent setups, and recovery cleanup waits for their generation checks. [Shared encoder dependencies](docs/MEDIA.md#shared-language-and-text-encoding-weights).
