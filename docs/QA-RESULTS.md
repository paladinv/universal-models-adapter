# Verification results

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
