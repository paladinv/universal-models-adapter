# Universal Models Adapter

A local model library for macOS and Windows, with an iOS 17+ and Android companion. It identifies byte-identical AI model files and gives compatible applications access to the same backing files. The desktop catalog handles GGUF, SafeTensors, and MLX model bundles. The mobile apps work with user-selected shared folders and pair with a desktop over LAN or a private VPN.

![Universal Models Adapter logo](assets/logo.png)

## Desktop workflow

1. Choose a dedicated central library folder on a filesystem that supports hard links. Use APFS on macOS or NTFS on Windows for migration within a single volume.
2. Quit applications that may write or replace the model files. Scan a model folder, a supported application’s existing folder, or a Hugging Face cache root. For a new download, open **Models → Download model** and inspect the repository, immutable revision, files, sizes, and license.
3. Select **Preview** on a discovered model. Review the staging requirement and estimated duplicate space eligible for reclaim. Approve the migration to link the original paths to verified central files while retaining recoverable originals.
4. Open each affected application and generate a response with the model. Confirm successful inference in **Migration history** to release the originals. **Undo** restores independent copies when space permits. The central copy stays available.
5. To connect another application, use the central file or bundle path directly. For a compatible engine model folder, **Share with app** creates a managed reference. Use **Verify library** to check file integrity and **Repair / resume** to rebuild a missing managed reference.

### Engine compatibility

A candidate format still needs a compatible model architecture, quantization, runtime, and operating system. Verify real inference before releasing a backup. GGUF, generic SafeTensors, and MLX-optimized checkpoints may represent the same model but have different weights. They remain separate when their bytes differ.

| Engine | Use with the central library |
| --- | --- |
| LM Studio | Link a compatible GGUF or Apple Silicon MLX bundle into the expected model layout, or use LM Studio’s linked import. Verify the model loads after restarting the app. [LM Studio documentation](https://lmstudio.ai/docs/cli/local-models/import) |
| Ollama | Migrate an existing compatible GGUF blob in place to preserve the original digest path and manifest. A new tag still requires Ollama’s normal import. Measure its storage before consolidating any exact duplicate. [Ollama import documentation](https://docs.ollama.com/import) |
| llama.cpp and KoboldCpp | Open the central GGUF weight path, including any required shards and projector files. [llama.cpp model documentation](https://github.com/ggml-org/llama.cpp/blob/master/docs/models.md), [KoboldCpp](https://github.com/LostRuins/koboldcpp) |
| vLLM and Transformers | Point a supported runtime at the complete SafeTensors checkpoint. vLLM GGUF requires a compatible runtime, configuration and tokenizer. Windows setups may need a Linux filesystem or WSL2 path mapping. [vLLM GGUF documentation](https://docs.vllm.ai/en/v0.35.0/features/quantization/gguf/) |
| MLX-LM | Open the complete MLX checkpoint on a compatible runtime. Use Apple Silicon to verify sharing with LM Studio. [MLX-LM](https://github.com/ml-explore/mlx-lm) |

The linked Ollama/LM Studio bridges demonstrate existing approaches to link-based sharing and import. This project adds a central catalog, cross-engine workflows, verification, and recovery. [Ollama and LM Studio bridge](https://github.com/eelbaz/ollama-lmstudio-bridge), [Ollama to LM Studio symlinks](https://github.com/qaribhaider/ollama-to-lmstudio-symlinks), [LM Studio to Ollama import walkthrough](https://aravinda89.github.io/import-lm-studio-models-into-ollama/)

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
| Windows | `powershell -File scripts\build-windows.ps1` on Windows with Rust MSVC, Visual Studio Build Tools and WebView2. The executable is `.build\rust\debug\uma.exe`. |
| iOS | `./scripts/build-ios.sh` for an unsigned simulator build, or open `mobile/ios/UniversalModelsAdapter.xcodeproj` in Xcode. Select a signing team for device builds. |
| Android | Set `JAVA_HOME` to JDK 17 and `ANDROID_HOME` to an installed Android SDK with platform 35. Run `./mobile/android/gradlew :app:assembleDebug` or open `mobile/android` in Android Studio. Minimum API 26. |

The Apple builds include `PrivacyInfo.xcprivacy` manifests. The iOS manifest declares app-only preferences and metadata access for user-selected documents. Review a signed archive’s privacy report and store disclosures before submission. [Apple privacy manifest documentation](https://developer.apple.com/documentation/BundleResources/privacy-manifest-files)

## QA and development

- [Product plan and suggested improvements](docs/PLAN.md)
- [39 use cases and 48 functional QA scenarios](docs/QA.md)
- [Verification results, coverage and environment blockers](docs/QA-RESULTS.md)
- `./scripts/test-workflows.sh` exercises real files, hard-link identity, migrations, recovery, and format validation in isolated workspace fixtures.

## License

Project code and original assets are available under the [MIT and No Claude License](LICENSE). This is a custom license based on MIT, with an additional condition on supplying the project to Anthropic’s Claude models or using it for their training, fine-tuning, or evaluation.

Third-party dependencies retain their own licenses. The included Gradle wrapper carries its Apache 2.0 license in `META-INF/LICENSE`.
