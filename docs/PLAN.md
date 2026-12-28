# Universal Models Adapter

Build a polished desktop app that lets users keep a single local copy of compatible AI model weights and use those files in multiple AI applications. Extend the product to iOS 17+ and Android in a way that fits each platform’s available file access.

# In scope

- macOS and Windows graphical app for model discovery, compatibility, sharing and storage savings.

- Integrations for LM Studio, Ollama, vLLM, llama.cpp and KoboldCpp, subject to proof of each platform and format's support.

- First release supports GGUF, SafeTensors and MLX, with compatibility evaluated for each model, engine and platform.

- Assess the three supplied open-source bridges and identify improvements in usability, reliability and integration breadth.

- Detailed use cases and functional acceptance criteria, with a real-world QA matrix that exercises installed third-party apps, storage savings, migration, recovery and interoperability.

- iOS 17+ and Android apps with a shared local model library for cooperating apps and a desktop companion for remote library management. Include Xcode project files and an accurate Apple PrivacyInfo.xcprivacy manifest.

- Professional, simple original app logo and product improvement suggestions.

- Initialize a local Git repository with repository-specific name codingmonkey and email paladin@vifmail.com, then create the initial commit.

- All build logs, DerivedData, curl outputs and other command output paths must stay inside the project sandbox directory. Avoid /tmp and /dev/null.

# Proposed approach

**Central model library.** Use one user-selected location as the source of truth for shared model files. Import byte-identical GGUF, SafeTensors and MLX artifacts into it. Preserve whole model bundles, including shards, indexes, tokenizer and configuration files. Each compatible engine uses references or links from its own location plus its required metadata. Measure actual disk use and verify that each claimed engine can load and generate with the shared weights. File extension and matching model names alone do not establish equivalence.

**Guided migration with recovery.** Scan and create a read-only plan showing eligible files, app-specific mappings, expected savings and required free space. After the user approves the plan, stage and verify the shared payload, configure the selected engine references, and test the result. Preserve recoverable original state until verification succeeds. Journal every step, support cancellation and resume, and offer undo subject to available space. Never silently claim that a transformed checkpoint is shared or remove the only verified copy.

**Mobile companion.** Connect to explicitly paired desktops on a local network or user-managed private VPN. Discovery may use local network service discovery, with a manual endpoint for VPN connections. Use authenticated encrypted connections, short-lived pairing confirmation, protected device credentials, revocation and desktop-side authorization. Remote commands use the same preview and confirmation workflow, with idempotent job IDs and reliable reconnection. Cloud relay and public exposure are outside this release.

# Compatibility findings

- LM Studio supports hard-link and symbolic-link model imports. llama.cpp and KoboldCpp accept explicit model paths. [LM Studio CLI](https://lmstudio.ai/docs/cli/local-models/import), [llama.cpp models](https://github.com/ggml-org/llama.cpp/blob/master/docs/models.md), [KoboldCpp](https://github.com/LostRuins/koboldcpp).

- Ollama stores content-addressed blobs with separate manifests. Its normal GGUF import may create another physical copy. A version-tested adapter must establish and verify actual file sharing. [Ollama import](https://github.com/ollama/ollama/blob/main/docs/import.mdx).

- vLLM GGUF support is experimental and may require a matching tokenizer and configuration. Native macOS and Windows/WSL2 support depend on the selected runtime. [vLLM GGUF](https://docs.vllm.ai/en/v0.35.0/features/quantization/gguf/).

- Generic Hugging Face SafeTensors checkpoints and MLX-optimized checkpoints may share the same extension but have different formats and quantization. LM Studio supports MLX on Apple Silicon and MLX-LM accepts local model folders. vLLM supports compatible generic SafeTensors models. Add Transformers and MLX-LM direct-path adapters to test these cases. [LM Studio model variants](https://lmstudio.ai/docs/app/modelyaml), [MLX-LM](https://github.com/ml-explore/mlx-lm/blob/main/mlx_lm/utils.py), [vLLM options](https://docs.vllm.ai/en/stable/cli/bench/throughput/).

- Ollama imports supported SafeTensors directories and can transform weights. Treat import as a separate, potentially space-consuming operation unless shared backing is independently verified. [Ollama import](https://docs.ollama.com/import).

- Version policy proposal is to certify concrete releases of each engine after testing on supported operating systems and hardware. Unsupported versions or layouts remain discoverable but cannot receive automated destructive changes.

- iOS and Android allow user-granted file access using document pickers and storage providers. Cooperating apps must support opening those files. Desktop companion management requires secure pairing and permission controls. [Apple directory access](https://developer.apple.com/documentation/uikit/providing-access-to-directories), [Android documents and files](https://developer.android.com/training/data-storage/shared/documents-files).

- The existing bridge projects demonstrate linking, reverse import and stale link checks. The product should build on these patterns with cross-engine workflows, transaction recovery, storage accounting and approachable GUI. [Bridge](https://github.com/eelbaz/ollama-lmstudio-bridge), [Symlink utility](https://github.com/qaribhaider/ollama-to-lmstudio-symlinks).

# QA principles

[Product use cases and functional QA specification](QA.md)

Verify real inference in each claimed engine and platform, physical storage savings, source-file integrity, version differences, repeated operations, rollback and recovery under interrupted migration. Exercise filesystem link behavior, external volumes, locked files, incomplete downloads, disk pressure, permission denial, upgrades, uninstall and unsupported formats.

For mobile, exercise actual file-picker access, revocation and persistence, unsupported consumer apps, no-network behavior, secure desktop pairing, and remote command failures. Inspect built Apple targets and their privacy manifest against the actual APIs and SDKs used.

# Implementation milestones

## 1. Project foundation and compatibility spikes

Initialize local Git with the requested repository-only identity and initial commit. Export the reviewed use cases and QA specification into repo documentation. Establish the platform targets, dependency versions and license notices. Test exact sharing with small GGUF fixtures in LM Studio, Ollama, llama.cpp and KoboldCpp on supported platforms before changing real model directories. Establish direct-path SafeTensors and MLX bundle tests with vLLM/Transformers and Apple Silicon MLX-LM. Record actual engine versions, runtime constraints and link behavior in a release compatibility matrix.

## 2. Desktop catalog and migration core

Build the central library, artifact and bundle identifiers, metadata schema, streaming hashes, read-only discovery, filesystem capability probe, allocated storage accounting, reference tracking and transaction journal. The proposed stack is Rust for filesystem and operation logic with a local SQLite catalog and Tauri desktop shell. Use filesystem-specific operations with guarded paths and conflict detection. Implement staged migration, adapter verification, resume and rollback before cleanup and repair. Verify real disk savings, stable hashes and crash recovery with the QA fixtures.

## 3. Desktop GUI and adapters

Build a polished macOS/Windows interface with onboarding, dashboard, library, compatibility matrix, engine settings, migration preview, job center, health and storage views. Integrate certified adapter paths with a consistent discovery, capability, preview, apply, verify and undo contract. Use native paths or links where possible. Share file objects by content hash and maintain a model-bundle manifest of relative names, roles, hashes and revision. Route engine conversion through opt-in import with accurate estimates. Add Hugging Face downloads, provenance, licensing, resumable jobs and private credential handling as part of the first release. Verify workflows through packaged applications and installed engines.

## 4. Mobile companion and library

Implement the same user-facing operations via a versioned desktop local API, covering pairing, library, engine status, job preview and execution, revocation and reconnection. Proposed mobile implementation is SwiftUI on iOS 17+ with an Xcode project and native file-provider/document-picker APIs, and Kotlin/Jetpack Compose with Android Storage Access Framework. Share schemas and protocol definitions across platforms. Verify opening models with cooperating apps, explicit export-copy fallback, mobile permissions, and real LAN/VPN access. Determine the Android minimum SDK from required storage APIs and device coverage during implementation.

## 5. Privacy, branding and packaging

Create an original simple shared-model logo, with a central blue or teal model object connected to several endpoints, and prepare suitable icon assets for desktop and mobile. Include iOS project files, app icon catalog, entitlement and permission descriptions. Add app-level and applicable target/SDK PrivacyInfo.xcprivacy files based on actual collected data, tracking behavior and required-reason APIs. Validate the built archive and privacy report against documented behavior and review Android disclosure requirements. [Apple privacy manifest guidance](https://developer.apple.com/documentation/BundleResources/privacy-manifest-files). Produce macOS and Windows distributable builds, iOS project and Android project. Signing and store submissions depend on available developer credentials and platforms.

## 6. Release QA and acceptance

Run the linked functional test matrix on real installed engines, representative hardware and actual mobile devices. Automate deterministic filesystem and transaction tests, supplement them with hands-on usability, interoperability and recovery evidence, and record all blocked or unsupported combinations. All claimed sharing must demonstrate physical storage savings, correct hashes and successful inference. Fix critical data-loss, integrity, privacy and recovery defects before declaring a release candidate. Keep build, cache, DerivedData, logs and command output paths inside the project workspace, including Xcode and download commands. No model files, build outputs or credentials should enter Git.

# Suggested improvements

- Background health monitoring, scheduled rescans and a disk-space savings history.

- Community adapter SDK with a signed compatibility catalog and safe extension interface.

- Hugging Face revision tracking, model size estimation, gated-model sign-in and responsible license display.

- Multi-volume placement and library relocation wizard with verified repair.

- Model recommendations by hardware, RAM/VRAM and runtime compatibility.

- Optional LAN model transfers, checksum-resumable downloads and multi-host dashboard.

- Export/import library manifests and diagnostic packs for support and backup.

- Integration with additional capable local AI applications after their adapter tests pass.

# Definition of done

The repo contains maintainable desktop and mobile source, projects and build instructions, documented use cases and the full QA matrix, an original logo with app assets, accurate Apple privacy manifest, and Git history with the specified local identity. Packaged or runnable builds demonstrate supported cases with real engines and actual allocated storage. Any environment-dependent test that cannot be run is explicitly recorded with steps to reproduce and is not claimed to have passed.
