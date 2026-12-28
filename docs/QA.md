# Product use cases and functional QA specification

Draft specification for Universal Models Adapter. Each use case defines observable user behavior. QA cases are to be run against packaged apps and actual external engines. Unsupported combinations must be reported explicitly, with a recorded reason. All test evidence should record OS, filesystem, engine version, model revision, date and result.

# Desktop use cases

| ID | User goal | Acceptance criteria |
|---|---|---|
| D01 | Install and launch | Installer launches the app, first-run wizard explains shared storage, no elevated permissions required for ordinary use. |
| D02 | Select central library | User chooses internal or supported external volume; space, ownership and filesystem capability are checked; invalid roots rejected. |
| D03 | Discover engines | Detect installed versions, default and custom model roots, and supported execution environments; manual add is available. |
| D04 | Scan existing models | Read-only scan finds known files and complete model bundles, reports permission errors per root, supports cancel and rescan. |
| D05 | Identify duplicates | Stream cryptographic hashes; group exact payloads, preserve distinct quantizations and revisions, count physical allocations without double-counting hardlinks. |
| D06 | Understand compatibility | Display supported, conditional, conversion-required or unsupported for each model/engine/platform pair; show reason and missing dependencies. |
| D07 | Preview migration | Select engines and files; see estimated savings, temporary space, affected paths and expected operation; no original files modified. |
| D08 | Migrate | Stage, verify artifact hashes, register references or links, validate load, record transaction and remove redundant copies only after successful verification and user approval. |
| D09 | Resume or undo | Job interruption is discoverable after restart; resume and rollback are idempotent, preserve a verified copy and original metadata. |
| D10 | Download new model | Search or enter Hugging Face repo/revision or direct approved URL, show size/license, handle gated credentials and resumable downloads; validate and register files. |
| D11 | Import local models | Recognize GGUF, generic SafeTensors, MLX and split/sharded bundles; retain relative layout, indexing and metadata. |
| D12 | Enable LM Studio | Use supported import configuration or link; model appears and loads using the shared payload. |
| D13 | Enable Ollama | Preserve content digest, tags, manifest, templates and parameters; certify shared backing; show extra storage for transformed import. |
| D14 | Enable llama.cpp/KoboldCpp | Provide validated direct paths or launch configuration; both engines generate from common compatible GGUF. |
| D15 | Enable vLLM/Transformers | Provide complete compatible checkpoint plus tokenizer/config; handle host/WSL mapping and hardware/runtime constraints. |
| D16 | Enable MLX-LM | On tested Apple Silicon runtime, open whole MLX bundle; LM Studio and MLX-LM can access one payload. |
| D17 | Inspect library | Search, sort/filter by format, quantization, architecture, size and engine; inspect paths, source and last verification. |
| D18 | Monitor health | Show active dependencies, broken references, missing volumes, partial downloads and hash changes. |
| D19 | Repair sharing | Reconnect moved library or rebuild managed engine references; never modify unrelated files. |
| D20 | Change model version | Download/import new revision as a separate bundle; switch selected adapters with optional rollback. |
| D21 | Unshare model | Remove one engine mapping without deleting content referenced by others; distinguish engine remove and library delete. |
| D22 | Reclaim storage | Preview orphaned managed objects, link counts, reclaim estimate; require confirmation and retain another verified copy when applicable. |
| D23 | Export or transfer | Export complete model directory or metadata catalog to a chosen location; show copy space and access conditions. |
| D24 | Configure apps and preferences | Change roots, supported defaults, scan schedule, diagnostics and appearance. Revalidate existing mappings after changes. |
| D25 | Upgrade or uninstall | Preserve library and settings or let user explicitly choose removal; existing engine references stay usable or are converted with confirmation. |
| D26 | Review history | Show operation progress and status with retry, cancellation, error detail and safe diagnostic export. |
| D27 | Accessibility | Keyboard, accessible names, VoiceOver/Narrator, text scaling and high-contrast mode support all core work. |

# Mobile use cases

| ID | User goal | Acceptance criteria |
|---|---|---|
| M01 | Install and onboard | iOS 17+ and selected Android OS versions; local library and desktop companion discoverable. |
| M02 | Choose library | Use Files/document provider or Android Storage Access Framework; permission is scoped and revocable. |
| M03 | Import or download | Resume interrupted transfer, validate bundle and size, handle offline provider, low disk and background restrictions. |
| M04 | Open model with a compatible app | Offer OS picker/open-in-place flow; verify cooperating app can access the chosen file or directory. |
| M05 | Handle incompatible consumer | Explain unavailable shared access; offer explicit export-copy option with size estimate. |
| M06 | Manage local models | View, search, inspect, delete, verify and share permitted models; avoid unapproved private app storage. |
| M07 | Pair desktop | Discover or enter desktop, confirm short-lived pairing via both devices, store protected credentials and show trusted host. |
| M08 | Browse remote library | View engine compatibility, storage, jobs and device status using authorized access. |
| M09 | Manage remote jobs | Request scan/import/share/repair; preview and confirm destructive desktop operations, show progress and terminal status. |
| M10 | Resume connection | Handle airplane mode, sleeping desktop, address changes, network timeout and reconnect without duplicate operations. |
| M11 | Revoke pairing | Desktop or mobile revokes credentials; lost or untrusted device cannot issue calls. |
| M12 | Accessibility and lifecycle | VoiceOver/TalkBack, dynamic text, screen rotation and app background/foreground preserve safe job state. |

# QA environment and evidence

Run on current supported macOS on Apple Silicon and an Intel Mac if claimed, Windows 11 x64 and ARM if claimed, relevant NTFS/APFS and supported external filesystems, Windows standard account and WSL2 for claimed vLLM configurations. Test real iPhone/iPad iOS 17 and current release, Android minimum and current release with at least two device vendors. Record actual supported engine versions and GPU/CPU hardware. Use licensed small public test models and representative larger real fixtures. Include duplicate GGUF blobs, split GGUF with auxiliary files, a sharded generic SafeTensors checkpoint, a complete MLX-quantized checkpoint, same-name differing bytes and corrupted files. Measure baseline and after allocated storage on a controlled volume, using filesystem identity and free space. Capture screenshots, main logs with secrets redacted, hashes, model directories, inference outputs and failure/recovery evidence.

# Functional desktop QA matrix

| Test | Steps | Pass condition |
|---|---|---|
| Q01 First run | Install package on clean OS, launch as standard user, select library | Setup completes, no unexpected permission prompts, correct path and disk reported. |
| Q02 Discovery | Install engines in default/custom roots; include portable app, unknown version and missing permission | Correct versions and roots detected; unsupported or inaccessible states displayed; manual root works. |
| Q03 Read-only scan | Scan mixed formats and cancel; hash and filesystem snapshot before/after | No files mutated; complete inventory and partial scan status correct. |
| Q04 Exact duplicates | Place identical 1+GB test weights in two engine roots, plus same-size different bytes | Only matching payloads group; savings equal unique physical allocations. |
| Q05 Existing links | Include hardlinks, symlinks and APFS clones | Report file identity and allocated savings accurately; no double count or premature deletion. |
| Q06 GGUF migration | Preview and approve from two apps to library; verify source hash and actual free space | Single physical weight backing, correct config and successful generation in both. |
| Q07 LM Studio | Import via appropriate link option, list/load/infer, restart app | Same shared bytes; model remains discoverable and loads. |
| Q08 Ollama | Share existing/downloaded GGUF blob, use multiple tags, create from compatible model | Real inference succeeds; digest and manifest metadata preserved; no redundant physical backing where promised. |
| Q09 llama.cpp/KoboldCpp | Launch both on shared GGUF, send prompt sequentially and concurrently | Correct model responds without modifying weights. Resource contention is clearly handled. |
| Q10 vLLM on supported runtime | Open compatible GGUF with tokenizer; open generic SafeTensors bundle through supported path | Inference succeeds for certified combos; invalid runtime/layout is blocked before destructive move. |
| Q11 MLX | Open complete MLX bundle with LM Studio and MLX-LM on Apple Silicon | Both load same checkpoint, tokenizer and index; no duplicate weights. |
| Q12 SafeTensors | Import complete sharded directory and use vLLM/Transformers | All shards match index, model loads, complete hierarchy preserved. |
| Q13 Conversion | Import SafeTensors to Ollama with a tested architecture requiring transform | Separate transformed bytes counted; UI does not promise dedup; consent captured before extra allocation. |
| Q14 Wrong formats | Try incompatible architecture, quantization and MLX on unsupported OS | Clear status and explanation; no changes to model store. |
| Q15 Partial bundle | Omit index target or auxiliary file; truncate payload | Validation flags missing/corrupt content; no activation or delete. |
| Q16 Download | Pause, resume, terminate network, retry; gated model and incorrect credentials | Validated complete file only becomes available; temp files cleanable; no token leak. |
| Q17 Disk full | Start migration with insufficient scratch capacity and induce mid-operation ENOSPC | Clear actionable failure, recoverable transaction, only verified original intact. |
| Q18 Crash injection | Kill app after staging, verification, linking and before cleanup; restart | Resume or rollback deterministically; every expected copy/reference accounted for. |
| Q19 Cancel migration | Cancel while scanning, hashing and before final commit | Stops safely, shows state, retains verified files; rerun without duplicates. |
| Q20 Lock/concurrency | Model in use, engine writing, two migration jobs, source changes after hash | Detect locks/change, disallow unsafe operation, revalidate or retry. |
| Q21 External drive | Disconnect during scan/copy; reconnect at changed mount/path | Mark unavailable; no dangling deletion; safe relink and recovery. |
| Q22 Cross-volume | Move between NTFS/APFS/external supported volume; no hardlink across volumes | Uses tested reference path or explicitly reports extra-copy storage; no false claim of single backing. |
| Q23 Windows privileges | Standard user, denied symlink rights, developer mode optional | Appropriate supported fallback or actionable explanation; no silent elevation. |
| Q24 Path edge cases | Unicode, spaces, long paths, casing, symlink loops, malicious index traversal | Valid paths work; unsafe targets rejected without escaping roots. |
| Q25 Native changes | Delete/rename/re-pull model in engine; run engine garbage collection and update | Other consumers remain safe; stale mappings detected and repaired through preview. |
| Q26 Unshare | Remove one app mapping of three; use remaining two; repeat | Shared content and remaining metadata preserved; second operation safe. |
| Q27 Library deletion | Attempt delete while references remain, then remove references and confirm deletion | Lists dependent engines, blocks or safely retires them, frees correct allocated storage. |
| Q28 Move library | Move to new location, reopen, repair; missing original volume | Correct identity/references, verified inference; no duplicate recreation without approval. |
| Q29 Undo | Reverse successful migration while sufficient and insufficient space | Restore original mapping where feasible; if space insufficient, keep current stable state and explain. |
| Q30 Upgrade/uninstall | Upgrade manager and engine, uninstall/reinstall manager | Catalog migration safe; models and engine access intact per chosen option. |
| Q31 UX | Keyboard-only complete migration; VoiceOver/Narrator, scaling, contrast, localization edge text | Controls discoverable and actionable; no clipped or inaccessible critical state. |
| Q32 Large library | Scan 1,000+ files and multi-GB bundles, run jobs in background | Responsive UI, bounded memory/IO, progress and cancellation; measure duration and throughput. |
| Q33 Offline | Disable network after local setup | All local discovery/validation/sharing works; remote-only actions accurately unavailable. |
| Q34 Diagnostics | Export failed job logs with credentials and paths in fixture | Protected credentials redacted, user sees and controls export. |
| Q35 Tampering | Replace managed link target, malicious config/scripts, unsafe engine input | Integrity check fails safely; no custom model code executed and no shell/path injection. |

# Functional mobile QA matrix

| Test | Steps | Pass condition |
|---|---|---|
| Q36 Install | Install built apps on supported iOS/Android versions | Onboarding correct, no crash, valid library and companion UI. |
| Q37 File access | Select local shared folder/provider; restart; revoke access | Access persists where OS permits, revocation detected, clear reauthorization flow. |
| Q38 Open in place | Open one local model from cooperating app via picker and verify actual storage | Same file accessed where supported; no unnoticed duplicate. |
| Q39 Copy fallback | Choose app without open-in-place support, cancel then approve export | Copy consent and size accurate, original remains intact, no false shared status. |
| Q40 Mobile download | Network interruption, background, app restart, device storage low/cloud placeholder offline | Correct resume/paused/failure state; never activate incomplete bundle. |
| Q41 Pairing | Pair via local confirmation, reject wrong code/expired nonce, attempt unauthorized host | Only verified peer authorized; protected credentials stored. |
| Q42 Remote control | Start scan/import, inspect progress, preview and confirm operation; reconnect mid-job | Exactly one operation; accurate status; desktop verification and confirmation enforced. |
| Q43 Revocation | Remove trusted mobile device, replay its old credentials | Access denied and UI prompts fresh pairing. |
| Q44 Network failure | Desktop asleep, intermittent network, changed address and airplane mode | Safe reconnect; no unintended background requests or duplicate actions. |
| Q45 Mobile lifecycle & UX | Rotate, background, force quit, restart, VoiceOver/TalkBack and dynamic text | Core flows accessible; jobs and local library remain consistent. |
| Q46 Privacy | Inspect network behavior, permission prompts, signed/built Apple target manifest and Android disclosures | Declared access matches observed collection and SDK use; no leaked secrets or unnecessary permission. |
| Q47 Uninstall/reinstall | Remove and reinstall mobile app with shared files and trusted host | Explain OS/provider retention, recover authorized access, no automatic use of revoked credentials. |
| Q48 LAN and private VPN | Pair on LAN; connect through private VPN using manual address; disable VPN; attempt access with unauthorized device and untrusted network | Authorized peer connects over both supported routes using encrypted authenticated requests, revoked or untrusted peers fail, and no public listener or cloud relay is required. |

# Release gates

Each declared engine/format/OS combination must have documented actual load and generation evidence, plus file hash, shared-file identity and allocated disk verification where shared backing is promised. Unsupported or conversion-dependent combinations must show an accurate reason. Critical data-loss, security, privacy, compatibility and recovery tests must pass before release. A successful compile alone is insufficient. Document blocked tests and their environment requirements, and avoid advertising those combinations as verified.
