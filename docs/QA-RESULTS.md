# Verification results

## Media model operations

The media expansion adds the **Media models** workspace and the [media capability guide](MEDIA.md). Verification for this change:

| Check | Result |
| --- | --- |
| Rust regression suite | 66 default tests passed, including 12 media tests. Optional runtime and socket tests remain explicitly gated. |
| Real Diffusers worker | A tiny locally constructed random-weight Stable Diffusion pipeline generated a PNG through the Rust worker. FP16 derivation reloaded and published independent catalog assets, and source hashes remained unchanged. Diffusers 0.44.0, Transformers 5.27.1, and PyTorch 2.16.0 were used. No pretrained model weights were downloaded. |
| Desktop browser checks | Existing desktop workflow checks passed. `qa/media-ui.mjs` passed setup composition, preserved form inputs, memory estimates, generation/history, output preview, folder sharing, guided validation, and explicit download selection using synthetic IPC fixtures. |
| macOS | Rebuilt the local app bundle with the desktop feature and refreshed its development signature. |
| Windows | Cross-platform `cargo-xwin check` passed for x86_64-pc-windows-msvc with desktop features. This is a compile check, not Windows/WebView2/NTFS acceptance. |
| iOS | Simulator-SDK build and Swift bundle fixtures passed, including standalone VAE and missing setup-component checks. A running simulator/device acceptance test remains open. |
| Android | Kotlin compilation, validator fixtures, DEX packaging, and debug APK signature/manifest verification passed. JVM JSON fixtures require a real `org.json` test jar before `android.jar` on the runtime classpath; Android's SDK jar contains stub implementations. Physical device acceptance remains open. |

Actual third-party app/version acceptance remains unverified unless recorded by the user. ComfyUI and A1111-compatible HTTP connectors were exercised through UI fixtures, not installed production servers. Tiny random-weight video/audio inference and LoRA fusion subsequently passed the runtime checks below. Production models and CUDA INT8/NF4 quantization still need their own installed-runtime runs. Profiles deliberately distinguish guided validation from automated measurements; FLORA/cloud connectors remain deferred.

The opt-in real worker check is `installed_diffusers_generates_and_derives_from_shared_pipeline` in `desktop/src-tauri/tests/media.rs`. Set `UMA_MEDIA_PYTHON` and `UMA_MEDIA_PIPELINE` to an existing compatible environment and local fixture, then run the test with `--ignored`. `qa/media-pipeline.py` creates a random-weight fixture with Diffusers 0.44 and Transformers 5; it does not fetch pretrained weights. Browser screenshots are written under `.build/output/playwright`.

## Existing workflow verification

The [functional QA specification](QA.md) is the release test matrix. The following results cover this workspace build. Most filesystem fixtures use synthetic model headers and weight bytes. The separate real-engine workflow uses a public GGUF model and two pinned inference engines.

| Evidence | Result |
| --- | --- |
| macOS desktop | Rust/Tauri compiled and produced the local Apple Silicon `.app` bundle. Its Info.plist and bundled privacy manifest passed `plutil` validation. The interactive native launch check timed out. A separate Chromium test exercised the actual frontend with controlled IPC responses, including onboarding, discovery, preview, verification gating, cleanup, undo, and settings. |
| iOS 17+ source target | Unsigned iOS Simulator build succeeded with the workspace-scoped script. The built app contains `PrivacyInfo.xcprivacy` and the app icon. Real-device file provider, pairing, and store validation remain open. |
| Model identity and allocation (Q03–Q06) | Workspace fixtures verified read-only discovery, identical hashes, distinct same-name files, and real hard-link identity. Two physically allocated test files totaled 2,105,344 bytes before consolidation. The shared inode occupied 1,052,672 bytes afterward, with four references. |
| Checkpoint handling (Q11, Q12, Q15, Q24) | Fixture checks passed for split GGUF, sharded SafeTensors/MLX, missing shards, truncated headers, Hugging Face snapshot links and rejection of links outside the selected folder. No inference result is recorded. |
| Recovery and references (Q18, Q20, Q25, Q26, Q29) | Fixture checks passed for source mutation, interrupted link replacement, rollback, restoration after cleanup, collision preservation, detached references, and repair of a missing managed link. |
| Hugging Face selection (Q16) | Exact variant selection and complete checkpoint filtering passed against metadata fixtures. A live public download resolved and verified the immutable GGUF revision used by Q09. Gated login and interrupted transfer remain open. |
| HTTPS pairing (Q41–Q44, Q48) | A real loopback TLS test passed with an ephemeral CA. It verified unauthenticated rejection, a one-time pairing code, authorized catalog access, duplicate request suppression, desktop approval gating, and revocation. Physical phones on LAN and VPN still need coverage. |
| Windows | Build script and desktop sources are present. This Mac has no Windows host or WebView2 environment for an executable build or NTFS acceptance run. |
| Android | Gradle 8.13 built a debug APK for Android API 26+ using SDK Platform 35 and Build Tools 35. APK manifest and debug signature were verified. A real-device run remains open. |
| Real shared GGUF inference (Q09) | llama.cpp `b13759` and KoboldCpp `v1.127.1` both generated text from one 19,077,344-byte GGUF payload through different hard-linked engine paths. The test confirmed file identity, released the two original copies after inference, and verified the surviving payload hashes. [Verified model revision](https://huggingface.co/ggml-org/tiny-llamas/tree/99dd1a73db5a37100bd4ae633f4cfce6560e1567), [llama.cpp release](https://github.com/ggml-org/llama.cpp/releases/tag/b13759), [KoboldCpp release](https://github.com/LostRuins/koboldcpp/releases/tag/v1.127.1) |
| Other engine acceptance (Q07–Q08, Q10–Q14) | LM Studio, vLLM, Transformers, MLX-LM and Ollama require additional real-engine runs. The first Ollama startup failed in the sandbox. The follow-up below records the isolated server and remaining inference blocker. |

Run the checks with project-local output paths:

```sh
./scripts/test-workflows.sh
./scripts/build-macos.sh
./scripts/build-ios.sh
```

To run the separate loopback TLS test on a host that permits local listeners and has OpenSSL, use:

```sh
mkdir -p .build/tmp .build/cargo .build/rust
CARGO_HOME="$PWD/.build/cargo" CARGO_TARGET_DIR="$PWD/.build/rust" TMPDIR="$PWD/.build/tmp" \
  cargo test --locked --manifest-path desktop/src-tauri/Cargo.toml --test workflows \
  companion_tls_pairing_request_and_revocation -- --ignored --nocapture
```

The browser GUI test is `qa/desktop-ui.mjs`. With Playwright and Chromium installed, provide `PLAYWRIGHT_MODULE` if Playwright is outside the project and run the script with Node.js. Set `CHROMIUM_EXECUTABLE` to use an existing Chromium binary. The screenshot directory is `.build/output/playwright`.

The real-engine test is `real_engines_generate_from_shared_download` in `desktop/src-tauri/tests/workflows.rs`. Set `UMA_LLAMA_COMPLETION` and `UMA_KOBOLDCPP` to trusted engine executables, and run it with the same workspace-scoped Cargo settings as the TLS test. It uses a disposable workspace library and can run offline with `UMA_GGUF_FIXTURE` pointing to a local GGUF file. With the local tiny-llamas fixture, the grouped migration let both engines generate from one shared payload and recorded 19,079,168 bytes of net model-file allocation recovered after both app confirmations.

## Mobile transfer and engine follow-up

| Target | Evidence and status |
| --- | --- |
| iOS | Built the updated simulator app. The production bundle code passed the macOS fixture workflow for staged publication, retry, collision, missing shards, case collisions, and unsafe index paths. A workspace-local simulator runtime inventory succeeded, but automatic approval review timed out on the boot request and retry. The paired physical iPhone was excluded at the user’s request. |
| Android | Gradle built the first complete import/download implementation against SDK 35. A subsequent Gradle run for the final retry and integrity changes hit the local socket sandbox, and its approval review timed out. The updated Kotlin sources compiled directly with the cached compiler and Android SDK. D8, ZIP alignment and debug signing produced a verified APK using the unchanged Gradle-built resources. No Android device was connected. |
| Windows 11 | Found an existing suspended Parallels VM. Its edition rejected command-line guest access and Computer Use was not approved for Parallels. No Windows build or NTFS run is recorded. |
| Ollama 0.20.0 | Started a workspace-isolated loopback server, imported the pinned public GGUF, and exercised migration of its model blob while checking that the native tag manifest remained byte-identical. The sandbox denied the loopback generation request. Approval review timed out, so generation and post-inference cleanup remain unverified. |
| LM Studio | The installed CLI rejected an absolute workspace path as an unknown model key. An isolated model-directory configuration is needed to test runtime generation without modifying the existing model library. |
| Transformers and MLX-LM | Installed the runtimes into a workspace-local Python environment and added a real-generation QA workflow. The restricted PyTorch process aborted during fixture preparation with an Xbyak runtime error. Permission review timed out. No Transformers or MLX inference is recorded. |
| vLLM | No running Linux backend or usable local runtime was available. The engine fixture runner includes a vLLM case for a supported host. |

Mobile fixture command, with build products and logs restricted to the workspace:

```sh
mkdir -p .build/tmp .build/mobile-qa/swift-cache .build/mobile-qa/fixtures
TMPDIR="$PWD/.build/tmp" xcrun swiftc \
  -module-cache-path "$PWD/.build/mobile-qa/swift-cache" \
  mobile/ios/UniversalModelsAdapter/ModelBundles.swift qa/mobile-bundles.swift \
  -o .build/mobile-qa/mobile-bundles > .build/mobile-qa/swift-fixtures.log 2>&1
.build/mobile-qa/mobile-bundles "$PWD/.build/mobile-qa/fixtures" >> .build/mobile-qa/swift-fixtures.log 2>&1
```

The additional opt-in integration tests are `real_ollama_manifest_survives_shared_blob_migration` and `real_checkpoint_runtimes_generate_from_shared_weights`. They require workspace-local runtime fixtures, a loopback-only Ollama process, or a local Python environment with Transformers and MLX-LM. See `qa/engine-checkpoints.py` for the checkpoint generator and inference driver.

## Release work still open

- Run the full real-engine matrix including engine upgrades, model garbage collection, Windows filesystem edge cases, pinned releases and actual inference. Treat compatibility labels as candidates until that evidence exists.
- Build and exercise the Windows app. Verify iOS and Android shared folder access, cold start, permission revocation, and multi-gigabyte behavior on actual devices.
- Verify desktop pairing over a real private VPN and LAN. The first implementation uses manual HTTPS endpoint entry and existing migration jobs. Discovered hosts, new remote import/scan jobs, and persistent desktop pairing are later work.
- Exercise mobile downloads and complete-bundle imports on Files and SAF providers. The new flows reuse verified completed weights. Byte-level transfer resume, background completion, and a consumer copy fallback remain open.
- Catalog cleanup and uninstall workflows, migration cancellation after staging starts, and signing/notarization/store release remain open. Exact engine versions, installers, and privacy reports are release gates.

## Existing-model optimization

The optimization workflow adds 14 routine filesystem/plan tests alongside the existing core, Unsloth, and migration tests. Checks cover review-only planning, unique models, optimistic edit revisions, path containment, physical backing-file accounting, independent-action failures, pause/recovery, inference gates, source retirement, LM Studio digest naming, and safe native registration retries.

Controlled-IPC browser checks in `qa/optimization-ui.mjs` passed for app discovery, custom source labels, saved plans, editable conversion presets, unsaved edits surviving navigation, execution confirmation, per-app verification, backup release, and desktop viewport fit. The existing `qa/desktop-ui.mjs` regression workflow also passed. Screenshots are in `.build/output/playwright/optimization-plan.png` and `optimization-progress.png`.

Explicit local smoke checks passed using tiny randomly generated fixtures, without fetching model weights:

- Full-precision Llama checkpoint → quantized GGUF through the pinned llama.cpp converter and installed quantizer.
- Full-precision Llama checkpoint → 4-bit MLX, followed by actual CPU text generation.
- LoRA merge through PEFT, with merged logits matching base-plus-adapter inference and unchanged original adapter bytes.
- Gemma 3 multimodal checkpoint → language GGUF plus matching projector/encoder GGUF. Both files were structurally reloaded and published as one bundle; actual modality inference remains a separate app check.

The tiny fixture check correctly rejected unsupported tokenizer and legacy/Pixtral projector combinations before publication. Those failures informed the supported fixture/recipe boundary; they do not establish support for arbitrary models. Managed environment downloads/builds, native app versions, Windows runtime behavior, and real transfers between separately mounted drives were not all exercised here. Symbolic reference verification/cleanup was tested independently, and individual target-app inference is required before backup release.

The sharing/progress/folder-list update passed 53 routine Rust tests and both desktop browser regression scripts. Added checks cover format-gated sharing candidates, byte-accurate copy reporting, action-context restoration and observer isolation, multiple folder selection, persistent labels/selections/removals (including an empty list), shared source lists across screens, unique-model sharing with dependency selection, real-time scan/action progress rendering, late-event rejection, and progress cleanup after failed commands. The macOS application was rebuilt and its local development signature refreshed. Browser execution uses controlled IPC fixtures; individual installed-app inference and Windows runtime checks remain separate.

Review simplification: the default optimization review shows only the current batch, recovery, staging and native-copy count. The real-browser optimization checks passed for collapsed details, reference suggestions excluding Ollama imports, explicit sharing edits, batch selection, saved controls, execution and recovery UI, and review-only launch. A screenshot using the saved local inventory is `.build/output/playwright/adjusted-review.png`; this is a controlled browser rendering, not a native-window capture. A Rust regression checks duplicate-first batches, the 32 GiB target, reference dependencies and exclusion of native Ollama copies. Model-changing operations were exercised only against synthetic test fixtures; the user's saved inventory remains an untouched review draft.

LM Studio label repair: the registration regression now checks a digest source with embedded repository metadata and an identical readable download. It verifies publisher/model folders, the readable quantized filename, shared backing identity, and rollback. The real LM Studio Library was observed showing DavidAU / Dark Planet / Q6_K and mradermacher / Dark Reasoning / Q8_0 after renaming only the two owned references and updating their catalog attachment records. All five original recovery backups were checked and remain present.

## Follow-up media runtime validation

`qa/media-runtime-validation.py` exercises the production Python workers using locally created random-weight pipelines; no pretrained weights or recordings are downloaded.

- TextToVideoSDPipeline: CPU denoising and MP4 export passed (two frames).
- StableAudioPipeline: CPU denoising and WAV export passed (8 kHz stereo fixture).
- LoRA fusion: the production recipe reloaded its output; fused and unfused UNet outputs matched with maximum absolute error 0.0000011921.
- Nested LoRA paths: the worker now preserves the relative path instead of stripping it to a basename; a production-worker image-generation regression covers the fix.
- CUDA: this Apple Silicon host reports no CUDA device. The non-CUDA rejection guard is tested; INT8/NF4 numerical correctness and GPU compatibility remain unverified.
- Comfy Desktop: installed app detection now recognizes Comfy Desktop.app and reads configured installation model folders. An isolated loopback startup using the installed Video Workspace failed because its interpreter lacks torch. Supplementing it with project-local packages reached a missing comfy_aimdo.storage dependency. No installed environment was changed, and no successful ComfyUI model generation is claimed.
- Draw Things is installed, but its GUI executable did not provide a usable CLI validation session. Native model import and generation remain unverified. Other application profiles have no runtime acceptance evidence in this session.

Evidence logs are in `.build/media-qa/runtime-validation.log`, `comfy-server.log`, `comfy-server-isolated.log`, and `followup-rust.log`. Successful synthetic inference validates orchestration, tensor execution, and export, not production output quality or every model architecture.

Unsloth central-label repair: 15 routine optimizer tests passed (3 tool-dependent tests skipped). The registration regression now also checks readable central model folders and preserved `.gguf` filenames when importing digest-backed sources. Native Unsloth showed both publisher-prefixed central entries with 8B rather than the hash-derived 201B label after enabling custom-folder subfolder indexing. Both renamed central paths loaded directly in Unsloth and answered 17 + 25 with 42. Catalog object IDs were preserved, metadata references were updated together, and backing-file identity plus all five independent recovery backups were audited. No later batch or cleanup ran.
## Unsloth media integration follow-up

Added Unsloth Desktop / Studio to the media capability registry with guided native model-path selection and image/video/audio validation records. Discovery merges its media roots into the existing Unsloth application entry. Media fixtures check guided sharing, required evidence, validation history, and unique discovery. The media suite passed 12 tests (one runtime-gated test ignored), optimization passed 15 (three gated tests ignored), and Unsloth archives passed 15 (one gated test ignored). Logs: `.build/media-qa/unsloth-media-tests.log` and `unsloth-media-tests-final.log`. Actual Unsloth media generation remains unverified; these tests establish integration behavior, not model acceptance.

## Installed media library scan

The read-only core scanner recognized 23 real media bundles totaling 181,784,610,650 bytes: eight weight bundles, six VAEs, six text encoders, and three LoRAs. All 22 assets in ComfyUI's shared library matched its discovered role folders, with no warnings in that root. One additional Phonon TTS bundle was found in the shared Hugging Face cache; its weight hash matched an independent Python hashlib result. Comfy Desktop, Unsloth, and Draw Things were detected as installed. Draw Things' model container is denied by macOS privacy controls, including outside the command sandbox. Two incomplete cached image pipelines were excluded with missing-component warnings.

This host check fixed Comfy Desktop per-instance YAML/shared-path discovery and candidate identities for MiniMax H3, Z-Image, Phonon TTS, and audio VAEs. ARM SHA-256 acceleration is enabled through the established sha2 backend. All 68 default Rust tests and media browser QA passed, and the local macOS app was rebuilt. Generation compatibility remains a separate acceptance check. Reproduce with the `media-scan` example described in MEDIA.md. Full model inventory and evidence are in `.build/media-qa/system-scan-summary.md` and `system-scan.json`; regression, UI, and build logs use the `system-scan-` prefix.

### Actual macOS application scan

Subsequently tested the running UMA app through native computer-use controls, without mocked IPC or a direct scanner invocation. Opened **Scan folders**, clicked **Add detected folders**, selected the media sources, and clicked **Scan selected folders**. The folder selections survived an app restart into the optimized build. Observed live per-file progress and verified the final **Models** screen reported **23 model bundles across 32 folders**, including actual audio/video weights, LoRAs, text encoders, and VAEs. The screen displayed both incomplete cached-pipeline warnings and the Draw Things container access error. No migration or source-file modification was performed. The automation helper temporarily lost its window connection; reconnecting recovered the completed results. UMA was left on the results screen.

Native UI evidence: `.build/media-qa/uma-ui-scan-results.png` and `uma-ui-scan-results.txt`; optimized app build log: `uma-ui-release-build.log`. This is separate evidence from the earlier core scanner and synthetic browser tests. The computer-use helper already had the necessary access; no new Codex Accessibility or Screen Recording grant was needed for this workflow.

Hugging Face display-name correction: snapshot-root bundles now use the cache repository label, so the Phonon entry displays `gradium/phonon-31m-en` rather than its revision hash. Explicit filenames and variant names remain intact. A filesystem regression checks repository naming, ordinary-folder fallback, unchanged source bytes, and migration preview. All 69 default Rust tests passed. Rebuilt the optimized macOS app and repeated its actual **Scan selected folders** workflow; the completed 23-model results visibly show the corrected name. Evidence: `.build/media-qa/hf-display-name-ui.png`, `hf-display-name-ui.txt`, `hf-display-name-all-tests.log`, and `hf-display-name-build.log`.

Workspace separation: language models, image models, video models, and audio models now have distinct navigation and inventories. Browser checks passed for mixed catalogs, appropriate modality controls, independent media drafts, setup/history filtering, scoped media downloads, shared component selection, and optimizer execution guards for mixed saved plans. Media, optimization, desktop, and Unsloth UI suites passed; the desktop interrupted-download test timed out once during the parallel run and passed on an isolated rerun. All checks used synthetic IPC fixtures; no live model actions or backup cleanup ran. The desktop release bundle was rebuilt offline.

Shared language/text-encoder support: media setups can bind existing language assets as `text_encoder` without changing their catalog classification or copying weights. Compatibility evidence is scoped to each binding. A structural test covers one language encoder used by image and video setups, matching-weight aliases, distinct weight variants, native media sharing, validation invalidation after a binding edit, and cleanup blocked until both setups have current generation evidence. The LLM/media browser workflow also exercises binding a language asset, the encoder-only role selector, compatibility notes, and two consumer setups shown from the LLM inventory. Media (14), optimization (15), and storage workflow (15) routine tests passed, along with media, optimization, desktop and Unsloth browser suites. Optional external runtime tests remain skipped; this change did not run live model operations or remove user backups.
