# Nirman

## Detailed Product and Build Specification

**Document type:** Product requirements and technical architecture specification  
**Application type:** Windows-first desktop application for autonomous Android application development  
**Suggested product name:** **Nirman**  
**Status:** Living product and build specification — accepted scope; implementation status is specification and contract-certification stage
**Primary goal:** Enable a user to create, modify, preview, test, package, and export Android applications through a conversational AI-assisted desktop workspace.

> **Implementation-status boundary:** This document defines accepted requirements and planned implementation. A capability is not a working-product claim until runtime source, fixture execution, and the required evidence are present in the repository and certification output.

**Canonical ownership:** The Build Spec owns product contracts, invariants, and capability/contract registries. The Technical Architecture owns implementation schemas, protocols, and module boundaries; the field blocks of both documents are held in `nirman-schemas.md`, each under the section that owns it (ADR-220). The milestone document (`nirman-milestones.md`) owns sequencing, milestones, fixtures, and exit gates. The ADR document (`nirman-adrs.md`) owns accepted decisions, rationale, and supersession; `nirman-decisions.md` owns only the decision process. The README, `INDEX.md`, and `GLOSSARY.md` are explanatory only. AGENTS defines agent operating constraints only. The verifier certifies documentation and semantic checks only; it is never a runtime authority.

---

## 1. Product Identity

### 1.1 Product name

The recommended name is **Nirman**.

The name “Nirman” conveys building and creation. It describes a focused Android development desktop application without making the product sound like a hosting service or developer platform.

The product should consistently be described as a **desktop application for building other applications**, not as a platform. It runs on the user’s computer, manages local project workspaces, connects to the user’s selected AI provider, and produces source code and build artifacts that remain under the user’s control.

### 1.2 Product statement

> Nirman is a local-first Windows desktop application that uses configurable AI models to help users design, generate, run, test, preview, repair, and package Android applications through a simple conversational workspace.

### 1.3 Product vision

Nirman should make Android development feel closer to describing a product than manually assembling every implementation detail. A user should be able to explain an Android idea, answer a small number of important questions, watch the application appear in the Nirman-managed local Android emulator preview, request changes through chat, and export the resulting Android source code or installable build.

The application should combine the most useful characteristics of conversational builders and traditional development environments:

| Existing development experience | Nirman response |
|---|---|
| Manual project setup | The application creates and configures the project locally |
| Repetitive file editing | The agent makes reviewable, structured changes |
| Long feedback loops | The local preview and test loop runs continuously |
| Difficult environment setup | Nirman diagnoses required tools and versions |
| Framework complexity | AI-selected Android architectures provide reliable starting points |
| Unclear AI behavior | Every action has a visible plan, diff, log, and result |
| Provider lock-in | Users can supply their own API key, base URL, and model ID |
| Cloud-only execution | Code runs locally on the user’s computer |

### 1.4 Important feasibility boundary

Nirman can become highly autonomous, but “fully autonomous” must be defined carefully. It should be capable of planning, implementing, running, testing, inspecting, and repairing a project within a permissioned local workspace. It should not silently access arbitrary files, publish software, spend money, sign release builds, or transmit private information without user approval. Nirman's involvement with a project ends at the certified local build artifact: it has no channel to a published or installed application and does not observe, monitor, or ingest data from it after it leaves Nirman's workspace (ADR-224).

### 1.5 Distribution and licensing model

Nirman is a **local Windows desktop application** with the following distribution invariants:

| Property | Requirement |
|---|---|
| Account / login | **None required** — no user account, no authentication to Nirman services |
| Subscription / recurring payment | **None** — no subscription, no license fee, no recurring charge to use Nirman |
| Hosted platform dependency | **None** — no mandatory cloud service, no hosted execution, no platform account |
| AI provider costs | **User's own responsibility** — user supplies their own API keys, base URLs, model IDs; Nirman does not proxy, resell, or charge for provider usage |
| Distribution artifact | Windows MSIX package built from source; user builds locally or obtains it from a trusted source |
| Source access | Full source code available; user may build, modify, and redistribute under the Apache License 2.0 (ADR-237) |

These invariants are binding product constraints. No future feature, integration, or workflow may introduce a mandatory account, subscription, license fee, or hosted-platform dependency for Nirman itself. AI provider usage remains the user's separate commercial relationship with their chosen provider(s).

### Runtime authority principle

The target is **autonomous system recovery**, not “the AI becomes the authority.” The model may propose plans, edits, tool calls, recovery strategies, and self-improvements, but deterministic runtime authorities remain in control of execution. Nirman must recover, retry, checkpoint, repair, reconcile, degrade, or fail safely by itself while lifecycle, permission, sandbox, storage, checkpoint, evidence, promotion, rollback, and termination authorities enforce the boundaries.

| Authority | Non-delegable responsibility |
|---|---|
| Lifecycle authority | Starts, pauses, resumes, restarts, and terminates processes and tasks |
| Permission authority | Evaluates allow, ask, and deny decisions for every tool action |
| Sandbox authority | Enforces filesystem, process, network, resource, and workspace isolation |
| Storage authority | Commits durable task state, events, checkpoints, leases, and recovery records |
| Evidence authority | Determines whether actions and completion claims have verifiable evidence |
| Recovery authority | Selects retry, repair, backtracking, delegation, degradation, or safe failure |
| Promotion authority | Controls candidate activation, self-updates, canaries, and rollback |
| Model | Proposes work and interprets results but cannot grant itself authority or override deterministic controls |

A practical definition is:

> **Nirman autonomously performs the complete development loop inside an approved project workspace while preserving user control over credentials, privileged commands, external side effects, and final release decisions.**

The product must not force a user-facing technology shortlist. The user describes the Android application, its behavior, visual references, integrations, device requirements, and delivery needs; the configured AI and framework resolver select, compose, and validate the implementation technologies automatically.

---

## 2. Target Users and Use Cases

### 2.1 Primary users

Nirman is intended for independent developers, startup founders, designers who can describe product requirements, students learning application development, small agencies, internal tools teams, and experienced engineers who want to accelerate repetitive implementation work.

The product should support both technical and semi-technical users. Beginners need guided setup, explanations, and safe defaults. Experienced developers need direct access to files, commands, diffs, logs, provider settings, and project configuration. Nirman must never present a user-facing template catalog or require an app archetype selection.

### 2.2 Core use cases

A user should be able to create an Android application by describing its goal, screens, navigation, data, visual style, device behavior, permissions, and required integrations. They should be able to continue modifying it through natural language without losing manual editing control.

A user should also be able to open an existing Android project, ask Nirman to understand the codebase, and request targeted changes. The application should create a checkpoint before significant work and show a summary of changed files.

The Android generation system must synthesize projects dynamically from the user’s instructions and reference screenshots. It may use internal framework bootstraps, component libraries, or build profiles to improve reliability, but users must not be limited to selecting from a fixed template catalog. The framework resolver should choose or compose the appropriate native Android implementation—such as Kotlin/Jetpack Compose, Kotlin/Android Views, Java/Android Views, mixed Kotlin/Java, or a native Android project with NDK/CMake modules when required (ADR-257)—based on requirements, device capabilities, dependencies, and validation needs.

### 2.3 Example user requests

```text
Build an Android customer-support app with authentication, a ticket list, ticket details, search, status filters, offline caching, dark mode, and accessible mobile layouts.
```

```text
Build an Android habit tracker with onboarding, daily habits, reminders, offline storage, a statistics screen, and a clean dark theme.
```

```text
Build an Android marketplace app with product browsing, search, cart state, checkout flow mockups, push-notification handling, and responsive phone and tablet layouts.
```

```text
The preview is showing a blank screen after the last change. Diagnose the
problem, run the appropriate checks, fix it, and explain the cause.
```

---

## 3. Product Principles

### 3.1 Local-first execution

The generated source code, project files, previews, tests, and builds MUST run locally. Nirman may call external cloud AI providers when the user configures a provider, but application execution MUST NOT depend on a hosted execution environment.

External provider-backed AI remains network-reachable and user-configured. Nirman's general-purpose reasoning, coding, vision, and provider-backed model operations continue to use the external provider contract.

All model inference in Nirman is performed through the configured external AI-provider path. Nirman has no local, on-device, self-hosted, or auxiliary model-inference runtime; deterministic local runtime services remain non-model facilities.

### 3.2 User-owned output

The user should always be able to access the project directory, source files, Git history, configuration, and generated artifacts. The application should support ZIP export and Git repository export without requiring a Nirman account or proprietary hosting service.

### 3.3 Visible autonomy

Autonomous behavior must be inspectable. The user should be able to see the current task, plan, files being changed, commands being executed, test results, and reasons for failure or escalation.

### 3.4 Reversible changes

Every meaningful autonomous task should create a checkpoint. The user should be able to undo the complete task, restore an individual file, compare versions, or continue from a previous checkpoint.

### 3.5 Progressive complexity

Nirman should start with a reliable dynamic project-synthesis loop. Internal bootstraps and framework adapters may provide stable foundations, but the user experience must remain instruction-driven and capable of generating different Android architectures as requirements evolve.

---

## 4. User Experience and Interface

### 4.1 Main application layout

Nirman should use a minimal, focused desktop layout inspired by modern AI coding products without copying their branding or exact interface.

| Area | Purpose |
|---|---|
| Left navigation | Projects, recent workspaces, project inputs, assets, settings, and diagnostics |
| Chat panel | Natural-language requests, planning status, explanations, and approvals |
| File tree | Project folders, generated files, search, and changed-file indicators |
| Main workspace | Code editor, visual preview, diff view, or project specification view |
| Bottom panel | Terminal output, test results, build logs, warnings, and agent activity |
| Top toolbar | Run, stop, preview, checkpoint, undo, build, export, and provider status |
| Action Center | Pending policy decisions and their count; opens the approvals surface (§4.6) |

### 4.2 First-run experience

On first launch, Nirman should explain that it is a local desktop application and ask the user to choose an AI provider. The setup flow should offer two paths:

1. Configure a cloud provider with a base URL, API key, and model ID.

2. Continue in planning-only mode without an AI provider (`SessionProviderMode.PLANNING_ONLY`, §5.7.2).

The setup wizard should check the local environment, detect the installed Java, Gradle, Android SDK, platform-tools, and emulator tooling versions, and identify which Android capabilities are available. A missing JDK, Android SDK, emulator engine, or system image is not reported to the user as something to install: Nirman provisions it. On first launch — before any project exists and without waiting for an AI provider — the supervisor's `ToolchainProvisioner` (technical architecture §49.4) downloads the pinned components into Nirman's own toolchain root, verifies every digest, creates the Nirman emulator device, boots it once, saves its snapshot, and proves readiness by rendering a first frame inside the Preview panel. The user performs at most three actions, each presented as a single decision on a screen that shows its consequence: accepting the Android SDK License Agreement together with the download and disk figures (once per machine; Nirman never accepts it on the user's behalf), confirming one elevation prompt when the hypervisor must be enabled or its driver installed, and — only when firmware virtualization is disabled — changing that one UEFI/BIOS setting, which no software can change. Nirman MUST NOT present an installation guide, a download link, or a command to run in place of provisioning, MUST NOT modify `ANDROID_HOME`, `JAVA_HOME`, or the user's `PATH`, and MUST NOT adopt an Android SDK or JDK already on the machine unless the user configures its path explicitly. Every remaining tool gap is reported as a diagnosed, classified prerequisite (§9.2, §79.4), never hidden behind a failed build.

### 4.3 Chat interaction model

Each user request should produce a structured response with the following sections:

```text
Understanding
Plan
Files to change
Commands that may run
Implementation progress
Validation results
Summary and remaining issues
```

When policy reaches a hard or review-gated operation, the chat should show a clear approval card. For example, external-directory access, credential use, destructive operations, publishing, or release signing should not be hidden inside ordinary text. Routine Nirman-managed local Android emulator operations required for preview, testing, observation, or repair remain governed by the Autonomous-build policy (§23.7) and do not require repeated approval unless the operation crosses a separate policy boundary.

A request may include one or more screenshots as visual references. Nirman should analyze layout, typography, color, spacing, components, navigation states, device framing, interaction clues, and visible content. It should convert the analysis into an editable visual specification, identify uncertainty, synthesize the Android implementation, and validate the result against the reference screenshots in the Nirman-managed local Android emulator.

### 4.4 Live preview panel

The live preview MUST use a Nirman-managed local Android emulator as the sole canonical Android runtime. The emulator MUST run locally on the Windows host, MUST be launched headless, and MUST render its actual Android application surface inside Nirman's Preview panel. The user MUST NOT need physical Android hardware to build, install, launch, interact with, validate, or visually inspect the generated application.

Physical Android devices are outside Nirman product scope and MUST NOT be a validation, preview, recovery, completion, or fallback dependency; the generated application renders inside Nirman's own embedded preview surface on the Nirman-managed local Android emulator.

The live preview MUST show the selected device, build/install state, native build and development output, connection status, runtime errors, Logcat output, reload controls, and the current project revision.

The default project workspace should show the running application preview and the live execution surface together. The preview occupies the primary visual area, while a resizable execution panel shows the task graph, nested worker steps, terminal streams, checkpoints, approvals, validation evidence, and current next action. Users may collapse or expand the execution panel, but the relationship between the running application and the work producing it must remain visible without navigating to a separate screen.

Nirman should optionally capture screenshots during autonomous tasks and compare them with user-provided references or generated visual baselines. The selected AI provider may receive screenshots for visual inspection if the user has enabled that capability. The user should be told when an image is being sent to a cloud provider. Screenshots, visual specifications, comparison results, and unresolved visual differences must be attached to the task evidence.

The preview panel MUST show the canonical local emulator session, including emulator identity, Android version, API level, architecture, orientation, density, build/install state, runtime state, Logcat, screenshots, interaction state, and revision identity.

### 4.5 Manual editing

Nirman must not trap users inside the chat. The application should include a full code editor with syntax highlighting, search, multi-file tabs, formatting, diagnostics, and direct editing. After a manual edit, the agent should be able to re-index the project and continue working from the updated state.

When an autonomous task produces candidate patches while manual edits are in progress or committed, `ThreeWayAstMergeEngine` (TA §47.4) performs a structural three-way AST merge ($Base, Ours = UserManualEdits, Theirs = AgentSynthesis$). Non-conflicting AST node additions and updates are integrated into the working tree automatically. Conflicting modifications to the same AST declaration surface as an explicit Action Center card naming the conflicted file and line ranges, preventing silent overwrite of user-authored code (ADR-251).

Users may protect hand-crafted code sections from automated regeneration using `RegenerationSafeZoneMarker` (TA §47.4) annotations or comment boundaries (`// nirman:protected-start` ... `// nirman:protected-end`). The `MutationBroker` (§43.2) statically validates proposed mutations against registered safe zones and rejects any patch altering protected ranges with typed outcome `PROTECTED_ZONE_VIOLATION`.

### 4.6 Never-pause presentation and the Action Center

The desktop interface is a reconnectable projection client (ADR-116): the autonomous loop runs in the supervisor and cannot stop itself (ADR-226), and the interface MUST never present the product as stopped when it is not.

- Every `USER_REQUIRED`, `BLOCKED`, or otherwise gated condition renders as a decision waiting on the affected requirement, never as a global halt; independent requirements continue visibly (§29.4).
- The Action Center is the single non-modal surface for pending decisions: a persistent toolbar badge with a count, one card per decision, and inline chat cards where the work originated (§4.3). A card names the operation, the policy reason, the owning authority, the consequence, and the allow/ask/deny choices (ADR-005). No card displays raw credentials, private reasoning, or evidence payloads, and no card blocks the window.
- A card resolves only from the supervisor's committed decision projection, never from UI optimism; the card, its inline chat mirror, and the badge count change together when the projection changes (ADR-116, §77.1).
- While the window is minimized or closed, decisions-required, completion, and failure events arrive as Windows notifications with an in-product fallback (M34); notifications carry no evidence payloads, secrets, or private content.
- The three session conditions — working, waiting on a decision, and no eligible work — are always visually distinct, derived from projections, and never inferred from the absence of activity.
- The toolbar Stop control is always enabled while any task is active (§80.2) and routes to the lifecycle authority as an explicit user command, the one legitimate user-initiated end of the loop.

---

## 5. Android-Only Application Scope

**ContractId:** `CONTRACT.RUNTIME.SCOPE`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.SCOPE` (see BS §67.8)


### 5.1 Android generation target

Nirman should focus exclusively on Android applications, but it must not behave like a fixed template picker. It should build each application from the user’s natural-language requirements, reference screenshots, supplied assets, existing project files, device assumptions, and requested integrations.

The generator should synthesize the project structure, screens, navigation, state model, data layer, permissions, services, assets, design system, tests, build configuration, and validation plan for each request. Internal bootstraps may accelerate project creation, but they are implementation mechanisms rather than user-facing limitations.

The framework resolver may select or compose Kotlin/Jetpack Compose, Kotlin/Android Views, Java/Android Views, mixed Kotlin/Java, or a native Android project with NDK/CMake modules when required (ADR-257). The user should be able to say what the application must do without first knowing which framework or template to select.

### 5.2 Complete Android technology coverage

Nirman must be designed to build all categories of Android applications end to end. The technology resolver must treat Android technologies as available implementation capabilities, not as future product tiers or user-selected templates. It must be able to choose and combine Java, Kotlin, Jetpack Compose, Android Views, Android native modules using NDK/CMake, Gradle plugins, background services, Bluetooth, NFC, camera and media, location, sensors, widgets, foreground services, WorkManager, push notifications, billing, maps, accessibility services, databases, networking stacks, authentication, offline storage, and complex device APIs.

The resolver selects the architecture from the user’s requirements and screenshots, then creates or modifies the complete project. It may choose Kotlin/Compose, Java/Views, mixed Kotlin/Java, or a native Android architecture with NDK/CMake native modules whenever the requested capability requires them. The user does not need to know which technologies are required before starting.

### 5.3 Android scope boundary

The product core has one generated target: Android applications. The desktop application is only the local development environment and never becomes a generated project target. All project synthesis, previews, validation flows, toolchains, artifacts, and autonomous workflows must resolve to an Android project.

Generated Android projects use native Gradle build tooling; cross-platform JavaScript bundlers and development servers are out of scope under ADR-257. Internal Android build tools are never exposed as independent project-generation profiles.

### 5.4 Complete Android coverage contract

No category of Android application is excluded by product intent. The system must support consumer applications, business applications, marketplaces, media applications, communication applications, productivity tools, offline-first applications, location and sensor applications, device-integrated applications, background-service applications, accessibility-focused applications, games where the selected runtime supports them, and applications requiring mixed Kotlin/Java or fully native NDK/CMake implementations.

When a requested capability requires a missing SDK, device, vendor tool, native dependency, signing configuration, or external service, the runtime must diagnose and repair the environment where authorized, select an approved alternative, continue with a degraded but explicit mode, or report a precise technical blocker. It must not silently narrow the product scope because the user did not choose a predefined framework.

Product intent excludes no category. Reliable inference from natural language does have limits, and those limits are stated rather than discovered by the user after delivery.

The following categories are known to exceed what a natural-language instruction reliably specifies. When a request depends on one, the runtime MUST classify the affected capability `DEGRADED` or `USER_REQUIRED` with a stated reason and a description of what was and was not implemented. It MUST NOT silently produce a simplified implementation and present it as complete.

| Category | Why natural language under-specifies it |
|---|---|
| Custom animation, physics, or elastic interaction | Timing, easing, and feel are not inferable from prose |
| Performance-critical custom view rendering | Large datasets, real-time updates, and touch-scaled drawing need explicit performance targets |
| Non-standard sensor or peripheral integration | Bluetooth LE profiles and custom hardware protocols require device-specific specification |
| Offline synchronization with conflict resolution | Conflict semantics are application-specific and cannot be assumed |
| Densely interconnected business rules | Interacting edge cases are rarely stated completely in prose |
| Accessibility beyond standard semantics | Announcement order and custom traversal for non-standard layouts require explicit direction |
| Specific cryptographic or key-management methodology | Security design must be specified, never inferred |

This list records where inference is unreliable. It is not a list of unsupported features: each remains implementable when the user supplies the missing specification, and a clarifying question under §69.11's clarification gate is the correct first response when the request is otherwise well-formed.

Declaring the ceiling honestly is required by the capability-status vocabulary of §5.6. Reporting `SUPPORTED` for a capability whose implementation was silently simplified is a contract violation regardless of whether an APK was produced.

---

### 5.5 Generated-target invariant

The generated application target is Android and only Android. This is a machine-checked invariant, not a stated intention:

```text
Project.targetPlatforms == ["android"]        for every project, at every revision
```

The runtime must reject at construction any project whose `targetPlatforms` is empty, contains any value other than `android`, or contains `android` alongside another platform. Generic platform fields exist so the data model is stable, never so a second target can be introduced by configuration.

A field, template, resolver path, worker role, or capability that would produce a non-Android deployable is out of scope regardless of how it is labelled. Framework choices that run on Android — Kotlin, Java, Jetpack Compose, Android Views, NDK/CMake native modules — are native implementation styles selected by the resolver, not additional targets. Cross-platform application frameworks, JavaScript hybrid runtimes, and web deliverables are out of scope (ADR-257).

### 5.6 Android Capability Coverage Matrix

Every Android capability supported by product intent must belong to one of:

| Status | Meaning |
|---|---|
| **SUPPORTED** | Explicit implementation contract, validation path, recovery behavior, and fixture evidence exist. |
| **SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS** | Implementation exists but requires SDK, device, vendor, or toolchain capabilities that may be absent. |
| **DEGRADED** | Capability can operate with a documented reduced behavior. |
| **USER_REQUIRED** | Required credential, device, hardware, approval, or external dependency is unavailable. |
| **UNAVAILABLE** | The current runtime cannot safely provide the capability. |
| **PLANNED** | Accepted product scope but lacks an implemented runtime contract. |

`PLANNED` in the product capability registry means product certification maturity, not "no source implementation exists." A capability may have source code and partial implementation but still be `PLANNED` until its complete contract chain, validation path, recovery behavior, and fixture evidence exist.

Certification scope is explicit: `DOCUMENTATION_CERTIFIED` means contract-graph, canonical-identity, and traceability checks pass; `RUNTIME_CERTIFIED` means the applicable executable fixture and runtime evidence pass; and `PRODUCT_COMPLETED` means the user’s `GoalContract` completion predicate passes. The unqualified word “certified” must not be used to conflate these scopes.

A model response, worker claim, template existence, or code generation attempt does not make a capability SUPPORTED. A capability becomes SUPPORTED only when its implementation contract, validation path, recovery behavior, and fixture evidence exist.

These statuses describe evidence for a registered capability profile; they are not a guarantee of success under arbitrary host, provider, SDK, device, vendor, dependency, signing, or policy conditions. When such conditions prevent completion, the runtime must report the applicable environment or policy status rather than silently narrowing the intent or claiming universal success.

The runtime must report the current status of each capability in the preflight report and must not claim SUPPORTED status for any capability whose fixture evidence is missing.

The §5.6 status is a **derived, product-facing projection**; it is never stored as an independent fact. Its input is the internal `CapabilityMaturity` of the capability's selected profile (§5.7.2) together with that profile's current environment evidence, and the derivation is total and deterministic:

| `CapabilityMaturity` (§5.7.2) | Environment condition | Derived §5.6 status |
|---|---|---|
| `SPECIFIED` or `IMPLEMENTED` | any | `PLANNED` |
| `VERIFIED` or `CERTIFIED` | every required environment entry of the profile is present and the evidence was produced on the declared device matrix | `SUPPORTED` |
| `VERIFIED` or `CERTIFIED` | a required SDK, device, vendor, or toolchain capability may be absent, or evidence exists only for a subset of the device matrix (§59.2 primary-profile rule) | `SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS` |
| `DEGRADED` | any | `DEGRADED` |
| `BLOCKED` | a credential, device, hardware, approval, or external dependency is the blocker | `USER_REQUIRED` |
| `BLOCKED` | any other blocker, or `UNKNOWN` maturity | `UNAVAILABLE` |

`CapabilityMaturity` is written only by `CapabilityPromotionAuthority` (§5.7.9); the §5.6 status is recomputed from it by the same deterministic classifier that produces the preflight report, so the two vocabularies cannot disagree. `AndroidCapabilityProfile.status` (§5.7.1) holds the derived §5.6 value for that profile, and the registry `Status` column below holds it for the capability's selected profile.


### 5.7 Capability Registry

The §5.6 matrix defines capability *status*. This section defines capability *identity* and is the addressing source for the traceability chain of §67.3 and the reachability rule of §67.10.

Every user-facing product capability has a stable `CapabilityId`. A capability that is not registered here does not exist for certification purposes, and a contract that no registered capability requires is subject to the orphan rule of §67.10.

| CapabilityId | Requirement | Required contracts | Test id | Evidence id | Status |
|---|---|---|---|---|---|
| CAP.ANDROID.GENERATE | Generate a working Android application from product intent | CONTRACT.RUNTIME.SCOPE, CONTRACT.RUNTIME.PROMPT_CONTRACT, CONTRACT.RUNTIME.AUTHORITY, CONTRACT.RUNTIME.EVIDENCE, CONTRACT.RUNTIME.WORKSPACE, CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | TEST-GEN-001 | EV-GEN-001 | PLANNED |
| CAP.ANDROID.LIVE_PREVIEW | Show a revision-bound, evidence-backed Android runtime preview and reconstruct it after interruption | CONTRACT.RUNTIME.PREVIEW_SYNC | TEST-PSYNC-001 | EV-PSYNC-001 | PLANNED |
| CAP.ANDROID.FRONTEND_CONTROL_PLANE | Operate the desktop UI through authenticated commands, durable projections, replay, and typed errors | CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE | TEST-FCP-001 | EV-FCP-001 | PLANNED |
| CAP.ANDROID.APK_DELIVERY | Deliver a locally verified Android artifact with complete signing, validation, promotion, copy, and post-copy provenance | CONTRACT.RUNTIME.APK_EXPORT | TEST-APK-001 | EV-APK-001 | PLANNED |
| CAP.ANDROID.BACKGROUND_CONTINUITY | Continue, recover, reconcile, or safely stop autonomous work across UI, host, device, and provider interruptions | CONTRACT.RUNTIME.BACKGROUND_CONTINUITY | TEST-BG-001 | EV-BG-001 | PLANNED |
| CAP.ANDROID.RESOURCE_AWARE_AUTONOMY | Run autonomous Android work under physical resource integrity, adaptive scheduling, and backpressure, with AI usage recorded as telemetry only | CONTRACT.RUNTIME.RESOURCE_INTEGRITY | TEST-RESOURCE-001 | EV-RESOURCE-001 | PLANNED |
| CAP.ANDROID.TRUSTED_EXTENSIONS | Use skills, MCP-compatible tools, and plugins only after trust, provenance, permission, and revocation checks | CONTRACT.RUNTIME.AGENT_TRUST | TEST-TRUST-001 | EV-TRUST-001 | PLANNED |
| CAP.ANDROID.CONTEXT_GOVERNANCE | Compact and cache context without evicting constraints, corrupting lineage, or hiding provider telemetry | CONTRACT.RUNTIME.CONTEXT_GOVERNANCE | TEST-CONTEXT-001 | EV-CONTEXT-001 | PLANNED |
| CAP.ANDROID.RUNTIME_INTEGRITY | Report applicable Android runtime integrity, ANR, battery, Doze, and device signals with honest coverage | CONTRACT.RUNTIME.ANDROID_INTEGRITY | TEST-INTEGRITY-001 | EV-INTEGRITY-001 | PLANNED |
| CAP.ANDROID.LONG_HORIZON | Continue a multi-session project without losing settled decisions | CONTRACT.RUNTIME.MEMORY, CONTRACT.RUNTIME.CONTEXT | TEST-MEM-001 | EV-MEM-001 | PLANNED |
| CAP.ANDROID.PARALLEL | Run multiple workers on interdependent code without incoherent merges | CONTRACT.RUNTIME.WORKSPACE, CONTRACT.RUNTIME.RESERVATION | TEST-RES-001 | EV-RES-001 | PLANNED |
| CAP.ANDROID.USER_COEDIT | Let the user edit project files during an active autonomous run | CONTRACT.RUNTIME.RECONCILIATION | TEST-RCN-001 | EV-RCN-001 | PLANNED |
| CAP.ANDROID.E2E_VERIFY | Verify stateful application behavior, not first-screen appearance | CONTRACT.RUNTIME.E2E, CONTRACT.RUNTIME.EVIDENCE | TEST-E2E-001 | EV-E2E-001 | PLANNED |
| CAP.ANDROID.QUALITY_GATE | Prevent unverified mutations from reaching a deliverable | CONTRACT.RUNTIME.VERIFICATION, CONTRACT.RUNTIME.SPECULATION | TEST-VER-001 | EV-VER-001 | PLANNED |
| CAP.ANDROID.REGRESSION_REPAIR | Repair a regression at its cause without broad regeneration | CONTRACT.RUNTIME.LOCALIZATION | TEST-LOC-001 | EV-LOC-001 | PLANNED |
| CAP.ANDROID.SECURE_RELEASE | Produce a packaged artifact with verified dependencies and provenance | CONTRACT.RUNTIME.SUPPLY_CHAIN | TEST-SEC-001 | EV-SEC-001 | PLANNED |
| CAP.ANDROID.DEVICE_COVERAGE | Report honest verification coverage across an emulator profile matrix | CONTRACT.RUNTIME.DEVICE_MATRIX | TEST-DEV-001 | EV-DEV-001 | PLANNED |
| CAP.ANDROID.LIVE_STEER | Change direction mid-run, inspect runtime state, and plan within host capacity | CONTRACT.RUNTIME.DIRECTIVE, CONTRACT.RUNTIME.DEBUGGER, CONTRACT.RUNTIME.PROFILING | TEST-DIR-001 | EV-DIR-001 | PLANNED |
| CAP.ANDROID.AUTOMATED_START | Begin work from an authenticated external event | CONTRACT.RUNTIME.TRIGGER | TEST-TRG-001 | EV-TRG-001 | PLANNED |
| CAP.ANDROID.SKILL_WORKFLOW | Apply reusable domain workflows without granting new permissions | CONTRACT.RUNTIME.SKILL | TEST-SKL-001 | EV-SKL-001 | PLANNED |
| CAP.ANDROID.AUTONOMOUS_REASONING | Decide what to do next from evidence, and delegate within bounded authority | CONTRACT.RUNTIME.REASONING | TEST-RSN-001 | EV-RSN-001 | PLANNED |
| CAP.ANDROID.DEEP_PROBLEM_SOLVING | Spend additional progress-governed reasoning to solve a hard defect instead of guessing | CONTRACT.RUNTIME.DELIBERATION | TEST-DEL-001 | EV-DEL-001 | PLANNED |
| CAP.ANDROID.CERTIFIED_RELEASE | Promote a release only when runtime invariants hold and platform capability states (host, target, validation, certification) are truthful and evidence-bound | CONTRACT.RUNTIME.INVARIANTS, CONTRACT.RUNTIME.INTEGRATION_BOUNDARY, CONTRACT.RUNTIME.PLATFORM_CAPABILITY, CONTRACT.RUNTIME.AGENT_BUILDABILITY | TEST-INV-001 | EV-INV-001 | PLANNED |
| CAP.PLATFORM.CAPABILITY_TRUTH | Classify and report build, cross-build, and target-runtime capability states truthfully, with host, target, validation, and certification kept distinct and evidence-bound | CONTRACT.RUNTIME.PLATFORM_CAPABILITY | TEST-PLAT-001 | EV-PLAT-001 | PLANNED |
| CAP.ANDROID.CONTENT_INTELLIGENCE | First-class product-content generation, revision, consistency, localization, accessibility, and content validation | CONTRACT.RUNTIME.CONTENT_INTELLIGENCE | TEST-CONTENT-001 | EV-CONTENT-001 | PLANNED |
| CAP.ANDROID.CONVERSATION_CONTEXT | Durable conversation state connecting messages, attachments, requirements, decisions, suggestions, active goal, project revision, and task lineage | CONTRACT.RUNTIME.CONVERSATION_CONTEXT | TEST-CONV-001 | EV-CONV-001 | PLANNED |
| CAP.ANDROID.CHANGE_INTELLIGENCE | Explain every committed ConstructionTransaction through a revision-bound change-impact report | CONTRACT.RUNTIME.CHANGE_INTELLIGENCE | TEST-CHANGE-001 | EV-CHANGE-001 | PLANNED |
| CAP.ANDROID.AI_FEATURES | Govern LLM and generative AI capabilities in generated Android applications | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY, CONTRACT.RUNTIME.E2E | TEST-AIFEAT-001 | EV-AIFEAT-001 | PLANNED |

Capability status uses the §5.6 vocabulary. `PLANNED` here means the capability has an accepted contract chain but no implemented runtime; it must not be reported as `SUPPORTED` until its test id produces its evidence id, per §67.5.

### 5.7.1 Internal capability-profile identity

Capability status is not sufficient to identify the exact Android environment in which a capability was certified. Every implementation profile used for planning, validation, or support reporting must have a stable internal `ProfileId` and a durable profile record containing:

> **Schema projection:** `AndroidCapabilityProfile` is defined in `nirman-schemas.md` §1.1. Owner: BS §5.7.1.

`toolchainLock` defines the concrete Android toolchain versions pinned for this profile: AGP, Gradle wrapper, JDK vendor + major, compileSdk, targetSdk, minSdk, Build Tools, Kotlin, Compose BOM, and NDK when applicable. The lock MUST be resolved and recorded per project revision and MUST contribute to the environment fingerprint that binds preview and evidence currentness (CLAUSE.PLATFORM.EVIDENCE_ENV_BINDING, CLAUSE.PREVIEW_SYNC.IDENTITY_MATCH). A pinned JDK MUST be used with a per-process JAVA_HOME; Nirman MUST NOT depend on or mutate the machine-wide JAVA_HOME. These versions have hard mutual constraints — a given AGP requires a minimum Gradle and a specific JDK major and caps usable compileSdk. Incompatible combinations MUST be rejected at preflight naming the violated constraint, before any build starts. Record concrete versions as the CURRENT lock with an explicit revision date, not as permanent truth.

A profile may describe an internally selected composition of Java, Kotlin, Compose, Views, NDK/CMake native modules, device APIs, or mixed native technologies. It is an implementation identity, not a user-facing template, archetype, starter project, or framework picker. Android technologies and frameworks are implementation mechanisms; certification occurs against capability profiles, not individual framework names. `SUPPORTED` or `SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS` may be reported only for the declared profile and its evidence; support must not be generalized to every possible Android project.

### 5.7.2 Canonical maturity and operational state separation

Capability maturity, product lifecycle, assurance, integration operationality, signing, artifact, preview, and delivery are separate state dimensions. They MUST NOT be represented by one overloaded status field or inferred from model text.

```text
ProductLifecycleState = CREATED | PLANNING | SYNTHESIZING | IMPLEMENTING |
                        PREVIEWING | VALIDATING | RECOVERING | PACKAGING |
                        COMPLETED | BLOCKED | USER_REQUIRED | CANCELLED |
                        SAFELY_FAILED
AssuranceState        = UNKNOWN | PREDICTED | SIMULATED | OBSERVED | VERIFIED |
                        CERTIFIED | STALE | INVALIDATED
CapabilityMaturity    = SPECIFIED | IMPLEMENTED | VERIFIED | CERTIFIED |
                        DEGRADED | BLOCKED | UNKNOWN
IntegrationState      = NOT_REQUIRED | SPECIFIED | CONFIGURED | REACHABLE |
                        FUNCTIONAL | DEGRADED | USER_REQUIRED | UNAVAILABLE |
                        BLOCKED | UNKNOWN
SigningState          = NOT_REQUIRED | UNSIGNED_DEBUG | CONFIGURED |
                        AUTHORIZED | IN_PROGRESS | SIGNED_OBSERVED |
                        INSPECTED | FAILED | BLOCKED | UNKNOWN
DeliveryState         = NOT_REQUESTED | ELIGIBLE | EXPORTING | EXPORTED |
                        DELIVERED | FAILED | BLOCKED | UNKNOWN
CompletionState       = NOT_EVALUATED | NOT_COMPLETE | COMPLETED | BLOCKED |
                        USER_REQUIRED | INVALIDATED
SessionProviderMode   = PLANNING_ONLY | PROVIDER_CONFIGURED | PROVIDER_VALIDATED |
                        OFFLINE
ReproducibilityLevel  = UNKNOWN | INPUTS_RECORDED | REBUILD_MATCHED |
                        BIT_FOR_BIT_VERIFIED | NOT_REPRODUCIBLE
```

`ReproducibilityLevel` is the value set of the `reproducibilityLevel` field on `AndroidCapabilityProfile` (§5.7.1) and `ArtifactSet` (technical architecture §36.4); `REBUILD_MATCHED` and `BIT_FOR_BIT_VERIFIED` are reached only from an observed rebuild whose artifact hashes were compared, never from a declared policy.

`CompletionState` is the value set of `CompletionDecision` and of the `completionState` field on `AutonomousAndroidSession` (§29.2; technical architecture §34). It is written only by the sole completion evaluator of §5.7.7: `NOT_EVALUATED` until the evaluator has run for the current revision; `NOT_COMPLETE` when the goal contract is not satisfied, including a technically certified artifact whose mandatory integration is unavailable; `COMPLETED` only when every §5.7.7 condition holds; `BLOCKED` and `USER_REQUIRED` for an unresolved blocking contradiction or a decision the user must make; `INVALIDATED` when a §5.7.4 dependency change retires a prior `COMPLETED`. `ProductLifecycleState.COMPLETED` mirrors `CompletionState.COMPLETED` and is never set ahead of it.

`SessionProviderMode` is the value set of `AutonomousAndroidSession.providerMode` (§29.2; technical architecture §34) and describes the availability of Nirman's external provider-backed model path only. Nirman has no local model-inference path.

`PLANNING_ONLY` is the §4.2 path with no validated external `ProviderProfile`: project creation, opening, inspection, environment diagnostics, checkpoints, undo, preview of an already-built revision, structured requirement capture, and other deterministic local facilities remain available. Any operation that specifically requires an external provider-backed model is reported as `USER_REQUIRED` with provider setup as the resolution.

`PROVIDER_CONFIGURED` means an external `ProviderProfile` is selected but its current credentials, base URL, model ID, or compatibility mode has not passed validation. It permits the same non-external-model work available to `PLANNING_ONLY`.

`PROVIDER_VALIDATED` means the selected external provider profile has passed the required validation. Goal Mode and external-provider-backed model operations require it.

`OFFLINE` means the validated external provider endpoint is currently unreachable. Deterministic local facilities may continue where their contracts permit; operations that require model inference wait, recover, or surface their existing provider-path requirement under the provider recovery policy.

The mode is derived by the control plane from the selected external provider profile and provider-bridge state.

`RUNNING` describes lifecycle or process activity; it does not imply `OBSERVED`, `VERIFIED`, or `COMPLETED`. `DELIVERED` proves a successful local handoff, not that every optional integration or release-signing condition passed. `CERTIFIED` is permitted only after the required executable fixtures and evidence gates pass.

`SessionProviderMode` is never a global prerequisite: a `PLANNING_ONLY` or `PROVIDER_CONFIGURED` session is a complete, valid session, and it is never a global prerequisite for non-model features.

### 5.7.3 Canonical artifact and delivery policy

The minimum local Android deliverable is an installable APK. AAB generation is an optional separately declared release artifact and is never implied by APK completion. A task MUST declare its `PackagingProfile` before packaging:

> **Schema projection:** `PackagingProfile` is defined in `nirman-schemas.md` §1.2. Owner: BS §5.7.3.

Every artifact belongs to an `ArtifactSet` with a shared source revision, asset manifest, toolchain lock, environment identity, validation policy, and evidence ledger. An optional AAB is a separate artifact record with its own signing, inspection, and promotion evidence. The runtime MUST NOT use the phrase “APK” as an undefined completion condition.

### 5.7.4 Evidence dependencies and cascading invalidation

Evidence is a dependency graph rather than an unqualified list. The canonical chain is:

```text
Observation → EvidenceRecord → ValidationResult → CertificationDecision → CompletionDecision
```

Each evidence node MUST record source event, operation, session, project revision, checkpoint, artifact or preview identity when applicable, device and toolchain identity when applicable, validation-policy version, freshness interval, dependency IDs, supersession, and invalidation reason; these are fields of the canonical `EvidenceRecord` (technical architecture §23.3), not annotations kept beside it. If a source revision, asset manifest, toolchain lock, emulator session, dependency snapshot, validation policy, or required integration changes, every dependent evidence and completion claim MUST be invalidated unless independence is proven by the dependency graph.

`PreviewPromotionGate`, `ArtifactAuthority`, `AndroidQualityGate`, and the completion evaluator MUST consume the same dependency and invalidation relation. A model claim, plan record, simulated result, or isolated worker statement is never completion evidence.

### 5.7.5 Required integration operationality

A required outbound API, authentication service, database service, or other external integration MUST declare its minimum acceptable operational state. Every required integration and every operation that crosses a process, IPC, device, provider, credential, workspace, artifact, or external-service boundary MUST also declare an `IntegrationBoundaryContract`. Client code existing in the project, a successful build, or a successful app launch does not prove that the integration is functional.

Operationality is multidimensional. `CONFIGURED` does not imply valid credentials, `REACHABLE` does not imply authentication, `AUTHENTICATED` does not imply functional behavior, and `FUNCTIONAL` does not imply that the user’s acceptance criteria have passed.

> **Schema projection:** `IntegrationOperationality` is defined in `nirman-schemas.md` §1.3. Owner: BS §5.7.5.

The minimum acceptable state is recorded as `requiredOperationality` on the integration's declaration (`AndroidServiceIntegration`, technical architecture §74.1) and is compared against `aggregateState` in this order: `CONFIGURED` < `REACHABLE` < `FUNCTIONAL`; `ACCEPTED` acceptance is expressed by `acceptanceState`, and `DEGRADED`, `USER_REQUIRED`, `UNAVAILABLE`, `BLOCKED`, and `UNKNOWN` never satisfy a required state of `CONFIGURED` or above. For example, an endpoint returning `401 Unauthorized` may be `CONFIGURED` and `REACHABLE` while remaining unauthenticated and non-functional. When safe test access is unavailable, the runtime MUST report `USER_REQUIRED`, `UNAVAILABLE`, `BLOCKED`, or `UNKNOWN`; it MUST NOT report complete merely because local code compiled.

### 5.7.5a External integration credential lifecycle

When an Android feature requires a credential, project identifier, client
registration, signing material, or other externally provisioned integration
input, the runtime MUST detect that dependency from the selected
AndroidServiceIntegration and its authenticationProfileRef/credentialReference.
It MUST NOT invent, fabricate, or silently omit the required external
configuration.

The runtime MUST classify the dependency before attempting functional
validation. If the required credential or external project configuration is
absent, the integration MUST become USER_REQUIRED and the task MUST retain the
exact missing dependency, affected integrationId, and reason. Independent
requirements MUST continue.

When the user supplies the required value, Nirman MUST store only a secure
credential reference in durable Nirman state and project configuration; raw
secrets MUST NOT be written to source files, logs, prompts, evidence summaries,
or exported source unless the user explicitly supplies a non-secret project
configuration value that is safe to persist.

Nirman may provide guidance for creating or configuring the user's external
service project, but it MUST NOT claim that Nirman created, owns, or
authenticated an external provider project unless authoritative evidence
proves that action. A generated application with missing external credentials
MUST NOT be represented as FUNCTIONAL or COMPLETED merely because its local
build, installation, or emulator execution succeeds.

`providerCircuitState` is `CLOSED | OPEN | HALF_OPEN`. `OPEN` prevents new provider requests for the affected provider/model route while preserving eligible non-provider work. `HALF_OPEN` admits only the configured health/probe operation. A successful probe returns to `CLOSED`; failed probe remains `OPEN`. Provider stream recovery is resumable only where the adapter protocol supplies a resume identity; otherwise the logical request remains durable and is retried only after reconciliation/idempotency checks.

### 5.7.5b External integration credential & configuration classification

Integration values required by generated Android applications MUST be classified into one of four mutually exclusive storage and delivery classes:

1. `PUBLIC_CLIENT_CONFIG`: Provider-restricted client identifiers (e.g. Google Maps Android API keys restricted by package name and SHA-1 certificate fingerprint, Firebase `google-services.json` client configuration fields, OAuth client IDs). Permitted in source resources, Gradle manifests, or build placeholders; provider-side restriction (package and signing fingerprint) MUST be verified and recorded as an evidence reference.
2. `BUILD_INJECTED`: Secrets supplied by the supervisor environment at build time (e.g. CI signing tokens, private repository credentials). Injected into build environments via transient environment variables or Gradle project properties; strictly forbidden from Git commits, source files, prompt context, logs, or SBOM manifests. Verified present via APK inspection before build promotion.
3. `RUNTIME_USER_SECRET`: User-entered secrets supplied dynamically in the running Android application (e.g. end-user API keys, private tokens). Must be collected via user UI prompts and persisted exclusively via Android Keystore-backed `EncryptedSharedPreferences` or encrypted SQLite Room storage.
4. `SERVER_HELD_SECRET`: High-privilege secrets (e.g. backend master API keys, payment provider private secrets). Strictly prohibited from client-side presence, source code, APK assets, or reverse-engineerable strings. Any instruction attempting client-side integration of a `SERVER_HELD_SECRET` triggers `USER_REQUIRED` advising backend proxy delegation.

The hardcoded secret scanner (§58.2) blocks unclassified credential-like strings and any `BUILD_INJECTED` or `SERVER_HELD_SECRET` values discovered in source or decompiled APKs, while validating that `PUBLIC_CLIENT_CONFIG` items carry package/fingerprint restriction evidence.

When a generated Android application consumes an AI, LLM, inference, embedding, speech, or other model-backed service, that service is a generated-application external integration, not Nirman's own AI provider path. Its endpoint identity, authentication profile, credential reference, data-transmission policy, privacy policy, runtime behavior, and failure/recovery policy MUST remain bound to the generated application's declared `AndroidServiceIntegration`.

A generated application's AI-service configuration MUST NOT reuse Nirman's `ProviderProfile`, `SessionProviderMode`, provider credential references, `ModelGateway` lifecycle, or Nirman provider operationality state as though the application were an internal client of the Nirman provider path. Nirman's configured AI provider remains the provider for Nirman itself; any AI service consumed by the generated application is independently declared and governed.

### 5.7.6 External-effect reconciliation

Every remote or externally visible side effect MUST be represented by an `ExternalEffectRecord` with an idempotency key, target identity, authority grant, request fingerprint, request state, response reference, compensation plan, and local transaction. The record MUST reference the applicable `IntegrationBoundaryContract`. If the response is lost after transmission may have occurred, the runtime MUST reconcile by idempotency key or read-back before retrying or declaring failure. Local rollback MUST NOT be described as undoing a remote effect unless compensation evidence proves it.

### 5.7.7 Completion predicate and illegal-state rules

Certification and completion are different decisions and MUST never be treated as synonyms. `CertificationDecision` answers whether an artifact or revision satisfies the declared technical certification policy. `CompletionDecision` answers whether the user’s goal contract is satisfied, including mandatory integrations and product requirements. Therefore, `CERTIFICATION ≠ COMPLETION`: an APK may be technically certified while goal completion remains `NOT_COMPLETE` (`CompletionState`, §5.7.2) because a required backend is unavailable.

The sole completion evaluator MUST require the declared goal conditions, current mandatory evidence, valid dependencies, appropriate capability maturity, required integration operationality, preview gate when required, artifact and signing policy, reproducibility policy, and absence of blocking contradictions. At minimum, the following combinations are illegal and MUST be rejected:

- `COMPLETED` with missing or invalid mandatory evidence;
- `VERIFIED` based only on model, plan, or simulated records;
- `CURRENT` preview with stale source, artifact, asset, toolchain, or emulator identity;
- `SUPPORTED` capability without a matching certified profile or fixture evidence;
- `DELIVERED` artifact without checksum and artifact inspection;
- `FUNCTIONAL` integration without successful functional evidence;
- `SIGNED_OBSERVED` or `INSPECTED` with an unknown signing outcome;
- `CERTIFIED` profile with an expired or invalidated evidence report.

These predicates are normative. Explanatory UI text and reasoning summaries may describe them but cannot replace them.

### 5.7.8 Android target and provider-context boundaries

The generated target predicate is machine-checkable:

```text
TargetPlatformSet == {ANDROID}
project.targetPlatforms == ["android"]
```

`TargetPlatformSet` is the normative identity of the generated deployable target set; this section fixes it to `{ANDROID}`.

Supporting backend services, build tools, native modules, provider adapters, and development utilities MAY exist when required by an Android application, but no resolver path may produce a second generated deployable target. Android-only describes the generated product target, not a prohibition on supporting components. An Android service integration MUST identify its request/response schemas, authentication reference, datastore owner, privacy and network policy, functional scenarios, and required evidence; it remains a supporting dependency rather than a second generated product target. Cloud-provider context transmission is governed by a typed envelope:

> **Schema projection:** `ProviderContextEnvelope` is defined in `nirman-schemas.md` §1.4. Owner: BS §5.7.8.

Only the minimum context required for the declared purpose may be transmitted. Secrets, private reasoning, unrelated personal data, protected credentials, and excluded project content MUST be withheld. A provider response cannot broaden the envelope, permissions, target set, or completion authority.

### 5.7.9 Capability promotion, signing identity, and compatibility

Capability maturity follows a deterministic promotion chain:

```text
CapabilityEvidence
  → CapabilityValidation
  → CapabilityCertification
  → CapabilityPromotionAuthority
  → immutable promotion record
```

Workers and models may propose status changes but cannot write `SUPPORTED`, `VERIFIED`, or `CERTIFIED` directly. Promotion requires the matching profile, fixture IDs, current evidence, environment identity, and policy version.

Release signing requires an immutable binding:

> **Schema projection:** `SigningIdentityBinding` is defined in `nirman-schemas.md` §1.5. Owner: BS §5.7.9.

Contract and controller changes require an explicit compatibility record:

> **Schema projection:** `ContractCompatibility` is defined in `nirman-schemas.md` §1.6. Owner: BS §5.7.9.

A candidate controller or contract migration cannot be promoted until compatibility, migration, replay, restart, rollback, and evidence-invalidation fixtures pass.

## 6. High-Level Architecture

Nirman should be composed as a Windows-first desktop application with independent internal modules. The architecture should allow the project runtime and agent system to evolve without coupling the interface to one particular AI provider.

```text
┌────────────────────────────────────────────────────────────┐
│                      Nirman Desktop App                 │
├────────────────────────────────────────────────────────────┤
│ Chat Workspace │ File Tree │ Editor │ Preview │ Logs │ UI   │
├────────────────────────────────────────────────────────────┤
│             Application State and Project Context            │
├────────────────────────────────────────────────────────────┤
│      Agent Orchestrator and Structured Tool Protocol         │
├────────────────────────────────────────────────────────────┤
│ Provider Adapter │ Project Index │ Policy Engine │ Checkpoint │
├────────────────────────────────────────────────────────────┤
│ Local Runtime: JDK │ Gradle │ Android SDK │ Build Tools      │
├────────────────────────────────────────────────────────────┤
│ Android project │ Android runtime │ Views / Compose │ APK artifacts │
└────────────────────────────────────────────────────────────┘
```

### 6.1 Desktop shell

The desktop shell should use C#/.NET + WinUI 3. The shell is responsible for opening project folders, communicating with the local runtime, presenting native dialogs, storing secure credentials through the operating-system keychain, and managing application-level settings.

### 6.1.1 Windows host process contract

Nirman has exactly one user-facing product/application identity.

Production deployment consists of:
- `Nirman.exe` — visible Windows desktop client
- `NirmanSupervisor.exe` — headless local runtime
- `NirmanWorker.exe` — the reasoning host the supervisor spawns for each worker lease; a disposable internal process with no authority, no window, no credential, and no file, network, or process access of its own (TA §3.5; ADR-222)

These are not separate user-facing applications. Exactly these three executables exist; every other process Nirman runs is an external tool it supervises.

Required invariants:
1. One installer/package installs all three executables.
2. One product identity is presented to the user.
3. Supervisor has no normal user-facing window.
4. Supervisor requires no manual launch/configuration.
5. Nirman automatically starts/reconnects to the compatible supervisor.
6. UI closure/minimization does not terminate eligible autonomous tasks.
7. UI restart reconnects to durable supervisor state.
8. Supervisor and UI versions must remain compatibility-bound.
9. Supervisor lifecycle failures must be recoverable and visible through Nirman.
10. The user must never need to operate the supervisor independently.
11. The stable launcher/controller of the self-development loop (ADR-039) is the update-controller bootstrap stage of `NirmanSupervisor.exe`, not a separate executable; it owns the active-version pointer and update lock, and `Nirman.exe` never promotes or rolls back versions (TA §25.2, §57.4).
12. Every worker is a `NirmanWorker.exe` process, one per worker lease, that reaches the model, the workspace, tools, and the emulator only through the supervisor; a worker is never a thread or task inside `Nirman.exe` or `NirmanSupervisor.exe`, and the supervisor never hosts worker reasoning in-process (TA §3.5).

### 6.2 Frontend interface

The frontend should contain the chat workspace, project selector, file tree, editor, preview frame, terminal panel, test panel, provider settings, environment diagnostics, and export controls.

The interface should maintain a clear distinction between generated text and executed actions. A message saying that a command will run is different from a confirmed command result, and the interface must represent those states separately.

### 6.3 Local runtime

The local runtime manages Android project processes and development tools. It should be responsible for managing Gradle and Android build processes, reading Logcat and process output, enforcing timeouts, checking ports, managing emulators and devices, running tests, capturing screenshots, and collecting APK artifacts.

It should never assume that a tool exists. Before invoking a command, it should verify the required executable and display a diagnostic if the environment is incomplete.

### 6.4 Agent orchestrator

The agent orchestrator should be a stateful task engine rather than a single prompt call. It should maintain:

| State category | Examples |
|---|---|
| User intent | Original request, clarifications, acceptance criteria |
| Project context | Framework, files, dependencies, scripts, environment |
| Current plan | Tasks, dependencies, completed steps, blocked steps |
| Execution history | Commands, outputs, errors, screenshots, test results |
| Change history | Checkpoints, diffs, restored versions |
| Provider state | Selected model, capabilities, token limits, failures |
| Safety state | Approved paths, commands, network permissions, resource requirements |

### 6.5 Project context and indexing

Nirman should not send the entire project to the model on every request. It should maintain a lightweight index of files, symbols, routes, components, configuration, scripts, and recent changes. The context selector should retrieve only the files and summaries relevant to the current task. That index is `ProjectIndex` (technical architecture §47.6; ADR-265), the supervisor-owned, revision-anchored retrieval substrate; it is advisory for candidate discovery and never authoritative over repository source (ADR-264).

The project index should be refreshed after manual edits, generated changes, dependency installation, and branch or checkpoint changes. `ProjectIndex` owns all four triggers and MUST update incrementally; a full rebuild after every action is prohibited (§80.2).

`ProjectIndex` MUST expose, for the active revision, how much of the eligible file set the served generation covers and how fresh it is, and every query result MUST carry that qualification. Content drawn from an incomplete, stale, rebuilding, or unreadable index MUST carry the condition that qualifies it. A rejected index query MUST be reported as rejected together with its fallback, never as an empty candidate set, so that the absence of a candidate is never mistaken for the absence of a match. Index availability is reported in the registered four-state platform-capability vocabulary of §79.4, and it is an operational status of the index, not a lifecycle: it is not a `TaskExecutionState` (§26.14) value and not a `ProductLifecycleState` (§33.2) value, and it commits no lifecycle transition (technical architecture §47.6). When the index cannot answer, the deterministic direct scan of repository source remains available and authoritative (ADR-264 rule 6), and degraded index availability MUST NOT block valid work or act as a usage control (ADR-218).

Index construction is an ordered, revision-bound sequence — enumerate and classify, fingerprint, segment, publish atomically, reconcile — and `ProjectIndex` reuses the technical architecture §47.1 classification, its SHA-256 content digests, and its Merkle DAG rather than maintaining a second Merkle structure or a second digest algorithm. It segments on the language adapters' existing parses rather than introducing a second parser, and region-level reuse is keyed on region content and structural identity, never on byte offset or line span, so that an insertion above a region does not invalidate it (ADR-266). Publication is atomic, and a reconciliation mismatch against a cold rebuild at the same revision is a defect, not a warning.

### 6.6 Checkpoint and recovery system

Before an autonomous task changes multiple files, Nirman should create a checkpoint. A checkpoint should record the project revision, task description, generated plan, provider identity, and changed-file set.

The user should be able to undo the whole task, restore a previous checkpoint, or inspect a file-by-file diff. Git should be used where available, but Nirman should still provide understandable recovery behavior for projects that are not yet Git repositories.

---

## 7. Agent Tool Protocol

The AI model should interact with Nirman through structured tools. The model should not directly receive an unrestricted terminal or filesystem interface.

### 7.1 Required tools

| Tool | Function |
|---|---|
| `inspect_project` | Detect framework, scripts, dependencies, entry points, and project health |
| `search_files` | Find relevant files and symbols using paths, text, or patterns |
| `read_file` | Read selected file content with line ranges |
| `write_file` | Create a new file inside the approved workspace |
| `patch_file` | Apply a targeted modification to an existing file |
| `delete_file` | Remove a file only after approval or policy validation |
| `create_checkpoint` | Save a reversible project state |
| `run_command` | Execute an approved local command with timeout and output capture |
| `start_preview` | Start the development server and return its address |
| `stop_preview` | Stop a Nirman-managed development process |
| `capture_screenshot` | Capture the current preview for visual inspection |
| `run_checks` | Run linting, type checks, tests, and build validation |
| `show_diff` | Return changed files and a human-readable summary |
| `export_project` | Create a source/workspace export or a declared build artifact |

This list is closed for the file, command, and preview surface it covers: the tools above are the complete set of model-facing tools for those operations, and an action requiring any other such tool is not available to the model through this protocol. Device and build work is not in this list because it reaches exactly one execution surface each — the Nirman-managed Android device adapter and the build adapter (CLAUSE.PREVIEW_SYNC.ADAPTER_BOUND) — and reaches it by worker delegation, not by a model-initiated tool call. The UI command registry states its own closure in the same form.

**Service-side work needs no operation outside this list, and the reason is worth stating so it is not re-derived.** A supporting backend or service is authored as files: a schema change is a `BUILD_CONFIG` file edit reached through `write_file` and `patch_file`, dependency installation is already an `OperationCapability` (technical architecture §46.2), and a migration is written rather than applied to a server the user owns. A credential reference is supplied by the user and resolved by the supervisor, which owns credential custody — workers and generated-project processes must not receive the credential store, so an agent-side operation to create one must not exist. Deployment configuration is emitted as files naming a target the user owns; Nirman does not stand up, operate, or depend on a Nirman-operated hosted service, and no resolver path may produce a second generated deployable target (§5.7.8). A tool identifier a skill lists in `requiredTools` is descriptive only: that vocabulary is open, carries no authority, grants nothing, and no canonical document defines or closes it, so it is never evidence that an operation is missing (BS §79.7).

**Operation classes and how each is reached.** §7.1 is the model-facing subset, not the whole surface. A reader who takes the fourteen tools as the entire agent surface will conclude the system is under-specified, so the classes and their invocation paths are indexed here:

| Operation class | Reached by | Owner |
|---|---|---|
| File authoring, command execution, preview lifecycle, checkpoint, export | model tool call | §7.1 |
| Android build, install, launch, interaction, and observation | worker delegation, never a model tool call | `AndroidDeviceAdapter` (SCHEMAS §2.68, 28 operations), `AndroidBuildAdapter` (SCHEMAS §2.69, 4) |
| Build-config, dependency, version-catalog, manifest, navigation, theme, and resource changes | a typed change request through a reservation and a commit barrier | `SharedSurfaceChangeRequest` (SCHEMAS §1.77): eleven change kinds across nine shared surfaces |
| Build and resource synthesis | worker-hosted module | `GradleConfigSynthesizer`, `ManifestPermissionDeriver`, `ShrinkerRuleGenerator` |
| Static analysis and validation before commit | automatic pre-commit gate | API-level, taint, and analyzer diagnostics rejected at pre-commit |
| Artifact promotion, signing, completion, and credential resolution | supervisor authority, not agent-invocable | `LifecycleAuthority`, signing and evidence authorities |

A capability in any row is reachable by the mechanism named in that row, and a class absent from this table has no defined path. Adding an operation means adding a row here as well as the operation itself. This table names classes rather than enumerating components, because a specific component's reachability is already stated in its own row of the component and authority registry (technical architecture §57.12): that row records what the component owns, which durable records it commits, and, where it commits none, the reason — a pre-commit verification gate, a read-only facade that routes on demand, or a worker-hosted module. A reader resolving one component reads its registry row rather than this table.

`export_project` does not make a ZIP or Git bundle a deployment artifact. Source and project access remain user-owned workspace operations. Deployment delivery is governed separately by `PackagingProfile`: an installable APK is required for local completion, and AAB is produced only when an explicitly declared packaging profile requires it.

### 7.2 Agent task lifecycle

```text
1. Receive user request.
2. Inspect project and identify the current state.
3. Extract requirements and acceptance criteria.
4. Ask clarifying questions only when necessary.
5. Produce an implementation plan.
6. Create a checkpoint.
7. Apply small, logically grouped file changes.
8. Run the preview or relevant development process.
9. Run checks and inspect errors.
10. Capture and inspect a screenshot when visual behavior matters.
11. Repair detected issues within the configured attempt limit.
12. Present the final diff, checks, warnings, and remaining work.
```

### 7.3 Failure handling

The agent should classify failures instead of blindly retrying. Useful categories include missing tool, dependency failure, syntax error, type error, runtime error, visual issue, permission issue, network failure, provider failure, and ambiguous requirement.

If the same failure appears repeatedly, the agent should stop and explain the problem. It should include the relevant command, error output, suspected cause, attempted fixes, and the specific user action required.

---

## 8. AI Provider Configuration

### 8.1 Provider settings requirements

Nirman should allow users to configure their own AI provider without changing application code.

| Configuration field | Required behavior |
|---|---|
| Provider label | User-defined friendly name |
| Compatibility mode | One of `OPENAI_COMPATIBLE` or `ANTHROPIC_COMPATIBLE`, selected by the user per ADR-208 |
| Base URL | Custom provider endpoint. MUST be a network-reachable cloud endpoint; localhost, loopback, and RFC-1918 private ranges MUST be rejected at configuration time per ADR-262. |
| API key | Stored securely in the operating-system keychain |
| Chat model ID | Model used for planning and code generation |
| Vision model ID | Optional model used for screenshot and preview analysis |
| Token limit | Provider-specific output limit |
| Temperature | Optional creativity control |
| Reasoning capability | Whether the selected model supports provider-native reasoning |
| Reasoning effort levels | Provider-supported mapping for NORMAL, EXTENDED, DEEP, and EXHAUSTIVE |
| Maximum reasoning tokens | Provider-reported or configured upper bound when supported |
| Reasoning usage reporting | Whether reasoning-token or equivalent effort usage is reported, estimated, or unavailable |
| Reasoning configuration | Provider-specific settings normalized by the ModelGateway |
| Timeout | Maximum duration of one provider request; a liveness bound for a hung request, never an AI-usage or goal-duration budget |
| Enabled capabilities | Text, vision, structured output, tool calling, reasoning |
| Test connection | Sends a safe validation request. MUST pass before Save is permitted per ADR-208; changing key, base URL, model ID, or mode invalidates the prior pass and re-disables Save. |

### 8.2 Provider adapter interface

The internal provider interface must normalize differences between services. It must support text generation, structured JSON output, tool calls, vision input, streaming responses, cancellation, error normalization, capability discovery, reasoning-effort configuration, reasoning-token accounting, context-capacity discovery, and provider-specific continuation behavior.

The adapter resolves the declared compatibility mode to a request family — `OPENAI_COMPATIBLE` to Chat Completions / Responses-style, `ANTHROPIC_COMPATIBLE` to message-oriented — and both normalize to the same internal result. Anthropic-compatible endpoints carry the system prompt as a top-level parameter rather than a message role, and use distinct tool-use and tool-result block shapes; the normalizer MUST account for both without exposing the difference to workers.

The normalized provider capability descriptor must distinguish:

- native reasoning support;
- supported reasoning effort levels;
- maximum reasoning-token capacity when known;
- whether reasoning usage is provider-reported, estimated, or unavailable;
- whether reasoning effort can be changed between requests;
- whether reasoning continues across provider requests;
- whether the provider supports background or asynchronous requests.

Provider-specific reasoning controls must never be passed through as opaque authority-bearing settings. The ModelGateway maps the runtime's normalized effort request to provider-specific parameters and records the mapping.

A provider that cannot represent the requested reasoning effort must not claim that it did so. The runtime must either downgrade the effort level according to policy and record the constraint, select another approved provider/model, or terminate deliberation with a typed capability gap.

A provider adapter should return a normalized result containing the model ID, response text, tool calls, structured output, reasoning usage when available, capability metadata, usage information, finish reason, request duration, and any provider warning.

### 8.3 Privacy behavior

Nirman must clearly communicate whether project content is being sent to a cloud model. The user should be able to configure context policies that exclude selected files, folders, secrets, generated binaries, or sensitive project types.

Only the external provider-backed AI path defined by §8.1 is a model-inference path. No local, on-device, or self-hosted model runtime is part of Nirman's architecture.

### 8.4 Credential rules

API keys must not be stored in ordinary JSON settings, project files, logs, prompts, Git commits, or generated source code. The application should mask keys in all displayed output and provide a “remove credentials” action.

---

## 9. Local Execution and Environment Management

### 9.1 Local execution policy

Generated applications should execute locally. Nirman should manage only processes that it started or that the user explicitly connected to the project.

Each managed process should have a process ID, working directory, start time, command, port, environment profile, output stream, and stop action.

### 9.2 Environment diagnostics

Nirman should detect the presence and versions of tools required by the selected project type.

| Project type | Example required tools |
|---|---|
| Android Kotlin/Views project | Java, Gradle, Android Gradle Plugin, Android SDK, platform-tools, Nirman-managed local Android emulator |
| Android Jetpack Compose project | Java, Gradle, Kotlin, Compose compiler/BOM, Android SDK, Nirman-managed local Android emulator |
| Native module project (NDK/CMake) | Java, Gradle, Android SDK, NDK, CMake, Nirman-managed local Android emulator |
| Git export | Git executable and repository permissions |

The diagnostic screen should distinguish between installed, missing, outdated, misconfigured, and inaccessible tools. For the Android toolchain and the Nirman-managed local Android emulator, the state is the provisioning state of technical architecture §49.4 and the remedy is Nirman's own provisioning run, surfaced as a single action; only a tool outside that toolchain — Git, or a host build dependency the project explicitly declares — may be reported with an official installation reference.

Diagnostics are per-tool state. Platform capability state — what this host can build, cross-build, and validate for a declared target platform — is a separate classification defined by §79 and recorded in the `EnvironmentCapabilityRecord`. A tool being installed on the host does not by itself establish target-platform runtime capability, validation capability, or certification capability.

### 9.3 Process controls

The runtime should implement command timeouts, output truncation limits, process termination, port conflict detection, memory safeguards where available, and cancellation from the user interface.

Commands should be categorized as safe, reviewable, or privileged. Safe commands can run automatically within the workspace. Reviewable commands require approval according to the user’s policy. Privileged commands always require explicit approval.

Terminal execution must support persistent per-worker sessions with a working directory, environment snapshot, shell type, process group, and session identifier. The runtime must detect interactive prompts, provide a controlled input channel, apply an unattended prompt policy, and terminate or recover processes that wait for input beyond the configured liveness window. On Windows, the shell profile must explicitly identify PowerShell, `cmd.exe`, Git Bash, or another approved native-Windows shell and record the selected shell in the task evidence. The interface should show multiple worker terminals separately, with searchable rolling logs and preserved raw artifacts for long-running processes.

### 9.4 Network behavior

Network access should be visible. Dependency installation and API calls may require network access, but the user should see when it is being requested. Generated application runtime traffic should be distinguishable from Nirman’s own provider and package-manager traffic.

---

## 10. Security and Trust Model

### 10.1 Workspace boundary

By default, Nirman may read and write only inside the selected project workspace and its approved temporary build directories. Access outside that boundary requires an explicit user decision.

### 10.2 Command safety

The command runner should validate the executable, arguments, working directory, and requested permissions. It should reject suspicious path traversal, unexpected shell chaining, destructive commands, and commands that attempt to access protected locations unless the user explicitly approves them.

### 10.3 Dependency safety

The application should show which dependencies will be installed and why. It should record package versions and update the project lockfile. Dependency installation should be treated as a network operation and should be visible in the activity log.

### 10.4 Secret protection

Nirman should detect likely secrets in files and prevent them from entering model context or logs by default. It should warn before showing environment files in the editor and should never include secrets in generated explanations.

### 10.5 Release and publishing controls

Building a local artifact is different from publishing it. Nirman should require explicit confirmation before release signing, uploading, publishing, distributing, or submitting an application to an external service.

### 10.6 Auditability

The activity log should record the task ID, user request, provider, model ID, files read, files changed, commands executed, network actions, approvals, test results, and artifact paths. The log should be exportable for troubleshooting.

---

## 11. Data Model

Nirman should maintain local metadata separate from generated application source files.

### 11.1 Project record

> **Schema projection:** `Project` is defined in `nirman-schemas.md` §1.7. Owner: BS §11.1.

### 11.2 Provider profile

The canonical typed definition is §80.5.5, held as the single `ProviderProfile` block in `nirman-schemas.md`; technical architecture §24.2 cites that block without adding or renaming a field:

> **Schema projection:** `ProviderProfile` is defined in `nirman-schemas.md` §1.62. Owner: BS §80.5.5.

The actual API key should not be stored in this record. The record should contain only a secure keychain reference (`apiKeySecretRef`; sensitive headers likewise only through `customHeadersSecretRefs`).

### 11.3 Agent task

> **Schema projection:** `AgentTask` is defined in `nirman-schemas.md` §1.8. Owner: BS §11.3.

### 11.4 Action record

> **Schema projection:** `ActionRecord` is defined in `nirman-schemas.md` §1.9. Owner: BS §11.4.

### 11.5 Checkpoint

`Checkpoint` is the one canonical checkpoint record (registered in technical architecture §36.1). Every checkpoint reference elsewhere in this document set — `Project.activeCheckpointId`, `PreviewRevision.checkpointId`, `TaskGraph.lastValidatedCheckpoint`, `BackgroundContinuityRecord.lastCheckpointId`, `WorkspaceLease` parent checkpoint (§52.8), `RecoveryAttempt.checkpointRestored`, `LocalTransaction.checkpointId`, and `ExportVerificationRecord.checkpointId` — resolves to a record of this shape. The two tiers of §27.6 are values of `tier`, not separate record kinds; technical architecture §18 describes each tier's projection of this record.

> **Schema projection:** `Checkpoint` is defined in `nirman-schemas.md` §1.10. Owner: BS §11.5.

`validity` and `knownGood` are written only by the storage authority on instruction from the recovery authority or the validation pipeline: a checkpoint becomes `knownGood` only when validation evidence recorded in `evidenceIds` passed against the same `revisionReference` and `sourceFingerprint`; it becomes `STALE` when the workspace, toolchain lock, or dependency snapshot it was taken under changes, and `INVALIDATED` when its `restoreReference` no longer resolves or a §5.7.4 dependency invalidation names it. A restore selects a checkpoint by `id`, verifies `validity = VALID` and that `restoreReference` still resolves, restores per its `tier` (a `FILE` checkpoint restores only `filePaths`; a `TASK` checkpoint restores the complete project revision, §27.6), and then emits the `checkpoint_restored` hook (technical architecture §17) so any preview whose `checkpointId` differs is invalidated. `retentionClass` is the input to the technical architecture §18 retention rule; a checkpoint whose class is not `PRUNABLE` is never deleted.

---

## 12. MVP Functional Requirements

### 12.1 Project management

The user must be able to create a new Android project by describing it, open an existing local project, rename a project, close a project, inspect project health, and select the active AI provider.

Project creation is described, not selected from a catalogue. The user states product intent; the technology resolver of §5 chooses the Android implementation stack, and any internal scaffold it uses is an implementation detail of that resolution. Nirman must not present a template picker as the primary creation path, because doing so would move the resolver's decision into the interface.

### 12.2 Chat-driven generation

The user must be able to describe a new application or request a change to an existing project. Nirman must display the agent’s understanding, plan, actions, progress, validation results, and final summary.

### 12.3 Code and diff management

The user must be able to inspect generated files, review diffs, accept or reject grouped changes, manually edit files, create checkpoints, undo a task, and restore an earlier checkpoint.

### 12.4 Preview and validation

Nirman must start a local preview for supported Android projects, show the Nirman-managed local Android emulator preview inside the application, display runtime errors, run linting and type checks, capture screenshots, and present validation results in a readable form.

### 12.5 Provider settings

The user must be able to create, edit, test, select, and delete provider profiles. The interface must support a custom base URL, API key, and model ID as first-class settings.

### 12.6 Export

The user must be able to export source code as a ZIP archive, export or initialize a Git repository, and create a supported local build artifact.

### 12.7 Diagnostics

The user must be able to inspect installed tool versions, missing dependencies, provider connection state, active processes, port conflicts, and recent task failures.

---

## 13. Non-Functional Requirements

| Area | Requirement |
|---|---|
| Reliability | Failed tasks should stop safely and preserve the last valid checkpoint |
| Transparency | File changes and commands must be visible to the user |
| Responsiveness | The interface should remain usable while builds and model requests run |
| Cancellation | Long-running model requests and processes must be cancellable |
| Privacy | Credentials and excluded files must not be exposed in logs or prompts |
| Portability | Generated projects must remain usable outside Nirman |
| Extensibility | New Android technology adapters and AI providers should be addable independently |
| Recoverability | Users must be able to undo autonomous tasks |
| Accessibility | Every 1.0 screen is fully keyboard-operable, exposes UI Automation name, role, and state, meets the §13.1 contrast floor, honors Windows high-contrast themes and reduced motion, and never signals state by color alone (§13.1, ADR-238) |
| UI language | English is the sole authored UI language for the 1.0 release: screens, Action Center cards, notifications, and error messages are written once, in English, and are not localized; model-directed chat and generated project content are unaffected (ADR-238) |
| Maintainability | Agent tools, provider adapters, internal Android bootstraps, and UI should have separate boundaries |

### 13.1 Accessibility contract

Accessibility is a functional requirement with the same standing as truth and safety: a screen that violates any clause below is a defect, not a degraded experience. This contract binds every screen contract of §18, the Action Center (§4.6), and every notification surface (M34), and it is part of the 1.0 exit gate (ADR-238).

- **Keyboard operability.** Every action reachable by pointer MUST be reachable by keyboard alone, in a logical tab order, with documented shortcuts for chat input, the task list, the evidence view, and every Action Center card. A user MUST be able to complete a full autonomous cycle — open or create a project, converse, review a task, decide an Action Center card, inspect evidence, and export a delivery — without touching a pointer. Focus MUST NOT be trapped: ESC returns focus from any card, panel, or dialog to the invoking surface.
- **UI Automation semantics.** Every interactive control MUST expose a UI Automation name, role, and state. State that matters to a decision — task state, export state (§78), recovery position (§55), or a gate's policy reason — MUST be exposed as an accessible property of the element displaying it, not only as visual styling.
- **Screen-reader flows.** The four decision-critical flows MUST each be completable end to end with a screen reader: the chat stream announces new turns; the preview exposes its connection and freshness state; the evidence view traverses its chain (§37) in reading order; and every Action Center card reads its five fields — operation, policy reason, owning authority, consequence, and allow/ask/deny choices — as one coherent unit before its actions.
- **Contrast floor.** Text and meaningful icons MUST meet at least a 4.5:1 contrast ratio against their actual background, and at least 3:1 for large text and graphical objects, in both light and dark themes. Windows high-contrast themes MUST be honored rather than overridden.
- **Motion and focus.** The reduced-motion system setting MUST disable non-essential animation, including preview and status motion. Keyboard focus MUST be visibly indicated on every focusable element at all times; focus indication is never removed for visual cleanliness.
- **No color-only status.** No state — success, failure, waiting, gated, or disconnected (§4.6) — is conveyed by color alone: every color-coded state MUST also carry a distinguishing text label, icon, or accessible property.

---

## 14. Application Directory Structure

The repository layout is fixed by technical architecture §57.1, which is the authority for the Cargo workspace, its crate boundaries, the two binary crates, and the C#/.NET host solution. That section is the single source of the layout; this section states only the boundaries the layout must preserve.

```text
Nirman/
├── crates/                 # one Cargo workspace (TA §57.1)
│   ├── nirman-domain/      # canonical schemas as Rust types
│   ├── nirman-ipc/         # the only crate the C#/.NET host binds to
│   ├── nirman-policy/      # PolicyAuthority
│   ├── nirman-control-plane/
│   ├── nirman-evidence/
│   ├── nirman-provider/    # ModelGateway
│   ├── nirman-context/
│   ├── nirman-worker-ipc/  # WorkerConnection protocol
│   ├── nirman-kernel/
│   ├── nirman-agents/      # linked by NirmanWorker.exe only
│   ├── nirman-android/
│   ├── nirman-preview/
│   ├── nirman-artifacts/
│   ├── nirman-skills/      # skill registry and built-in bodies
│   ├── nirman-supervisor/  # binary: NirmanSupervisor.exe
│   └── nirman-worker/      # binary: NirmanWorker.exe
├── apps/desktop/           # C#/.NET + WinUI 3 host (Nirman.exe)
├── tools/                  # verifier, harness, local certification entry points
├── fixtures/
└── docs/
```

The exact repository layout may change during implementation, but the boundaries should remain clear. The desktop interface should not contain the complete agent implementation, and provider-specific behavior should not be scattered through the user interface.

The four boundaries the layout must keep separate are the agent tools, the provider adapters, the internal Android bootstraps, and the UI (§13). Cross-boundary calls pass through declared interfaces only; no boundary may be merged into another.

---

## 15. Implementation Roadmap

**Normative status:** This roadmap is explanatory sequencing, not a contract. Its phases and **Exit criteria** are the historical coarse plan that the development plan's milestones refine; they define no acceptance condition of their own. Where a phase statement is broader or weaker than a registered contract, the contract governs: preview claims are governed by `CONTRACT.RUNTIME.PREVIEW_SYNC` (§71; technical architecture §75) and the revision-bound `PreviewRevision` of §69, project synthesis by `CONTRACT.RUNTIME.SCOPE` (§5, §69) and the `AndroidConstructionContract` of §29, packaging and delivery by `CONTRACT.RUNTIME.APK_EXPORT` (§78), and every milestone exit gate by the development plan (coarse-to-refined ownership map). In particular, "opened in the live preview" in Phase 3 means a `PreviewRevision` promoted to `CURRENT` by `PreviewPromotionGate` inside Nirman's managed emulator with recorded runtime observation (§69, §71); no weaker reading of an exit criterion is an acceptable implementation.

### Phase 1: Desktop shell and workspace

Create the Windows-first desktop application shell, project picker, basic layout, settings navigation, local metadata storage, and secure credential storage abstraction.

**Exit criteria:** The application launches, creates or opens a local workspace, displays the main layout, and stores non-secret settings correctly.

### Phase 2: Provider configuration

Implement provider profiles with custom base URL, API key, model ID, optional vision model, connection testing, capability detection, masked display, and keychain integration.

**Exit criteria:** A user can configure a compatible cloud provider and receive a validated response without exposing the API key in logs or project files.

### Phase 3: Intent-to-Android contract and dynamic project synthesis

Create the AndroidConstructionContract from the user’s intent, screenshots, assets, constraints, and device requirements. Resolve an Android technology plan and synthesize the required project structure, resources, build configuration, tests, and preview target. Any internal bootstrap is an implementation detail and must not appear as a selectable user-facing template.

**Exit criteria:** A new project can be created locally, installed, started, and opened in the live preview.

### Phase 4: Structured agent tools

Implement project inspection, file search, file reading, file creation, targeted patches, checkpoints, command execution, and diff reporting.

**Exit criteria:** The agent can make a small, reviewable change to a project and show the complete action history.

### Phase 5: Autonomous development loop

Add task planning, acceptance criteria, grouped changes, preview startup, screenshot capture, linting, type checking, tests, error classification, repair attempts, cancellation, and failure escalation.

**Exit criteria:** Nirman can complete a common feature request, validate the result, repair at least common implementation failures, and stop safely when blocked.

### Phase 6: Android packaging and artifact export

Add Git export, Android debug/release build artifacts, APK packaging, signing configuration boundaries, artifact metadata, checksums, and Android build diagnostics.

**Exit criteria:** A supported Android project can produce a validated APK artifact, or an AAB artifact only when the active PackagingProfile requires `APK_AND_AAB`, and the user can locate the result with its build metadata and validation report.

### Phase 7: Android generation

Add autonomous Android technology resolution across native Android, Kotlin/Compose, Java/Views, NDK/CMake native modules, and mixed native architectures (ADR-257), together with environment diagnostics, Nirman-managed local Android emulator connection information, Android logs, and APK build workflows where the local environment supports them.

**Exit criteria:** Nirman can create and build a supported Android project and clearly identify environmental limitations.

### Phase 8: Advanced features

Add visual element selection, project memory, reusable components, Android data and authentication capabilities, multi-agent task specialization, regression screenshots, and more native Android capability profiles.

**Exit criteria:** Advanced capabilities remain optional and do not reduce the reliability of the core Android workflow or the Windows desktop host.

---

## 16. Acceptance Criteria for the First Usable Release

The first usable release should satisfy the following conditions:

1. A new user can install Nirman on Windows and understand its purpose without external documentation.
2. A user can configure a custom AI base URL, API key, and model ID.
3. A user can create an Android project from a natural-language request and optional screenshots without selecting a framework or template.
4. A user can ask Nirman to add a feature through chat.
5. The application shows a plan before performing a multi-file change.
6. The user can approve, reject, undo, and inspect generated changes.
7. The project can run locally and display a live preview inside Nirman.
8. Nirman can run linting, type checks, tests, or a build command and display the result.
9. The application preserves a checkpoint before autonomous changes.
10. The agent stops after repeated failure and explains what is blocked.
11. API keys do not appear in source files, logs, prompts, or exported projects.
12. The user can export the resulting source code independently of Nirman.
13. The application never requires cloud code execution for the supported Android workflow.
14. The application clearly communicates when project content is sent to the user's configured external cloud AI provider. It MUST NOT claim that arbitrary reasoning, coding, vision, or model inference occur locally.

---

## 17. Risks and Mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| The generated project becomes inconsistent | High | Use templates, project specifications, incremental patches, and checkpoints |
| The agent enters an infinite repair loop | High | Detect repeated failure fingerprints and diminishing returns, force a strategy change, and escalate (§68.13); no attempt, time, or token ceiling is an execution control (§72) |
| Local toolchains are missing | High | Provide environment diagnostics and supported-version guidance |
| A generated command is unsafe | High | Use command policies, path restrictions, approvals, and process isolation |
| Cloud providers receive sensitive project data | High | Provide context exclusions, privacy notices, and redaction |
| Different models support different tool protocols | Medium | Normalize providers through adapters and capability discovery |
| The UI looks correct but behavior is broken | Medium | Combine visual screenshots with tests, type checks, and runtime inspection |
| Universal framework support increases complexity too quickly | High | Add broader Android capability fixtures only after the core workflow is reliable |
| Users expect a perfect final product from one prompt | High | Show supported capabilities, validation status, and remaining risks |

---

## 18. Screen Contracts

The desktop interface is the presentation client of §76: every screen renders supervisor-owned projections and sends typed commands, and no screen holds authoritative state (ADR-116, ADR-201). Each contract below names its required elements, the projections and commands it serves, and its state obligations; §80.2 resolves the required elements into buildability MUSTs. The screens land across milestones (M1 shell and project screens, M3 provider, M9 preview, M10 export, M34 notifications); a screen contract is a product contract, not a release promise.

### Welcome screen

The welcome screen should explain Nirman in one sentence, offer “Create project” and “Open project,” and show whether an AI provider is configured.

- Entry: launch without an open project. First run routes into the §4.2 provisioning flow before any project exists; planning-only mode is offered honestly (`SessionProviderMode.PLANNING_ONLY`).
- Recent projects list with their last activity state; opening one restores the workspace from durable projections.
- No login, account, or onboarding gate may appear (§1.5; ADR-205).

### Project workspace

The project workspace should contain the chat, file tree, editor or preview, activity stream, and bottom logs panel. The most important toolbar actions should be Run, Stop, Checkpoint, Undo, Build, and Export.

- The preview is the primary surface with the resizable execution panel of §4.4: task graph, worker steps, terminals, checkpoints, approvals, validation evidence, and next action.
- Chat follows the §4.3 response structure; approval cards render inline and mirror the Action Center (§4.6).
- Commands served are the agent-loop, build, preview, and export command kinds of §76.1; checkpoint actions commit transactional snapshots through the checkpoint authority (TA §18); projections consumed are the seven typed projections of technical architecture §81.1.
- Stop is always enabled while any task is active (§80.2) and routes to the lifecycle authority as an explicit user command.

### Provider settings

The provider settings screen should allow users to add profiles, enter a base URL, API key, and model ID, test the connection, select model capabilities, and remove credentials.

- Credentials are keychain references only (ADR-018); a saved key is never displayed in full again.
- Test connection performs a real provider call under the two compatibility modes of ADR-208; a capability-tested save refuses an unverified profile.
- Provider status appears in the toolbar and on the welcome screen.

### Environment diagnostics

The diagnostics screen should show required tools, detected versions, missing tools, project health, provider status, active processes, port usage, and recent errors.

- Every value comes from observed preflight classified per §9.2 and §79.4 (`AVAILABLE`, `REPAIRABLE`, `USER_REQUIRED`, `UNAVAILABLE`), never from cached assumptions.
- Missing toolchain components route to the provisioning decisions of §4.2, never to an installation guide.

### Task review

The task review screen should show the original request, implementation plan, changed files, commands, test results, warnings, and buttons for keeping or restoring the work.

- Every item links to its underlying evidence record (§37).
- Keep-or-restore routes through the checkpoint machinery of §11 (technical architecture §18); restoring names its consequences before applying and never silently discards user edits (§55).

### Approvals and the Action Center

The Action Center should surface every pending policy decision as a non-modal card — the operation, the policy reason, the owning authority, the consequence, and the allow/ask/deny choices — with a persistent badge count, mirrored in chat, and never blocking the window.

- Cards never display raw credentials, private reasoning, or evidence payloads.
- One gated requirement never hides that independent requirements continue (§29.4; §4.6).
- While the window is minimized or closed, decisions-required, completion, and failure events arrive as Windows notifications with an in-product fallback (M34).

### Evidence and completion

The evidence screen should let the user trace any claim to its record — observation, validation result, certification decision, and completion decision — with freshness, dependencies, and invalidation state.

- Preview-bound evidence carries the truth labels of §71 (`PREDICTED` through `INVALIDATED`).
- Completion presentation names what is proven, unproven, blocked, and eligible per requirement (`ProofSynthesis`, ADR-235), and certification vocabulary follows §67.11.

### Recovery and checkpoints

The recovery screen should show both checkpoint tiers with validity and known-good state, the recovery-ladder position of any active recovery, and restore actions with explicit consequences.

- Restore invalidates previews bound to older checkpoints (§11) and emits the `checkpoint_restored` hook (technical architecture §17).
- Recovery state comes from the recovery authority's records; the screen never invents progress (§28).

### Delivery and export

The delivery screen should show the export state machine of §78, the packaging profile, signing identity binding, source and destination hashes, and post-copy verification for every export.

- APK is the mandatory deliverable; AAB appears only when the active `PackagingProfile` declares `APK_AND_AAB` (§5.7.3).
- Source-access exports are labelled `SOURCE_ACCESS_ONLY` and are never presented as deployment completion (§78).

### Settings

The settings screen should group provider profiles, policy defaults, appearance and accessibility options, and application information.

- Policy entries render summaries of canonical policy state; the screen never edits authority-owned rules directly (§67.7).
- Accessibility options follow the non-functional requirements of §13.
- A Check for updates action hands off to the Windows App Installer flow, and the application never checks, downloads, stages, or installs updates on its own; applying an update is an explicit user lifecycle command — sessions checkpoint, workers cancel cooperatively, the supervisor exits cleanly, and reopening resumes from durable state (ADR-239, §77).

### Notifications and background status

The notification surfaces should carry decisions-required, completions, and failures while the window is minimized or closed, and reopening the window restores full state from projections without data loss.

- Notifications carry no evidence payloads, secrets, or private content.
- Background status renders the continuity states of §77; `UI_DISCONNECTED` never displays as work stopped (§4.6).

---

## 19. Recommended Development Strategy

The project should be built in vertical slices rather than by completing every subsystem separately. Each slice should produce a usable part of the application.

The first vertical slice should allow the user to open Nirman, configure a provider, describe any supported Android application in chat, optionally attach screenshots, receive a technology-selection plan, synthesize a project, apply a small file change, start the Nirman-managed local Android emulator preview, and inspect the result.

The second slice should add checkpoints, diffs, tests, repair attempts, Nirman-managed local Android emulator preview, and cancellation. The third should add Android packaging, APK artifacts, signing boundaries, and emulator validation.

The team should maintain a fixture library of representative projects and tasks. Each agent change should be evaluated against these fixtures for code correctness, preview startup, test results, changed-file scope, and safe failure behavior.

### 19.1 Adaptive Context Architecture and Normative Selection Contract

This subsection is the **single normative context-selection contract** governing all context assembly across the runtime.

The fundamental invariant of the context engine is:

> **Authoritative world state != model ContextPackage.**
>
> `ContextPackage` is a derived, revision-bound projection of authoritative project, task, evidence, and memory state. It is never the state authority itself.

The cognitive context engine operates across exactly six normative retrieval modes:

| Mode | Operational Scope | Trigger and Selection Pipeline |
|---|---|---|
| `EXACT` | Pinned symbols, active file targets, locked decisions, and mandatory constraints | Direct deterministic lookup via URI, symbol identifier, or constraint key |
| `SEMANTIC` | Structural repository neighborhood, related interfaces, callers/callees, schema dependencies | Semantic graph traversal over symbol, type, and module dependency edges |
| `TEMPORAL` | Recent action sequences, recent test outputs, recent runtime events, recent mutations | Sliding chronological window indexed by transaction and event sequence |
| `STRUCTURED_MEMORY` | Causal execution records, verified project facts, failure signatures, architectural invariants | Query against classified memory store with mandatory source event provenance |
| `LARGE_CONTEXT` | Broad architectural synthesis, multi-module refactoring, cross-cutting reviews | Context packing up to the provider's actual context capacity with prefix and structured cache alignment |
| `COMPACTED` | Long-horizon continuity, multi-session continuation, checkpoint re-grounding | Non-destructive semantic compaction preserving causal chains and invariant proofs |

The six mode tokens are the **selection** axis. They are distinct from the context-fidelity ladder of technical architecture §59.3 (`EXACT → STRUCTURAL → SEMANTIC → SUMMARY`, plus `HISTORICAL`), which is the **representation** axis. `EXACT` and `SEMANTIC` occur in both vocabularies and name different things: as modes they select which retrieval path runs, and as fidelity levels they state how faithfully a selected item is represented. A mode never implies a fidelity, and a fidelity never selects a mode; `EXACT` fidelity remains mandatory for active mutation targets and interfaces regardless of which modes ran.

Dynamic mode selection and context capacity allocation are governed by twelve mandatory selection dimensions:
1. `task_phase`: specification, synthesis, build, test, repair, or packaging.
2. `goal_relevance`: direct topical and functional relationship to active user intent and acceptance contract.
3. `dependency_proximity`: graph distance from active mutation targets in the Repository Semantic Graph.
4. `symbol_relationship`: callers, callees, implementations, routes, and schemas connected to the target surface.
5. `temporal_recency`: elapsed wall time, event count, and transaction distance in execution history.
6. `evidence_freshness`: state of claims on the `EvidenceFrontier` (`VERIFIED`, `STALE`, `UNRESOLVED`, `CONTRADICTED`, `PREDICTED`, `REQUIRED_VALIDATION`).
7. `failure_relevance`: similarity score against known failure fingerprints in the current session.
8. `uncertainty`: unresolved nodes in `UncertaintyRegistry` requiring clarification or empirical testing.
9. `projectRevision`: workspace transaction identity and git commit boundary.
10. `planRevision`: active plan node lineage and step dependency requirements.
11. `context_capacity`: the selected provider's actual context capacity and the admissible context share for the operation; a technical capacity, not a usage budget.
12. `provider_capabilities`: provider context capacity, prefix caching, reasoning effort, and the measured `AttentionReliabilityProfile` reported by `attentionCapabilities`; the reliable recall span, not only the declared capacity, bounds the DENSE block (§53.11).

---

## 20. Final Product Direction

Nirman should be a polished, minimal Windows desktop application that puts a controlled autonomous software-development loop inside one workspace. Its differentiator should not be the existence of a chat box. Its differentiator should be the combination of:

- Local project execution.
- User-configurable external cloud AI providers for all model inference.
- Reliable structured code changes.
- Live preview and visual inspection.
- Tests and automatic repair attempts.
- Checkpoints, diffs, and recovery.
- Android packaging, emulator validation, and later specialized native Android profiles.
- Clear security and privacy controls.

The most important strategic decision is to build the **local Android runtime, technology resolver, visual synthesis pipeline, and agent execution system first**. The system should become broadly capable by composing Android technologies from requirements rather than by maintaining a narrow template catalog.

---

## 21. Suggested Next Build Sequence

1. Create the Nirman desktop shell.
2. Implement the workspace layout with chat, file tree, editor, preview, and logs.
3. Add provider profiles with custom base URL, API key, and model ID.
4. Add secure keychain storage and connection testing.
5. Implement dynamic Android project synthesis, technology resolution, and screenshot-to-project analysis.
6. Implement the structured file and command tools.
7. Add checkpoints and diff review.
8. Add local preview and runtime diagnostics.
9. Add linting, type checking, tests, and repair loops.
10. Add Android packaging and APK artifact export.
11. Add full Android technology coverage, native integration, and device capabilities.
12. Add advanced visual editing, project memory, technology-plan inspection, and screenshot comparison.

---

## 22. Advanced Autonomous Development and Swarm Execution Capabilities

**ContractId:** `CONTRACT.RUNTIME.WORKSPACE`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.WORKSPACE` (see §67.8)

This section incorporates advanced patterns from modern autonomous agent frameworks—specifically focusing on **parallel agent orchestration (swarms)**, **long-running continuous background execution**, **persistent problem-solving loops**, **anti-thrashing error recovery**, and **shared task state coordination**. All descriptions are tailored to Nirman's local desktop application architecture without referencing external agent brand names.

### 22.1 Parallel Agent Orchestration (Swarm Architecture)

To prevent the latency and scalability bottlenecks of traditional sequential tool execution, Nirman should support a **Parallel Swarm Orchestrator**. When a user requests a complex application feature or multi-module refactor, the main orchestrator decomposes the objective into orthogonal sub-tasks and delegates them to specialized background workers operating concurrently.

| Canonical worker role | Responsibility | Execution Boundary |
|---|---|---|
| Primary Orchestrator | Goal decomposition, routing, synthesis, and task-graph coordination | Main session context; no direct file mutation |
| Repository Scout | Repository, dependency, and environment mapping | Read-only background worker |
| Requirements Planner | Requirements, assumptions, interfaces, and acceptance criteria | No source/workspace mutation; planning artifacts only |
| Architecture Worker | Architecture and integration design | No source/workspace mutation; design artifacts only |
| UI Worker | Frontend screens, components, styling, interactions, and branding/visual assets (§50) | Assigned isolated workspace |
| Android Data and Integration Worker | Generated Android data layer, persistence, service integrations, and business logic | Assigned isolated workspace |
| Test and QA Worker | Tests, fixtures, regression checks, and validation execution | Test paths and approved commands |
| Debugging Worker | Failure diagnosis and scoped repairs | Assigned repair paths |
| Security Worker | Security, permissions, secrets, dependencies, and compliance checks | Read-only by default |
| Visual QA Worker | Visual, device, and accessibility checks | Read-only |
| Performance Worker | Profiling, resource use, and regression analysis | Read-only |
| Documentation Worker | Documentation, decisions, and release notes | Documentation paths |
| Release Worker | Builds, packaging, and release reports | Build and artifact paths |
| Reconciliation Worker | Conflict analysis and integration validation | No direct mutation until integration |
| Emulator Driver Worker | Install, launch, scenario execution, `ScreenGraph` exploration, device hygiene, runtime evidence capture | Device adapter operations on the leased emulator; no source mutation |
| Diagnostic Worker | Root-cause localization and `FailureContextPackage` production for a parent worker | Read-only; one probe child |
| Content Worker | Product copy, localization, and accessibility text as `ContentMutation` proposals | Proposal only; content transaction commits |
| Integration Double Worker | `ContractDouble` fixtures and schema conformance for declared integrations | Double fixtures only; never the real service |
| Critic Worker | Adversarial critique of plans, strategies, and evidence claims before authorization and promotion | Read-only; findings and evidence requests only |
| Android Platform Worker | Android SDK/platform APIs, Kotlin/Java interop, JNI/native modules, Gradle/plugin integration, lifecycle/process/background execution, permissions, services, device APIs (BLE/NFC/camera/sensors), widgets, OS-version compatibility, platform-specific diagnostics | Assigned workspace; platform tooling |
| Backend & Service Engineering Worker | REST/GraphQL API implementation, server-side business logic, database/server schema, authentication/authorization backend, webhooks, server-side validation, background jobs/queues, cloud functions/serverless, API versioning, backend integration tests, deployment configuration for the user's external backend | Assigned workspace; backend tooling |

The orchestrator manages these workers through structured task contracts and merges their results using an automated **Reconciliation Worker** that checks for file conflicts and integration errors before applying changes to the main workspace.

### 22.2 Long-Running Continuous Execution (12+ Hour Resilience)

Nirman should support continuous background execution for large-scale development tasks. Unlike simple request-response chats, an autonomous build task can run over extended periods (spanning thousands of automated tool calls, builds, and test cycles). To maintain stability during long runs, the runtime implements:

- **Progressive Context Compaction**: Automatically summarizing historical tool outputs and resolved steps while preserving exact file diffs, active errors, and acceptance criteria in the active context window.
- **Durable Checkpoint State**: Storing task progress, intermediate test results, and file revisions in local metadata storage so that tasks can survive application restarts or system reboots.
- **Live Telemetry & Adaptive Runtime Management**: Real-time tracking of token usage, provider requests, estimated cost, turn counts, elapsed time, and local resources for observability only. Runtime adaptation — queueing, concurrency reduction, scheduling, checkpointing, serialization, and resource reclamation — responds only to CPU, memory, disk, process, emulator, concurrency, provider-capacity, and liveness signals. Token, request, cost, and elapsed-time telemetry never warns into throttling, degrades, pauses, or terminates the goal. Only explicit hard safety, policy, environment, or user-declared policy stop conditions may end execution.

### 22.3 Persistent Problem-Solving and Anti-Thrashing Loops

A major failure mode of autonomous agents is getting trapped in endless "doom loops"—repeatedly attempting the exact same failing command or file patch without making progress. Nirman addresses this through an active **Anti-Thrashing and Error Recovery Harness**:

1. **Failure Fingerprinting**: The runtime records the exact signature of errors (compiler output, test stack trace, linter exit code).
2. **Repetition Detection**: If an identical tool call or failing error signature recurs against unchanged evidence, `RepeatedFailureDetector` classifies it as `StrategyChangeRequired` (§68.13) and the loop MUST change strategy before it may continue; the repetition count is a fingerprint-repetition signal for the graduated recovery ladder (§28.2), never a suspension trigger by itself, and never a token, request, duration, or pass budget (§72).
3. **Strategy Escalation**: When trapped, the system automatically triggers a recovery protocol:
   - **Context Reset**: Strips out noisy intermediate trace logs and re-injects only the core error message and initial acceptance criteria.
   - **Model Escalation**: Automatically routes the problem to a higher-reasoning model tier configured in the user's provider settings.
   - **Targeted Diagnostic Sub-Agent**: Spawns a specialized debugging worker to isolate the root cause before letting the primary builder resume.
4. **Graceful Escalation**: If automated recovery fails after configured attempts, Nirman does not self-pause when automated recovery is exhausted. It changes strategy, backtracks, delegates, branches, degrades, enters `USER_REQUIRED`/`BLOCKED`/`ESCALATED` when a real gate requires it, or continues with an eligible independent requirement. It presents the user with the exact failure history and suggests specific corrective paths rather than silently failing or consuming infinite tokens.

### 22.4 Shared Task Ledger and Cross-Agent Coordination

For multi-worker tasks and parallel swarms, Nirman maintains a centralized, machine-readable **Task Ledger**. The authoritative Task Ledger is the SQLite execution ledger owned by `NirmanSupervisor.exe` (§26.1, §51.2; ADR-110): task units, dependencies, claims, progress, and completion evidence are transactional rows in that ledger. Any task-ledger file written into the workspace is a derived, read-only projection exported from the SQLite ledger for human review or external tooling; it is never read back as state, never claimed against, and never a second state authority.

- **Atomic Task Units**: Tasks are broken down into discrete, atomic items with defined dependencies (e.g., Task 3 cannot start until Task 1 and Task 2 pass their tests).
- **Claim-and-Update Protocol**: Background workers claim unassigned tasks through atomic ledger transactions, mark their progress in real time, and record completion evidence (test logs, file paths) as ledger rows with artifact references.
- **Inter-Agent Handoffs**: Workers can read each other's completion summaries. For instance, the Test and QA Worker reads the Android Data and Integration Worker's implementation notes to write precise integration tests.

---

## 23. Advanced Autonomous Development Capabilities

**ContractId:** `CONTRACT.RUNTIME.SKILL`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.SKILL` (see §67.8)

This section expands Nirman with capabilities observed across mature autonomous software-development workflows. The capabilities are expressed as Nirman requirements and design patterns rather than as references to any other application or product.

### 23.1 Durable project context

Nirman should automatically create a concise project-context file in every managed workspace. This file should contain the project purpose, supported commands, framework conventions, architecture overview, important directories, testing instructions, environment assumptions, and known constraints. It should remain short enough to load frequently and should link to deeper documentation when more context is needed.

The application should also maintain a durable execution plan for long-running tasks. The plan should be stored as a project artifact and updated after each completed step, blocked step, or changed assumption. This prevents a long task from depending entirely on a transient chat history.

A project-context record should contain:

| Context category | Examples |
|---|---|
| Product intent | Application purpose, target users, primary workflows |
| Architecture | Entry points, modules, routes, data flow, external services |
| Commands | Install, development, lint, type check, test, build, package |
| Conventions | Naming, formatting, component patterns, error handling |
| Constraints | Supported platforms, forbidden dependencies, privacy rules |
| Known issues | Existing failures, temporary workarounds, unresolved decisions |
| Validation | Acceptance criteria, smoke tests, visual checks, release checks |

The user should be able to review and edit this context manually. Nirman should show when a task used project context and should never silently treat an outdated context file as authoritative after substantial manual changes.

### 23.2 Repository map and intelligent context retrieval

Nirman should build a compact structural map of the project rather than sending all source files to the model for every request. The map should include file paths, exports, classes, functions, types, routes, components, configuration, test relationships, and dependency edges.

The context engine should first provide the model with a small map of the relevant repository area. It should then expand into specific files, symbols, tests, and documentation only when the task requires them. Relevance should be ranked by dependency relationships, recent changes, user-selected files, active errors, route ownership, and acceptance criteria.

This should be capacity-aware. The context engine must fit the selected provider's actual context capacity, track what was included, and explain when content was summarized or excluded for capacity. Large logs should be compressed into error-focused summaries, while source code needed for an edit should remain available at full fidelity.

### 23.3 One operating mode: Autonomous-build

Nirman has exactly one operating mode, **Autonomous-build**, and it is the default because it is the only one (ADR-226). The user states a goal; the runtime plans, builds, previews, tests, recovers, and packages under the authority hierarchy of technical architecture §21 without a per-task or per-project mode selection. There is no attended mode, no unattended profile, and no autonomy level to choose: authority is visible per action through the three-outcome policy engine of §23.7, the hard gates of §23.17, and the approval cards of §4.3, never through a mode switch.

What other tools expose as modes is expressed here as worker roles and policy: planning, exploration, review, security, performance, and adversarial critique are read-only worker roles of §23.4, and diagnosis and repair are the Debugging Worker and the recovery ladder of §28.2. A model, worker, or component cannot narrow the loop into an attended one, because no attended state exists to narrow into. The toolbar and every task record display the single mode name and the current worker role, so the absence of a choice is itself visible.

### 23.4 Specialized worker architecture

The main Nirman agent should not perform every task itself. It should delegate focused work to specialized workers with independent context, role instructions, tool permissions, model preferences, memory policy, and physical resource requirements.

Recommended built-in workers are shown below.

| Canonical worker | Primary responsibility | Default permissions |
|---|---|---|
| Repository Scout | Map files, symbols, dependencies, entry points, and environment | Read-only |
| Requirements Planner | Convert requests into specifications, assumptions, and acceptance criteria | No source/workspace mutation; planning artifacts only |
| Architecture Worker | Design structure, interfaces, data flow, and integration choices | No source/workspace mutation; design artifacts only |
| UI Worker | Build screens, components, styling, interactions, responsive behavior, and branding/visual assets under a scoped asset transaction (§50) | Workspace edits; preview |
| Android Data and Integration Worker | Build the Android data layer, persistence, validation, and integrations with external services | Workspace edits; approved commands |
| Test and QA Worker | Create and run unit, integration, regression, and edge-case checks | Test files; test commands |
| Debugging Worker | Diagnose failures and apply minimal or alternative repairs | Approved file edits; diagnostics |
| Security Worker | Inspect vulnerabilities, secret exposure, permissions, and unsafe dependencies | Read-only; security tools |
| Visual QA Worker | Inspect screenshots, layouts, accessibility, responsive behavior, and visual regressions | Read-only; screenshot tools |
| Performance Worker | Measure build/runtime performance, resource usage, bottlenecks, and regressions | Read-only; profiling tools |
| Documentation Worker | Maintain project documentation, decision records, and release notes | Documentation edits only |
| Release Worker | Create local build artifacts, packaging metadata, checksums, and release reports | Build commands; release files |
| Reconciliation Worker | Compare independent changes and prepare a validated integration plan | Read-only until integration |
| Primary Orchestrator | Decompose goals, select workers, coordinate dependencies, and synthesize evidence | Task graph and delegation only |
| Emulator Driver Worker | Install and launch builds, run scenarios and `ScreenGraph` exploration, handle device dialogs under `DeviceHygienePolicy`, capture runtime evidence | Device adapter; no source edits |
| Diagnostic Worker | Localize a parent worker's failure to a cause surface and package the evidence | Read-only; diagnostics |
| Content Worker | Write and revise product copy, localization strings, and accessibility text | Content proposals only |
| Integration Double Worker | Build and conform `ContractDouble` fixtures for declared external integrations | Double fixtures only |
| Critic Worker | Attack plans, strategies, and completion claims; request the evidence that would refute them | Read-only; no approvals |
| Android Platform Worker | Engineer Android platform functionality: SDK/platform APIs, Kotlin/Java interop, JNI/native modules, Gradle/plugin integration, lifecycle/process/background execution, permissions, services, device APIs (BLE/NFC/camera/sensors), widgets, OS-version compatibility, platform-specific diagnostics | Approved file edits; platform tooling |
| Backend & Service Engineering Worker | Build the supporting backend/service layer the Android app consumes: REST/GraphQL API implementation, server-side business logic, database/server schema, authentication/authorization backend, webhooks, server-side validation, background jobs/queues, cloud functions/serverless, API versioning, backend integration tests, deployment configuration for the user's external backend | Approved file edits; backend tooling |

A worker should return a structured handoff rather than injecting all of its raw logs into the main chat. The handoff should include a concise summary, evidence, files inspected, files changed, tests run, unresolved questions, and recommended next action.

The orchestrator should choose swarm size using task complexity, dependency coupling, changed-file boundaries, target platforms, expected validation work, and available resources. It should prefer one worker for tightly coupled work, parallel read-only workers for exploration and review, and isolated write-capable workers only when their file and interface boundaries are clear.

For genuinely interdependent work, the orchestrator must create an interface agreement before parallel implementation. The agreement may include API shapes, shared types, route contracts, database schemas, event formats, or design tokens. Workers validate against this agreement before reconciliation.

`InterfaceAgreement` is a pre-dispatch contract, not descriptive metadata. Before any write-capable worker is launched, the runtime MUST run `INTERFACE_COMPLETE`. The selected work shape determines the required agreement fields; every required field MUST be populated, or the field MUST carry an explicit `INAPPLICABLE` reason. `INTERFACE_COMPLETE` MUST also verify `taskGraphRevision`, `planRevision`, `projectRevision`, `parentTaskId`, `contextIntegrityHash`, and the affected task's `taskRevisionId`. Failure rejects dispatch and returns the work item to planning; it does not create a partially authorized worker. Before dispatching any task to a specialized worker, the runtime MUST also pass the four-dimensional `WorkerCompatibilityValidator` audit (technical architecture §71.8), asserting context-capacity headroom, multimodal vision requirements, schema-handling fidelity, and sandbox isolation profile compatibility. During worker execution, the supervisor's `WorkerAnomalyDetector` (technical architecture §58.1) continuously audits progress against cognitive stall, mutation thrashing, and schema deviation thresholds, revoking leases and quarantining offending assignments upon violation. Before staging Android code mutations, `AndroidDataFlowAnalyzer` (technical architecture §47.4) validates intra-procedural coroutine lifecycle binding and verifies sensitive data-flow taint paths to protect against memory leaks and credential exposure; `AndroidAntiPatternDetector` (technical architecture §47.4) rejects prohibited Android constructs and Compose allocation anti-patterns; and `AndroidCircularDependencyDetector` (technical architecture §47.4) verifies that module, injection, and database entity dependency graphs remain acyclic; `ArchitectureDriftDetector` (technical architecture §47.4) flags architectural boundary violations between UI, ViewModel, and persistence layers; and `CodeDuplicationDetector` (technical architecture §47.4) identifies duplicated Composable UI subtrees and business logic algorithms to suggest refactoring into reusable components. Fan-in across workers MUST durably record join state (`JoinBarrierState`, §80.5.4): wake conditions are never inferred from transport traffic.

> **Schema projection:** `InterfaceAgreement` is defined in `nirman-schemas.md` §2.115. Owner: BS §23.4.

Worker nesting is limited to three levels by default (ADR-227): the Primary Orchestrator may delegate to workers; a worker may request one Diagnostic Worker child; and a Diagnostic Worker may request one probe child — a Repository Scout or Emulator Driver Worker instance restricted to observation actions, spawned to acquire the single piece of evidence the diagnosis is missing. No child may change the parent contract, expand permissions, or integrate changes; a probe child cannot create children; and every level satisfies the ceilings of §66.8 inside the worker limits of technical architecture §7.2, so depth adds observation and never authority. Unrestricted delegation would make ownership, evidence, and recovery ambiguous, which is why the depth is fixed here rather than left to policy.

### 23.5 Worker chains and quality gates

Nirman should support sequential worker chains for work that benefits from independent review. A typical feature chain should be:

```text
Explore → Plan → Implement → Test → Review → Repair → Re-test → Summarize
```

The chain should not assume that every stage must run for every task. The planner may skip implementation for a planning request, and the reviewer may require a repair stage only when it identifies a material issue.

Each stage should have a quality gate. For example, implementation cannot be marked complete when the project does not compile, testing cannot be marked complete when required tests were skipped, and release preparation cannot be marked complete when the artifact path or checksum is missing. Review of an implementation MUST execute on a different worker from the worker that produced it, and validation of a repair MUST execute on a different worker from the repair producer; the Test stage MUST execute on a different worker than the implementation producer, and test evidence MUST identify both producer and test-worker identities and demonstrate their separation. Different `attemptId` values, sequence numbers, or any other identifier alone on the same worker do not satisfy this rule.

### 23.6 Parallel work with isolation

Nirman should support parallel tasks only when each task has an isolated project copy, Git worktree, or equivalent workspace boundary. Two write-capable workers must not edit the same files in the same working directory without a coordination lock.

Parallel execution is appropriate for independent activities such as exploring different parts of a repository, reviewing separate modules, generating alternative designs, or fixing unrelated issues. It is not appropriate for two workers to rewrite the same component concurrently without a reconciliation step.

The parallel-task lifecycle should be:

```text
Create isolated workspaces
    ↓
Assign independent task contracts
    ↓
Run workers concurrently
    ↓
Collect structured results
    ↓
Compare changed files and dependencies
    ↓
Detect conflicts and overlapping assumptions
    ↓
Run reconciliation worker
    ↓
Apply approved integration
    ↓
Run full validation
```

The user should be able to view each worker session, inspect its logs, pause it, cancel it, or open its isolated workspace. Nirman should show the additional disk, token, and time cost of parallel execution.

### 23.7 Permission policy engine

Nirman should implement a three-outcome policy engine: **allow**, **ask**, and **deny**. Policies should be evaluated against the tool, command, path, project, worker role, network destination, and action risk class; there is no operating-mode dimension because there is one mode (§23.3; ADR-226). The implementation of this engine is `PolicyAuthority` (technical architecture §44.1, §57.12). Within `PolicyAuthority`, the `ApprovalGatePolicyEngine` sub-module produces the three-outcome decision, `RiskClassifier` assigns the action risk class (`ROUTINE`, `REVIEWABLE`, `PRIVILEGED`, or `HARD_GATED`) before each decision, and `DestructiveActionConfirmationFlow` is the `HARD_GATED` approval path for destructive operations. `MidRunEditCoordinator` (technical architecture §44.3.1) routes mid-session manual file edits through `PolicyAuthority` and `ConstructionTransactionManager` without interrupting the autonomous loop. Autonomy levels (§28.5) are observed evidence states reported by the runtime — they are never user-selectable modes, and `PolicyAuthority` never exposes an autonomy dial or a step-through mode (ADR-226).

Example policy behavior is shown below.

| Action | Default decision |
|---|---|
| Read source file inside workspace | Allow |
| Read environment secret file | Deny or ask |
| Edit source file inside workspace | Allow |
| Run formatter or test command | Allow |
| Install a project dependency inside the workspace | Allow from the approved dependency sources of technical architecture §9.3; deny otherwise |
| Access an external directory | Deny; an explicit per-directory user grant is the only exception |
| Run a destructive command | Deny by default |
| Use a cloud provider with project context | Allow only after a project-level privacy policy has been explicitly configured; otherwise ask when sensitive files are included |
| Commit changes inside the project repository | Allow when the task policy permits it |
| Push changes or publish artifacts | Always ask |

Policies should support wildcard patterns, project-specific overrides, worker-specific restrictions, session-wide approvals, one-time approvals, and explicit deny rules that cannot be bypassed by any worker, model, or recovery action.

The Autonomous-build policy is the only policy (ADR-226; formerly the `Unattended / Full Autonomy` profile of ADR-048). Within the project workspace it allows routine reversible actions such as dependency installation, local commits, formatting, testing, builds, preview restarts, and approved environment repair without pausing for a human. It denies external-directory access, raw credential use, destructive commands, operating-system changes, remote pushes, publishing, release signing, and unapproved sensitive-data transmission. A user configures the project privacy and network policy once; the runtime then applies it without asking again for every ordinary action. The policy must be visible and auditable per project; it cannot be disabled, because there is no other policy to fall back to.

A repeated-action guard should detect when the same tool call, command, or failed repair is repeated without progress. A detected repetition is a stall in the sense of §29.4: it is handed to `RecoveryAuthority`, which ascends the §28.2 ladder, and it is explained in the task record as a “possible loop” finding with the fingerprint and the rung selected. The guard never pauses the task and never waits for the user (ADR-226); `task.pause` is a user command that no runtime component issues. A detected repetition is a stall: RecoveryAuthority MUST select the next authorized recovery action from a materially different strategy class — evidence acquisition, strategy change, delegation, backtracking, branching, escalation, or truthful termination. The same materially equivalent action MUST NOT be retried.

### 23.8 Background tasks and session control

Long-running work should continue in the background while the user reviews files, edits the project, or opens another task. The activity panel should show task status, elapsed time, current worker, current step, last output, token usage, estimated cost, and required approvals.

Notification is a presentation event and has no execution authority. A notification MUST NOT transition a task into USER_REQUIRED. A notification MUST NOT pause autonomous execution.

Every task should support pause, resume, cancel, retry from checkpoint, fork into an alternative approach, and open in a focused session. Resuming a task should restore its plan, context summary, worker state, checkpoint reference, and unresolved questions.

When the context becomes too large, Nirman should compact it into a structured summary containing the original goal, completed work, current files, test state, known errors, decisions, and next steps. The user should be able to inspect the summary before the task continues.

### 23.9 Structured output and event streaming

The agent runtime should emit typed events rather than returning only a final text response. Events should include task started, plan created, context loaded, file read, file changed, command proposed, approval requested, command started, command output, preview started, test completed, screenshot captured, worker delegated, worker completed, checkpoint created, warning raised, and task completed.

The interface should render these events in real time and persist them in the activity log. The final task result should be available as both human-readable Markdown and machine-readable JSON.

A normalized task result should contain:

> **Schema projection:** `TaskResult` is defined in `nirman-schemas.md` §1.11. Owner: BS §23.9.

Structured results will allow future automation, regression testing, analytics, and reliable UI rendering without parsing free-form model text.

### 23.10 Model routing and fallback

Nirman should route different task types to different model profiles when the user has configured multiple providers or models. Planning and architecture may use a high-reasoning model, repository exploration may use a faster model, visual inspection may use a vision-capable model, and simple documentation updates may use a lighter model whose measured attention reliability suffices for the step.

The routing policy should consider task type, required capabilities, context size, latency, measured attention reliability, current provider health, and user preference. The user should be able to override the route for an individual task.

If a provider is unavailable, rate-limited, or returns an unsupported capability error, Nirman should optionally fall back to an approved alternative. Fallback behavior must be visible in the task record and should never silently send sensitive project context to an unapproved provider.

### 23.11 Skills, extensions, and external tools

Nirman should support reusable skills as version-controlled Markdown instruction packages. A skill should declare its name, description, compatibility, required tools, and intended use cases. Skills should be discoverable by description and loaded on demand rather than injected into every prompt.

Examples include database migrations, accessibility review, design-system implementation, Android build diagnostics, secure API integration, release preparation, documentation maintenance, and visual regression testing.

Every skill must use a structured package contract:

> **Schema projection:** `SkillPackage` is defined in `nirman-schemas.md` §1.12. Owner: BS §23.11.

A skill is invoked only when the orchestrator selects it from a task requirement, explicit user request, or matching trigger condition. Loading a skill adds instructions and schemas; it never grants permissions automatically. Every skill tool call still passes through the normal policy engine. User or shared skills must be scanned for prompt injection, unsafe commands, secret access, and dependency behavior before activation, and updates must be versioned with rollback. Built-in runtime capabilities take precedence over skills when both provide the same function, while a skill may add workflow instructions around the built-in capability.

The application should also support external tools through an MCP-compatible adapter or equivalent extension interface. External tools may provide design files, issue trackers, documentation search, browser automation, observability data, or test environments. Each external tool must have its own permission scope, provider status, network policy, compatibility record, lifecycle state, and audit trail. Nirman distinguishes a `SkillPackage` (a scanned, versioned, permission-neutral instruction and workflow package) from an `ExternalToolConnection` (a mediated connection to an external service or protocol server). A code-bearing runtime extension is a separate future capability and is not created by the word “plugin”. Discovery, schema compatibility, trust/scan, enablement, session pinning, permission evaluation, invocation, health, disablement, revocation, update, and rollback are explicit lifecycle concerns; loading or connecting never grants permissions automatically.

### 23.12 Hooks and policy interception

Nirman should expose pre-action and post-action hooks. A pre-action hook may validate a command, redact a secret, enforce a path policy, require an approval, or transform tool arguments. A post-action hook may summarize output, detect errors, update the repository map, create a checkpoint, or trigger a reviewer.

Hooks should be deterministic where possible and should run outside the model’s control. A model must not be able to disable a mandatory security hook through ordinary project instructions.

### 23.13 AST, LSP, and semantic editing

Text patches are useful but insufficient for large refactors. Where the language server or parser is available, Nirman should use semantic operations such as rename symbol, find references, extract function, update imports, change interface implementation, and apply workspace-wide type-safe transformations.

The agent should prefer semantic edits for high-impact refactors and use text patches for localized changes. After a semantic edit, Nirman should run the relevant type checks and tests, then show the affected symbol and file graph.

### 23.14 Android device and visual verification

For Android applications, Nirman MUST use the Nirman-managed local Android
emulator as its runtime and visual-verification environment. The emulator
worker may install builds, launch activities, execute synthetic interactions,
capture screenshots, inspect Logcat and runtime errors, verify permissions and
orientation, test named emulator profiles, and collect crash traces.

The emulator runner must use synthetic test data by default. It must not
access personal accounts, submit real transactions, use personal credentials,
or access private services without explicit user control and approval.

Physical Android hardware is outside the Nirman product scope and MUST NOT be a validation, preview, recovery, completion, or fallback dependency.

Visual verification should compare screenshots against the requested design requirements, known baseline screenshots, and accessibility expectations. A visual finding should include the screen or navigation state, emulator profile, screenshot, observed issue, confidence, and recommended change.

### 23.15 Testing and automatic repair

Testing should be treated as part of implementation rather than as a final optional step. Nirman should infer relevant checks from the project and task, including formatting, linting, type checking, unit tests, integration tests, build validation, smoke tests, and visual checks.

When a check fails, the Debugging Worker should receive the focused failure output, the relevant changed files, the task acceptance criteria, and the latest checkpoint. It should attempt the smallest reasonable repair, rerun the failed check, and, when the `recoveryAttemptPolicy` bound of materially different repairs for that failure fingerprint is reached (§26.3; technical architecture §76.2), hand the failure to the graduated recovery ladder (§28.2) — change strategy, backtrack, delegate, escalate, or report a truthful blocker — rather than repeating the same repair.

The final result should distinguish between passed checks, skipped checks, failed checks, environment failures, and checks that could not be run. “No test command was available” must not be presented as “tests passed.”

### 23.16 Cost, token, and resource telemetry

The application should show token usage, request count, model selection, estimated cost, duration, process time, and disk usage for each task when the provider exposes the relevant data. This usage telemetry is informational and has no execution-authority semantics; Nirman imposes no task budget. A user MAY declare an explicit policy stop condition, which is a user decision under permission authority, off by default, and never a runtime budget.

Before starting a large task, Nirman should provide an approximate resource forecast based on the number of workers, expected context size, selected models, and validation stages. During execution, it should continuously report usage. Adaptation — reducing concurrency, compacting context, batching work, or pausing new optional work — responds to physical resource pressure and provider context capacity, never to token, request, cost, or elapsed-time usage. Token, cost, time, and request telemetry never terminates, throttles, or degrades an end-to-end goal. Hard safety limits, destructive-process watchdogs, provider policy limits, operating-system protection limits, and an explicit user-declared policy stop condition may still stop a task when necessary. When an anomalous or policy-violating condition is detected, the supervisor preempts the offending worker via `SupervisorPreemptionProtocol` (technical architecture §58.11.2), revoking its active lease in the SQLite ledger and immediately severing write capabilities.

### 23.17 Review-only and release workflows

Nirman should include a review-only workflow that analyzes a diff, branch, checkpoint, or pull request without modifying the project. The review should prioritize correctness, security, performance, maintainability, test coverage, accessibility, and release risk.

A release workflow should run a clean validation pass, confirm that required metadata exists, verify that secrets are absent from the artifact, record dependency versions, generate checksums where appropriate, and provide a release report. Publishing, signing, uploading, or submitting the artifact should require explicit confirmation.

### 23.18 Recommended advanced architecture

The expanded runtime should use the following internal components:

```text
Task Controller
    ├── Requirements and Plan Manager
    ├── Context and Repository-Map Engine
    ├── Worker Registry and Delegation Manager
    ├── Policy and Approval Engine
    ├── Tool Gateway
    ├── Process and Workspace Manager
    ├── Checkpoint and Session Manager
    ├── Event Stream and Activity Log
    ├── Validation and Visual QA Manager
    ├── Provider Router and Fallback Manager
    ├── Skill and Extension Registry
    └── Reconciliation and Release Manager
```

The Tool Gateway should be the only component allowed to invoke filesystem, terminal, browser, external-tool, or build actions. The Task Controller should decide what work is needed, while the Policy Engine decides whether a proposed action is permitted. This separation prevents a model response from becoming an uncontrolled system action.

---

## 24. Advanced Roadmap Priorities

The capabilities above should be introduced in the following order.

| Priority | Capability group | Reason |
|---|---|---|
| P0 | Project context, repository map, structured events, checkpoints, permissions | Foundational reliability and safety |
| P1 | Plan/build/review modes, background tasks, session resume, testing and repair | Makes the core app genuinely autonomous |
| P1 | Usage telemetry, resource integrity, loop detection, provider routing, fallback, provenance | Controls operational risk and user trust |
| P2 | Specialized workers, worker chains, isolated workspaces, reconciliation | Enables higher-quality parallel development |
| P2 | Skills, project extensions, hooks, external tools | Adds domain-specific capability without hard-coding everything |
| P2 | Screenshots, visual QA, AST/LSP edits | Improves quality beyond text generation |
| P3 | Browser automation (optional, external) | Auxiliary only; never a substitute for Nirman-managed local Android emulator validation |
| P3 | Headless automation, scheduled local tasks, remote worker connections | Expands automation after the local core is stable |
| P3 | Advanced native project profiles and multi-emulator testing | Expands beyond the initial supported stacks |

Nirman should not begin with unrestricted multi-agent parallelism. It should first prove that one worker can reliably inspect, plan, edit, test, and recover within a controlled workspace. Parallel workers should be added only after checkpoints, permissions, event logs, and reconciliation are dependable.

---

## 25. Updated Definition of a High-Quality Autonomous Task

A high-quality Nirman task is not merely a code-generation response. It is a reproducible development record containing the original request, project context, plan, selected worker roles, permissions, model routing, files changed, commands run, tests and screenshots, checkpoints, warnings, resource usage, and unresolved issues.

The task should be considered complete only when the requested acceptance criteria are satisfied or the application has clearly explained why they could not be satisfied. Every declared boundary operation must resolve its applicable integration contract and evidence dependencies before it can contribute to completion. The final result must not hide uncertainty behind confident wording.

> Nirman should optimize for **verified progress**, not maximum autonomous activity.

## 26. Implementation-Level Requirements for the Initial Architecture

The master specification defines product behavior, while this section makes the most important implementation mechanics explicit. The section is intentionally code-free: it describes the components, interfaces, state transitions, limits, and acceptance behavior that the engineering documents must implement.

### 26.1 Local control plane and persistent task daemon

Nirman should separate the desktop user interface from a local control plane. The interface may close, restart, or become unavailable without destroying a running task. A local task daemon should own task execution, worker processes, approvals, checkpoints, logs, and recovery.

The control plane should start when Nirman launches and should be able to continue as a user-scoped background process when the window is minimized or closed. It should not run as a system service by default. The user must be able to stop it from the application and from a visible operating-system process control action.

The daemon should persist task state in the authoritative local SQLite execution ledger or an explicitly accepted equivalent transactional store. Large logs and binary artifacts should be stored in task-specific directories, while the database stores metadata and references. In this specification, “project repository” means the user-owned Git/workspace and source revision, while “execution ledger” means Nirman’s authoritative SQLite store; these are separate persistence domains and MUST NOT be represented by one generic repository abstraction.

| Persistent object | Required information |
|---|---|
| Task | Goal, status, plan, current step, owner, resource requirements, timestamps |
| Worker | Role, process ID, workspace, model, permissions, heartbeat, status |
| Event | Sequence number, type, payload, timestamp, task and worker IDs |
| Approval | Requested action, policy reason, decision, user, expiry |
| Checkpoint | Revision, changed files, preview state, test state |
| Artifact | Path, type, size, checksum, build profile, creation time |
| Recovery record | Failure fingerprint, attempted strategies, next action |

After a restart, the daemon should rehydrate tasks from the database, verify that worker processes and workspaces still exist, mark lost processes as recoverable failures, and offer resume-from-checkpoint rather than pretending that execution continued uninterrupted.

### 26.2 Worker communication protocol

Workers should communicate through a local event bus and durable task ledger rather than editing shared Markdown files as their only coordination mechanism. Markdown summaries may remain useful for humans, but machine coordination requires typed messages and transactional task updates.

Every worker message should contain the following fields:

> **Schema projection:** `WorkerMessage` is defined in `nirman-schemas.md` §1.13. Owner: BS §26.2.

`WorkerMessage.messageType` is a logical application-message classification carried inside the `WorkerMessage` payload/envelope; it is distinct from the `WorkerConnection` transport kind vocabulary in SCHEMAS §2.90. The supported logical classifications are `task_claimed`, `progress_update`, `question`, `dependency_ready`, `implementation_summary`, `test_result`, `review_finding`, `merge_request`, `approval_required`, `worker_failed`, and `task_completed`, and `message_acknowledged`. A worker that receives a message with `requiresAcknowledgement` set must send `message_acknowledged` carrying the acknowledged `messageId`.

Workers should use heartbeats while active. A worker that misses a configured number of heartbeats should be marked stale, its process should be inspected, and its task should be requeued or escalated. Messages should be idempotent so that replay after a daemon restart does not create duplicate changes.

Worker-message delivery has durable state `PERSISTED → DISPATCHED → ACKED`, with `REJECTED` and `DEAD_LETTERED` terminal delivery outcomes. A duplicate `messageId` or deduplication key is a no-op only when its immutable payload fingerprint matches; a conflicting duplicate is rejected and quarantined. Every application-critical `WorkerMessage` MUST identify its owning `TaskNode` through `taskNodeId`. The supervisor resolves `deliveryAttemptPolicy` from that `TaskNode` revision; it MUST NOT infer the policy from worker identity, message type, or task-level recovery policy. A message becomes `DEAD_LETTERED` when deserialization/digest verification fails or its node-declared `deliveryAttemptPolicy` is exhausted without `ACKED`. Quarantine is durable state on `WorkerMessage`: `quarantineReason` and `quarantinedAt` are required when quarantined, write-once, and retained outside ordinary message deletion. Late results after a terminal join are stored as non-mutating `WorkerMessage` records with `quarantineReason`/`quarantinedAt` and cannot alter authoritative state. `CANCEL`, `FENCE`, `REPLACE`, `PLAN_SUPERSEDED`, `RECONCILE`, and `RECOVER` traffic crosses a reserved-capacity control lane at the WorkerConnection transport (technical architecture §57.11.2, §58.11.2): bulk payloads can never occupy the lane's capacity, and control delivery is bounded under saturation. Control traffic remains subject to the same lease fencing and supervisor authority.

Worker messages follow persist → dispatch → receive → accept → apply → durable-ack. Transport state (`deliveryState`) and application state (`processingState`) are independent: `RECEIVED` never counts as application, and `APPLIED` records only a durably committed authoritative transition; `REJECTED` and `DEFERRED` carry a durable `failureCode` and reference. Delivery is at-least-once with idempotent authoritative application. Ordering is explicit per coordination stream: apply only when the sequence equals the expected sequence, hold when behind or ahead, treat duplicates as no-ops, and reconcile a persistent gap. No worker waits synchronously on another worker: cross-worker waits MUST be expressed as durable `AwaitCondition` records (technical architecture §58.11.1). Fan-in MUST be durable through `JoinBarrierState` (§23.4; technical architecture §58.5.1): a parent wakes only when its join contract becomes satisfiable.

### 26.3 Worker concurrency and resource limits

Nirman should not permit unlimited background workers. The scheduler should enforce global and per-task limits based on CPU cores, memory, disk availability, provider concurrency, and user configuration.

| Resource | Initial default policy |
|---|---|
| Concurrent write-capable workers per task | 3 |
| Concurrent read-only workers per task | 5 |
| Total active workers | Minimum of 8 or available-resource policy |
| Worker heartbeat interval | 10 seconds |
| Worker stale threshold | 60 seconds, configurable |
| Default task wall-clock policy | No artificial completion limit. Nirman does not terminate, degrade, or block a valid task because of elapsed task duration, token consumption, request count, or monetary expenditure. Execution is constrained only by actual host, workspace, process, emulator, storage, concurrency, and liveness resource integrity. |
| Default `recoveryAttemptPolicy` per failure fingerprint | 3 materially different repairs, not three identical retries; reaching the bound escalates through the §28.2 recovery ladder and never ends the goal (an anti-thrashing constraint, not an AI-usage budget) |
| Default task context capacity | The selected provider's actual context capacity, fit by `ContextCapacityPlanner`; visible, and a technical capacity rather than a usage budget |
| Default disk quota per task | 10 GB unless project policy overrides |

The scheduler should reserve resources before launching a worker, release them after completion, and reduce parallelism when the system becomes constrained. A user should be able to pause new workers while allowing active workers to finish.

Swarm admission MUST also enforce per-parent child concurrency, task queue depth, emulator-slot reservation, provider-concurrency reservation, and reserved recovery/validation capacity. These are physical/runtime controls only. AI token, request, monetary, reasoning, or elapsed-goal usage remains telemetry and MUST NOT enter admission or termination decisions.

A paused worker MAY be terminated under physical memory pressure and relaunched from durable state when the task resumes (ADR-222). Pause never depends on process liveness, and this termination is a physical resource action — it is not an AI-usage, provider-request, monetary, or duration limit (§72; ADR-218).

### 26.4 Deterministic reconciliation of parallel changes

Parallel worker results must never be copied directly into the main workspace without reconciliation. Each write-capable worker should operate in a dedicated worktree or copy-on-write workspace based on a known parent checkpoint.

The reconciliation process should follow these stages:

```text
Freeze parent checkpoint
    ↓
Collect worker commits and structured summaries
    ↓
Compare changed files and dependency manifests
    ↓
Detect overlapping edits and incompatible assumptions
    ↓
Apply non-overlapping changes automatically
    ↓
Send overlapping changes to reconciliation worker
    ↓
Run formatter, type check, tests, and build
    ↓
Create an integration checkpoint
    ↓
Present conflicts and evidence to the user
```

The reconciliation worker must not silently choose a winner. Tie-breaking should prefer the change that satisfies the current acceptance criteria, preserves existing public behavior, passes more validation, and changes fewer unrelated files. When evidence is insufficient, the system should preserve both alternatives in isolated branches and ask the user.

Partial integration should be transactional. If the integrated workspace fails its required quality gates, Nirman should roll back to the parent checkpoint or keep the result isolated for review. The main workspace must never be left in an unknown half-merged state.

### 26.5 Sandbox profiles and operating-system isolation

Path-based permissions are necessary but are not sufficient as a sandbox. Nirman should implement multiple sandbox profiles.

| Profile | Isolation approach | Intended use |
|---|---|---|
| Trusted local | User process with workspace and command policy | Fast development on trusted repositories |
| Restricted process | Windows job object, restricted token, controlled environment, workspace-only paths | Default autonomous execution |
| High-risk restricted process | Restricted token, isolated workspace ACLs, filtered environment, strict Job Object limits, and disposable emulator snapshot | High-risk builds, untrusted dependencies, or hostile repositories |
| Disposable/Isolated | Temporary, fully isolated environment destroyed after use; no access to the durable workspace, credentials, or host state | Unverified packages and untrusted code execution (§26.7; technical architecture §9.4) |
| Review-only | No write access and no arbitrary process execution | Diff, security, and architecture analysis (§23.17) |

This table is the canonical sandbox-profile set: exactly these five profiles exist, technical architecture §9.1 restates them without adding or removing one, and a profile that is not tabled here cannot be assigned to a worker. They are sandbox profiles in the sense of technical architecture §16.2.2 — process isolation and resource limits — and are not the execution profile of that section, which is a distinct PolicyAuthority concept with exactly one instance. The exact isolation technology may vary by Windows edition and deployment environment, but the abstraction must be stable. Every worker receives a declared profile, workspace mount, environment variables, network policy, process quota, and cleanup policy.

### 26.6 Resource quota enforcement

The runtime should monitor CPU, memory, disk, process-count, output-size, elapsed time, and network usage. Ordinary usage thresholds should trigger telemetry, throttling, concurrency reduction, context compaction, or an approval request when the user has configured one. Windows Job Objects should be used where appropriate for process-tree accounting and termination. Hard operating-system safety limits, unresponsive-process watchdogs, Windows Job Object limits, restricted-token boundaries, and sandbox protection limits may terminate a process when necessary to protect the computer or workspace.

The graduated quota-response thresholds and the constrained-host predicate are **owner-approved canonical values** (ADR-229). This section is their single normative authority; no other section, table, or registry restates them, and a citation elsewhere resolves here. For each monitored resource dimension, measured against that dimension's configured quota, the runtime MUST apply:

| Threshold | Owner-approved canonical response |
|---|---|
| 70% of quota | **Telemetry response.** Record the measured pressure in `ResourceIntegrityRecord.observedPressure` and surface it in the task telemetry of §27.11. `pressureResponse` remains `NONE`: no work is queued, throttled, delayed, denied, degraded, or ended |
| 85% of quota | **Throttling response.** Begin the ordered responses of §72 for newly arriving work — queueing, then scheduling. Already-running work continues undisturbed |
| 95% of quota | **Worker-admission response.** Stop admitting additional workers against `ResourceIntegrityRecord.admittedCapacity`. Already-admitted workers continue to completion |

The constrained-host predicate is deterministic and total; it has no discretionary form:

`CONSTRAINED_HOST := (free_memory < 15%) OR (free_disk < 10 GB)`

Both operands are host-level measurements taken at the same observation: `free_memory` is the percentage of host memory currently free, and `free_disk` is the absolute quantity of free disk on the volume backing the active task workspace. The predicate is true when either disjunct holds and false only when both fail, so an implementation cannot resolve it by judgement.

Crossing any threshold, or entering `CONSTRAINED_HOST`, MUST NOT terminate an autonomous goal, cancel a task, or kill a running worker merely because the threshold was crossed. These are resource and concurrency controls and nothing else: the responses above are the §72 ordered responses applied before any blocking outcome, `BLOCKED_NO_SAFE_PATH` remains reachable only when no safe path remains, and goal termination stays governed exclusively by the five goal-level terminal conditions of §27.10. These thresholds carry no AI-usage, token, request, cost, or elapsed-time semantics (§72; ADR-218).

A quota event should pause the worker, capture diagnostics, and explain whether the task can resume with a larger limit. It should not kill the process without preserving the latest checkpoint and event log.

### 26.7 Dependency and artifact safety scanning

Before running newly downloaded dependencies or build scripts, Nirman should record the package name, version, source, lockfile change, and requested network access. The runtime should run available malware, secret, license, and vulnerability checks before promoting a dependency into an autonomous build profile.

A package that cannot be scanned should be labeled unverified. The user may approve it for a restricted or disposable environment, but it should not silently run with full local privileges.

Generated artifacts should be scanned for embedded secrets, unexpected executables, suspicious network destinations, and files outside the expected output directory. Release reports should record scan results and unresolved warnings.

### 26.8 Browser isolation and visual testing

Browser automation is optional and external to the Android validation path. It may assist auxiliary work such as reading documentation or inspecting a web service the generated application consumes. It is never a validation surface for the generated Android application: Nirman-managed local Android emulator execution per §59 is the only core validation path, and a browser observation must never be cited as evidence that Android behavior is correct.

When enabled, browser automation should use a dedicated Nirman-managed browser profile, separate from the user’s personal browser profile, cookies, extensions, saved passwords, and downloads. Test sessions should use synthetic data and disposable storage by default.

The browser automation `ToolSession` — a tool used by the Repository Scout or Visual QA Worker, not a worker role — should expose only approved routes and local development origins. External navigation should be controlled by the network policy. Screenshots, console logs, network failures, accessibility findings, and interaction traces should be attached to the task record.

### 26.9 Preview state, checkpoints, and rollback

The preview manager should associate every running preview with a project revision and checkpoint ID. When files change, it should report whether the preview hot-reloaded, partially reloaded, or required a full restart.

When the user reverts a checkpoint, Nirman should stop or invalidate the preview if its running revision no longer matches the restored project. It may hot-reload only when the preview runtime confirms that the restored state is safe and complete. The UI should never show a preview as current when it represents a different checkpoint.

### 26.10 Responsive and multi-emulator preview

The Android preview should support named emulator profiles for phone, tablet, portrait, landscape, Android version, architecture, screen density, and API level. A visual test should launch the same flow across selected Nirman-managed emulator profiles, compare screenshots, and record profile-specific findings.

Android preview should use an emulator-manager abstraction that reports Nirman-managed local Android emulator identity, connection state, platform version, architecture, available storage, hot-reload state, logs, and build/install status. The first implementation may support one Nirman-managed local Android emulator at a time, but the protocol should allow multiple emulator sessions later.

### 26.11 Toolchain version management

Nirman should not rely on one globally installed toolchain. Each Android project should declare required versions or compatible ranges for Java, Gradle, Android Gradle Plugin, Kotlin, Android SDK, platform-tools, emulator system images, and NDK/CMake when required (ADR-257).

The runtime should resolve a project toolchain through a version manager, portable installation, or explicitly configured local path. Each project receives isolated environment variables, cache paths, process scopes, and toolchain bindings so incompatible projects cannot silently change one another’s environment. Two projects with incompatible versions must be able to run without silently changing one another’s environment.

The environment record should contain executable paths, detected versions, source of installation, compatibility result, and reproducibility status. A build must fail with a diagnostic when the requested toolchain cannot be resolved.

### 26.12 Android runtime abstraction

Although Nirman runs as a Windows desktop application, its generated target is Android. Runtime operations should use an Android-focused interface defining process launch, termination, filesystem policy, environment discovery, port management, emulator and emulator control, Logcat capture, Gradle execution, quotas, and APK artifact handling. The desktop host may use Windows-specific process and sandbox implementations, but the generated-project contract remains Android-specific.

### 26.13 Background approvals and notifications

When a minimized or background task requires approval, the control plane should create a durable approval request with an expiry policy. The desktop application should display it on return and may use an operating-system notification when notifications are enabled.

The user should be able to approve once, approve matching actions for the session, deny once, deny the task, or pause the task until later. An approval must be bound to the exact action, workspace, worker, and policy context that generated it. A pending approval request expires in exactly two ways, whichever comes first: immediately when the bound action, task state, or policy context changes (context expiry), or when the per-project approval-expiry clock of §80.3 (default 24 hours, range 1–168 hours) elapses (clock expiry). Both emit `approval_expired`; expired approvals must not be reused, and a session-scoped approval additionally ends with its session.

### 26.14 Continuous execution state machine

Long-running tasks should use an explicit state machine rather than an informal loop.

```text
QUEUED
  ↓
PLANNING
  ↓
READY
  ↓
RUNNING
  ├── WAITING_APPROVAL
  ├── WAITING_RESOURCE
  ├── RECOVERING
  ├── PAUSED
  ├── FAILED_RETRYABLE
  └── CANCEL_REQUESTED
  ↓
VALIDATING
  ↓
RECONCILING
  ↓
COMPLETED or ESCALATED
```

Every state transition should be persisted with a reason and event reference. A task may continue automatically only from states marked recoverable. The recoverable states are `FAILED_RETRYABLE` and `RECOVERING`. A task that reaches `ESCALATED` must require a new user action or explicit retry strategy. `CANCEL_REQUESTED` marks requested, in-flight cancellation: the task performs no further autonomous transitions once entered, teardown completes through cancellation propagation (BS §52.12), and the §27.10 completion classification derives `Cancelled` from this state. A cancel request is admitted from every non-terminal state: `CANCEL_REQUESTED` is reachable from each of the other twelve states and from none of `COMPLETED`, `ESCALATED`, or `CANCEL_REQUESTED` itself.

`CANCEL_REQUESTED` is a **terminal** member of this state set. There is no `CANCELLED` task-execution state and none may be added: the set above is closed. "Teardown finished" is not a task state and is never represented as one — it is observed through the §27.10 goal-level completion classification (`Cancelled`) and the cancellation-propagation record of §52.12, which are separate vocabularies that cite the task state rather than extending it. A consumer that needs to know whether teardown has completed reads the propagation record and the completion classification; it must not infer completion from, or wait for, a further task transition that will never arrive.

This is the canonical **task-execution state set** (`TaskExecutionState`). It is the only vocabulary for the state of one autonomous task, and technical architecture §5.1 implements it with exactly these names. It is distinct from, and nested inside, the **session product lifecycle** of §33.2 (`ProductLifecycleState`, whose machine-readable enum is fixed in §5.7.2): a session in `Implementing` may own many tasks, each in one of the states above. Kernel cycle outcomes (technical architecture §71.4) and completion classifications (§27.10) are neither task nor session states; the §33.2 mapping table fixes how each of them projects onto these two sets. No document may introduce a further task or session state vocabulary (AGENTS.md: one canonical lifecycle).

### 26.15 Updated implementation acceptance criteria

The initial architecture is not complete until it can demonstrate the following behavior:

1. A background task survives closing the Nirman window and continues through the control plane.
2. An active task starts the control plane at user login after reboot and resumes from its last validated checkpoint without requiring the UI to be opened.
3. Suspend, resume, and hibernate transitions leave a durable event and eligible processes, ports, emulators, and provider requests are revalidated before continuation.
4. Two independent workers can run in isolated workspaces without changing the main project.
5. A worker timeout or crash produces a durable failure record and a recovery decision.
6. The reconciliation process detects overlapping edits and never silently overwrites one worker.
7. The runtime enforces a configured process, memory, disk, time, and output limit.
8. A restricted worker cannot read a protected environment file or write outside its workspace.
9. Browser tests use a dedicated profile with no personal cookies or credentials.
10. Reverting a checkpoint cannot leave the live preview pointing to an unknown revision.
11. Two projects with different toolchain versions can run without global version contamination.
12. A background approval request remains visible after the application is minimized or restarted.
13. The event log can reconstruct the task’s plan, worker actions, approvals, failures, checkpoints, and final result.
14. A persistent worker terminal preserves working directory and environment state, handles declared safe interactive prompts, records the Windows shell profile, and reconnects with searchable rolling logs.
15. A skill can be scanned, invoked through a declared contract, and denied when it requests undeclared tools or permissions.
16. The repository map updates incrementally, affected tests are computed from dependency evidence, checkpoint retention preserves a restore path, and architectural-drift checks run during long tasks.
17. The live application preview and nested execution surface remain visible together and refer to the same project revision.

## 27. Product Requirements for Goal-Based and Persistent Autonomy

This section defines advanced autonomy requirements for Nirman. These are product and system requirements, not implementation code. The requirements make long-horizon work, background execution, lifecycle automation, checkpoint granularity, recovery, context scaling, and external tool interoperability explicit.

### 27.1 Goal Mode

Nirman must provide a **Goal Mode** for tasks where the user defines a completion condition once and expects the application to continue working without repeated prompts.

**Goal Mode is not a second operating mode.** ADR-226 leaves Nirman exactly one operating mode — Autonomous-build — and withdraws every user-selectable autonomy level, so the user never selects an autonomy level and instead states a goal; Goal Mode names the *long-horizon task shape* within that one mode, namely a task whose completion condition the user declares once, rather than an alternative to it. The seven modes ADR-226 withdraws (Plan, Explore, Assisted build, Autonomous build, Review, Debug, Release) and the two approval profiles it collapses were autonomy levels and approval profiles, and none of them is this task shape; what they encoded survives as observation-only and planning worker roles and as the single Autonomous-build approval policy. Every Goal Mode task therefore runs under the one policy of §23.3 and §23.7, and no Goal Mode task offers a selectable autonomy level.

A Goal Mode task must contain:

| Goal field | Meaning |
|---|---|
| Goal statement | Natural-language description of the desired result |
| Completion conditions | Testable conditions that determine whether the goal is complete |
| Scope | Project, folders, files, routes, modules, or platform targets included |
| Resource policy | Live telemetry of time, turns, tokens, and estimated cost for observability; adaptive runtime management of CPU, memory, disk, process, emulator, concurrency, and liveness signals only |
| Resource requirements | Physical resources the goal needs (CPU, memory, disk, processes, emulator slots, workspace I/O, concurrency), evaluated by runtime resource integrity (§72); AI usage is telemetry only and there is no completion lock |
| Allowed autonomy | Permitted tools, network categories, worker roles, and schedules under the single Autonomous-build policy (§23.3) |
| Stop conditions | User-declared policy stop conditions and the safe terminal states of §33.2; never a runtime-created pause |
| Progress state | Completed work, active work, blocked work, and next strategy |
| Validation plan | Tests, builds, screenshots, device checks, and review gates |

The completion condition must be stored as a durable task contract and evaluated after every validation cycle. Nirman must not report success merely because the model stopped generating text. It must show which completion conditions passed, failed, were skipped, or remain unverified.

Goal Mode should support a user instruction such as “continue until the application builds, the required tests pass, the preview has no runtime errors, and all acceptance criteria are satisfied.” The mode should continue working across multiple agent turns and worker handoffs. Physical resource signals trigger adaptation rather than termination, and AI usage is telemetry only; only an explicit user-declared policy stop condition, safety stop conditions, provider or environment unavailability, cancellation, or unrecoverable failure may end execution.

Background work runs under the single Autonomous-build policy of §23.7 (ADR-226): routine reversible operations inside the approved workspace proceed without prompts, while deployment, signing, credential access, remote pushes, destructive commands, protected paths, and unapproved sensitive-data transmission stay hard-gated. Nothing is selected, because there is nothing else to select.

### 27.2 Non-blocking background tasks

Nirman must support background tasks that do not block the user from working in the same application or using the rest of the computer. A background task must have its own task panel, workspace state, worker processes, event stream, resource requirements, and notification behavior.

The user should be able to start a background task, continue editing another project or task, inspect progress without taking focus, pause or cancel it, approve a pending action, and open the task’s isolated workspace. A background task must never steal keyboard or mouse focus from the user’s active application.

When a task finishes, pauses, fails, or needs approval, the application should use an in-app notification and an optional operating-system notification. The notification must identify the project, task, state, required action, and a direct path to the relevant task view.

The task should also appear in a tray badge, durable task queue, and startup summary after reboot. If operating-system notifications are suppressed, a pending decision must remain visible when the application reconnects and must not silently park the task.

### 27.3 Isolated sub-agent workspaces

Every write-capable sub-agent must receive an isolated Git worktree, branch, copy-on-write workspace, or disposable project workspace. The isolation method, parent revision, allowed files, and cleanup policy must be visible in the task record.

Sub-agents may work concurrently when their task contracts are independent. Nirman must prevent two write-capable sub-agents from modifying the same mutable workspace at the same time. The main project must remain unchanged until the reconciliation contract has completed.

Each sub-agent must return a structured handoff containing its objective, files inspected, files changed, commands run, tests completed, assumptions, unresolved issues, and recommended next action. The parent orchestrator must decide whether the handoff satisfies the dependency and acceptance criteria.

### 27.4 Lifecycle hooks

Nirman must define a named lifecycle-hook system so that policy, validation, automation, and integrations can attach to predictable events. Hooks may invoke a deterministic local action, request approval, call an approved external tool, or start a specialized worker, subject to policy.

| Hook category | Required events |
|---|---|
| Session | `session_started`, `session_resumed`, `session_paused`, `session_ended` |
| Task | `task_created`, `task_planned`, `task_started`, `task_completed`, `task_failed`, `task_escalated` |
| Agent loop | `before_reasoning`, `after_reasoning`, `before_tool`, `after_tool`, `before_validation`, `after_validation`, `agent_stopped` |
| Permission | `approval_requested`, `approval_granted`, `approval_denied`, `approval_expired` |
| Worker | `worker_created`, `worker_started`, `worker_waiting`, `worker_failed`, `worker_completed`, `worker_requeued` |
| Workspace | `workspace_created`, `checkpoint_created`, `checkpoint_restored`, `merge_started`, `merge_completed`, `merge_conflict` |
| Context | `context_loaded`, `context_compacted`, `context_excluded`, `context_capacity_reached` |
| Runtime | `process_started`, `process_failed`, `process_terminated`, `quota_reached`, `preview_started`, `preview_stale` |
| Configuration | `provider_changed`, `policy_changed`, `skill_loaded`, `external_tool_connected` |

Every hook invocation must have a timeout, permission scope, correlation ID, and failure policy. A mandatory security hook must not be disabled by model output or ordinary project instructions. Hook failures should pause the affected action when the hook is marked blocking; otherwise, they should be recorded as warnings.

### 27.5 Scheduled automations

Nirman must support recurring local automations independently of chat sessions. A scheduled automation must define a trigger, project, goal, resource requirements, workspace policy, approval behavior, notification policy, and retention policy.

Supported trigger types should include a fixed interval, a local calendar schedule, project-file change, failed validation, new checkpoint, and user-defined manual trigger. Scheduled tasks should initially be limited to safe local activities such as running tests, checking dependencies, refreshing documentation, generating reports, and preparing review summaries.

Publishing, pushing, signing, submitting, purchasing, or using personal credentials must never be scheduled without an explicit per-run approval policy. The scheduler must show the next run, previous run, current status, failure history, and pause/disable controls.

### 27.6 Two-tier checkpoint model

Nirman must implement two distinct checkpoint tiers.

| Checkpoint tier | Scope | Use case |
|---|---|---|
| File-level checkpoint | Individual file or small file group | Fast undo of an isolated edit or patch |
| Task-level checkpoint | Full project revision, metadata, preview state, and validation state | Revert an autonomous feature or recover a failed task |

File-level checkpoints should be created before targeted patches or manual edits that the user asks the agent to perform. Task-level checkpoints should be created before multi-file autonomous work, worker integration, packaging, or release preparation.

Restoring a file-level checkpoint must not silently restore unrelated files. Restoring a task-level checkpoint must restore the complete project revision and invalidate or restart any preview that does not match the restored state.

### 27.7 Backtracking-based recovery

Repair loops must include a backtracking strategy, not only a retry strategy. When an approach fails, Nirman should be able to return to the last known-good file-level or task-level checkpoint, record the failed strategy, and attempt a materially different approach.

A recovery cycle should follow this pattern:

```text
Detect failure
    ↓
Capture failure fingerprint and evidence
    ↓
Classify whether the approach is locally repairable
    ↓
Attempt a minimal repair when appropriate
    ↓
If repeated or structurally blocked, restore last known-good checkpoint
    ↓
Change strategy, worker role, context, or model profile
    ↓
Run validation again
    ↓
Continue, pause, or escalate with evidence
```

Nirman must distinguish between a new strategy and a repeated variation of the same failed action. The recovery record should explain what changed between attempts. A task should continue through additional strategies and adaptive resource management. It should stop only on one of the five goal-level terminal conditions of §27.10; a missing requirement, a required user decision, or an unavailable environment or provider is a requirement-level `BLOCKED` or `USER_REQUIRED` decision under §27.10, which the goal continues around rather than a reason to end it. Ordinary usage thresholds are guardrails, not automatic completion locks.

### 27.8 Context-scaling modes

Nirman must support two context strategies because configured providers may have very different context capacities. These two strategies are a coarse scaling projection over the six normative retrieval modes of §19.1, not a competing taxonomy: *indexed retrieval mode* selects among `EXACT`, `SEMANTIC`, `TEMPORAL`, `STRUCTURED_MEMORY`, and `COMPACTED`, while *large-context mode* corresponds to `LARGE_CONTEXT`. The six modes of §19.1 remain the normative set; this section introduces no seventh mode and no alternative enumeration.

| Context mode | Behavior | Best use |
|---|---|---|
| Indexed retrieval mode | Provide repository map and retrieve relevant files, symbols, tests, and documentation | Small or medium context providers and very large repositories |
| Large-context mode | Provide a near-full repository representation after filtering secrets, binaries, and irrelevant generated files | Providers with large context capacity and repository-scale refactors |

The context planner should select a mode based on provider capability, project size, task type, provider context capacity, privacy policy, and user preference. The task record must show which mode was used, what content was included, what was summarized, and what was excluded.

Large-context mode must not mean sending secrets or unbounded generated files. The exclusion and redaction policy remains active regardless of provider capacity.

### 27.9 Optional MCP-compatible extension layer

Nirman must provide an optional extension layer compatible with the Model Context Protocol or an equivalent standardized external-tool protocol. The internal Tool Gateway remains authoritative for local files, processes, policies, previews, and credentials, while external servers may provide approved capabilities such as issue tracking, design inspection, documentation search, databases, observability, or browser services.

Every external tool connection must declare its server identity, available tools, network destination, data scope, worker access, approval policy, and disable action. External tools must be scoped per project or worker where possible. Their inputs and outputs must be recorded in the activity log.

MCP-compatible tools must not bypass Nirman’s permission engine. A tool request that reads a protected file, accesses an external directory, sends project content outside the configured provider policy, or performs an external side effect must still be evaluated by Nirman.

### 27.10 Completion and continuous-work contract

Nirman should continue working until the goal is complete **or until a defined stop condition is reached**. Nirman separates two vocabularies that earlier revisions conflated into one stop list, and this section is the canonical owner of both. No other section restates either list; §27.7 and §27.11 cite this section.

**Requirement-level decisions** are recorded on one requirement and never end the goal. When a requirement cannot advance, the runtime records exactly one of:

| Decision | Meaning |
|---|---|
| `BLOCKED` | A dependency, environment capability, permission, or external fact is missing at the current recovery level |
| `USER_REQUIRED` | The requirement reached recovery level 8 or 9 of technical architecture §28.1, and the requirement, permission, or external fact is genuinely missing |

After either decision the goal continues every requirement that does not depend on it (ADR-226 rule 4; §29.4; §69.11). **Provider failure, a missing environment capability, a required human decision, and repeated strategy failure are requirement-level blockers, never goal stop conditions.** Provider failure routes to provider failover and context reconstruction; a missing capability routes to environment preflight and repair; a required decision is recorded as `USER_REQUIRED`; repeated strategy failure routes to `RecoveryAuthority` and the technical architecture §28.1 ladder.

**Goal-level terminal conditions** are the only ways a goal ends. There are exactly five, and the set is closed:

| # | Condition | Derived classification |
|---|---|---|
| 1 | All required completion conditions pass | Completed, or Completed with warnings |
| 2 | The user or policy cancels the goal | Cancelled |
| 3 | An explicit hard safety or policy limit is reached, including a safety policy denial | Escalated, or Failed |
| 4 | An unresponsive or dangerous process must be stopped to protect the computer | Failed |
| 5 | Every remaining requirement carries `BLOCKED` or `USER_REQUIRED` and no independent work remains | Reported as `PARTIALLY_BLOCKED` per §29.4, classified Blocked or Escalated |

Exhaustion of materially equivalent recovery attempts is not itself a goal stop condition: reaching the `recoveryAttemptPolicy` bound triggers strategy change, backtracking, delegation, degradation, or a truthful requirement-level blocker (§26.3, §27.7), and only condition 5 ends the goal. Token, request, cost, and elapsed-time telemetry never ends, pauses, throttles, or degrades a goal; physical resource pressure triggers adaptation per §72, and the runtime may show an informational notice. No document may introduce a further stop-condition vocabulary (AGENTS.md: one canonical lifecycle).

The application must never claim that it “worked until complete” if it stopped because of a limit or error. It should present a completion classification:

| Classification | Meaning |
|---|---|
| Completed | All required conditions passed |
| Completed with warnings | Required conditions passed but non-blocking issues remain |
| Blocked | A dependency, environment, permission, or decision is missing |
| Escalated | Automated strategies were exhausted and user input is required |
| Cancelled | The user or policy stopped the task |
| Failed | The task ended without satisfying the goal and without a recoverable next step |
| `PARTIALLY_BLOCKED` | Independent work is exhausted while at least one requirement carries `BLOCKED` or `USER_REQUIRED`; reported per §29.4, naming the blocked requirements, their decisions, and the automatic paths attempted |

`PARTIALLY_BLOCKED` is a member of this completion-classification vocabulary and of no other. It is **not** a `TaskExecutionState` (§26.14), **not** a `ProductLifecycleState` (§33.2), and **not** a kernel cycle outcome (technical architecture §71.4): it is the user-facing report derived from goal-level terminal condition 5 above, and it is never presented as completion and never as a pause (ADR-226 rule 4; §29.4). A goal reporting `PARTIALLY_BLOCKED` projects onto `TaskExecutionState.ESCALATED` for each blocked requirement and onto `COMPLETED` for each requirement that finished, exactly as the §33.2 mapping table requires. No document may promote `PARTIALLY_BLOCKED` into a task or session state vocabulary (AGENTS.md: one canonical lifecycle).

### 27.11 Execution surface, evidence, and continuous validation

The chat interface is the **task launcher**, not the execution engine. After a user starts a task, Nirman must continue independently in the background under the task’s stored goal contract, permissions, resource requirements, runtime integrity conditions, and stop conditions. The user must be able to close or minimize the interface and later reconnect to the same persisted task state.

Every autonomous task must expose a visible execution plan with phases, dependencies, progress, checkpoints, active workers, blocked work, and completion state. The plan must be durable and must update as new evidence changes the implementation strategy. The application must not replace a plan with a generic spinner or imply that a task is complete only because a model response ended.

The task view must support an expandable execution tree. The tree should show the parent goal, phases, sub-tasks, worker handoffs, commands, previews, tests, builds, security checks, visual checks, repair attempts, approvals, and checkpoint operations. Each node must have a state, timestamps, owner, workspace, evidence references, and failure or warning information where applicable.

The task view must expose runtime telemetry sufficient to understand what is happening without opening raw logs:

| Telemetry | Required behavior |
|---|---|
| Current goal | Show the active goal and exact completion conditions |
| Elapsed time | Show task and current-step duration |
| Turns and requests | Show model turns, provider requests, cancellations, and retries |
| Token and resource usage | Show token estimates or usage, cost where available, CPU, memory, disk, and process consumption |
| Active workers | Show worker roles, current actions, heartbeats, workspaces, and states |
| Last checkpoint | Link to the most recent validated file-level or task-level checkpoint |
| Current blocker | Show the dependency, failure, approval, or environment issue blocking progress |
| Next action | Show the next planned action or recovery strategy |
| Completion state | Show passed, failed, skipped, unverified, and remaining conditions |

Usage telemetry is informational and has no execution-authority semantics.

Status claims must be evidence-backed. A phase may be marked `completed` only when its declared evidence requirements pass. Evidence may include a successful command result, test report, build artifact, screenshot, device result, security scan, review record, or user-approved exception. Model-generated statements must be displayed as explanations, not treated as proof.

For an Android-target profile, the default autonomous validation loop should be:

```text
Launch the Nirman-managed local Android emulator
    ↓
Run focused Android tests and checks
    ↓
Run Android build or package validation
    ↓
Run security, dependency, and reliability checks
    ↓
Run Android device, accessibility, and visual QA
    ↓
Use browser validation only for a declared optional external/auxiliary surface
    ↓
Classify failures and warnings
    ↓
Repair or backtrack to a known-good checkpoint
    ↓
Revalidate the affected and regression checks
    ↓
Evaluate completion conditions through PreviewPromotionGate and evidence rules
```

#### Event-driven continuation and evidence feedback

The runtime must continue from durable events rather than waiting for another chat click. The following triggers are continuations of the existing lifecycle-hook, trigger, validation, and recovery contracts; they do not create a second scheduler or authority:

| Trigger | Automatic continuation | Required gate |
|---|---|---|
| `workspace_file_saved` | Run the affected formatter, lint, typecheck, and focused tests when enabled by the project policy | Changed-file scope and current revision |
| `build_completed` | Inspect the artifact, run the affected and regression checks, then collect runtime prerequisites | Build observation and artifact identity |
| `failure_observed` | Capture diagnostic output and stack-trace references, create a stable failure fingerprint, package the failure context, and schedule diagnosis or repair | RecoveryAuthority and checkpoint lineage |
| `dependency_changed` | Run compatibility, vulnerability, license, provenance, size, and duplicate-class checks before commit or build continuation | DependencyHealthService and policy decision |
| `promotion_or_export_requested` | Run health checks, artifact inspection, required validation, signing/certificate checks, and post-copy verification; retain last-known-good on failure | PreviewPromotionGate, artifact authority, signing authority, and export verification |
| `stream_reconnected` | Replay missing durable events and rebuild projections before resuming display or execution decisions | Event continuity and projection cursor |

A failure continuation must pass the real diagnostic context—failure fingerprint, relevant stack trace or process output, changed files, environment identity, prior attempts, checkpoint, and validation results—to the next authorized diagnostic or coding worker. A retry without new evidence, a changed strategy, or a changed authority context is not a new attempt. A recovery-attempt policy (`recoveryAttemptPolicy`) bounds how many materially different recovery attempts a task may make against one failure fingerprint before it must change course; it is policy-configurable and bounded. A recovery-attempt policy is an anti-thrashing and liveness constraint, not an AI token, request, monetary, reasoning, or duration budget (§72). Reaching its bound triggers strategy change, backtracking, delegation, escalation, degradation, or a truthful blocker rather than a blind loop.

Nirman uses Windows process and workspace isolation for local execution. The runtime must not imply that a Docker container, virtual machine, WSL environment, or other prohibited external sandbox was used. Nirman also has no generic web or cloud deployment target; `promotion_or_export_requested` refers to local Android preview promotion or declared APK artifact export.

Browser automation is never a required or authoritative completion stage for an Android-target profile. Nirman-managed local Android emulator evidence is authoritative for Android runtime behavior. The exact preview-promotion predicate is the canonical `PreviewPromotionGate` defined in technical architecture §73.5.1.

Nirman should not ask for approval for every small, reversible operation inside an approved workspace. It should request a decision only at defined policy boundaries, including protected-file access, risky dependency installation, external-service access, credential use, destructive operations, publishing, release signing, or any action outside the current workspace and policy scope. The approval request must identify the exact action, reason, worker, workspace, policy, risk, and available choices.

A task must terminate only on one of the five goal-level terminal conditions of §27.10: all required completion conditions pass; the user or policy cancels the task; an explicit hard safety or policy limit is reached; an unresponsive or dangerous process must be stopped to protect the computer; or every remaining requirement carries `BLOCKED` or `USER_REQUIRED` with no independent work left. A required user decision and an unavailable environment or provider are requirement-level decisions under §27.10, not terminations, and an unrecoverable failure on one requirement is recorded on that requirement while independent work continues. A routine event such as a saved file, completed build, captured error, dependency change, or successful worker response must not end the task; it must advance the applicable continuation trigger and validation path. Physical process, memory, disk, and concurrency pressure causes adaptation, throttling, or checkpointing per §72; token, cost, request, and elapsed-time telemetry is informational and causes no execution change; retry thresholds are policy—none is a fixed completion lock. If the screenshot or task view shows extended activity, that demonstrates persistent execution, not a guarantee that every goal can be completed without intervention.

The final task result must expose the requested goal, changed files, checkpoints, worker activity, commands, validation evidence, tests, builds, screenshots or device results where relevant, warnings, blockers, unresolved conditions, resource usage, and the final completion classification. The user should be able to reopen each evidence item from the result.

When evidence falsifies a premise that in-flight work depends on, the runtime MUST make the falsification durable (technical architecture §58.12.1), mark every currently dependent active assignment (`INVALIDATED` or `REVALIDATION_REQUIRED`), and quarantine the affected evidence and artifacts by default. Revalidation without replan is permitted only when the dependency graph proves the output's independence (technical architecture §36.4); affected output is discarded only when evidence proves it cannot be safely revalidated. No worker may continue consequential work on the falsified dependency until it is revalidated or its plan/work is reconciled; push notification and checkpoint reconciliation are both mandatory.

## 28. Complete Runtime and Self-Improvement Requirements

The Nirman runtime must be treated as the core product, not as a thin wrapper around model requests. It must own the complete development loop from goal intake through requirement extraction, planning, implementation, validation, repair, packaging, evidence-backed completion, and recovery.

### 28.1 Complete runtime control plane

The runtime must provide a stable supervisor, durable control plane, task-graph scheduler, worker lease manager, policy engine, Model Gateway, Tool Gateway, workspace/checkpoint manager, validation/evidence engine, recovery manager, memory manager, artifact/version manager, and self-improvement manager.

The desktop interface is a client of this runtime. Closing or restarting the interface must not destroy a running task. A model response is only one execution step; the runtime must continue through subsequent requests, tool calls, worker handoffs, validation cycles, and recovery strategies until the goal completes or a genuine hard stop condition occurs.

### 28.2 Deep recovery and problem solving

Nirman must use a graduated recovery ladder that begins with transient retry and focused diagnostics, then refreshes context and environment state, changes strategy or worker role, restores a known-good checkpoint, changes model or context profile, delegates to a specialist, and creates an isolated alternative solution before requesting user input.

Every recovery attempt must include a failure fingerprint, evidence, changed strategy, checkpoint reference, and validation result. Repeating the same command, patch, prompt, or model route does not count as a new attempt. The runtime should continue automatically whenever a safe new strategy is available.

**Android runtime sub-ladder (ADR-225).** Below the strategy-change rungs of the ladder sits an ordered runtime sub-ladder that `RecoveryAuthority` selects deterministically from the failure family of the fingerprint — never the model: (a) reload the running application (Compose reload, fast refresh, or incremental install per §44.1); (b) reseed — restore the `GoldenSnapshot`, reinstall, and re-apply `seedData`; (c) force-stop and relaunch the application; (d) uninstall and reinstall the artifact; (e) release and re-boot the emulator session; (f) re-verify and, if needed, re-provision the toolchain through `ToolchainProvisioner`. An install, launch, ANR, emulator, or ADB failure family enters at the lowest rung its fingerprint has not yet exhausted; a compile, resource, dependency, or signing family skips the sub-ladder entirely, because no runtime action can repair a build. For source compilation, resource linkage, and static Android API level failures, the `Debugging Worker` queries `EpisodicRepairPatternCatalog` (technical architecture §47.4) for proven, metamorphic-verified AST repair transformations matching the failure signature before triggering model-based deliberation passes. For runtime crashes and fatal exceptions, `CrashPatternAnalyzer` (technical architecture §47.4) parses Logcat stack traces, correlates failure frames with source symbols in `AndroidSymbolGraph`, and queries `EpisodicRepairPatternCatalog` for targeted repair transformations before model deliberation. Each rung is one recovery attempt with its own fingerprint entry; a rung that fails to change the observation is exhausted for that fingerprint and is not retried before the ladder moves up. Only when the sub-ladder is exhausted does the failure reach strategy change, checkpoint restoration, and the higher rungs.

### 28.3 Self-observation and self-evaluation

Nirman must create an episode record for every completed, failed, recovered, cancelled, or escalated task. Episode records should summarize the goal class, project profile, provider profile, plan, worker roles, actions, failures, recovery strategies, validation results, resource telemetry, user corrections, and final classification.

The runtime should measure goal completion, evidence completeness, regression rate, recovery success, strategy diversity, repair efficiency, tool reliability, provider reliability, self-update safety, attention reliability (§53.11), and human intervention rate — the eleven metrics of TA §29.2. These metrics should be visible for diagnosis and should not be optimized at the expense of correctness or safety.

### 28.4 Self-improvement manager

Nirman must distinguish runtime improvement proposals from reusable skill learning. After a complex task reaches a successful evidence-backed completion, the runtime may extract a reusable skill candidate from the validated execution episode. Extraction MUST preserve the task's evidence lineage, generalized
trigger conditions, required tools/capabilities, worker-role compatibility,
validation strategy, and known limitations. A successful task does not itself
activate a skill.

A skill candidate MUST pass the same trust, security, regression, compatibility,
validation, and promotion controls required for other self-improvement
candidates. Promotion creates a new versioned SkillPackage only through the
existing deterministic promotion authority and SkillRegistry path. Failed or
unproven candidates remain non-invocable.

### 28.5 Autonomy-level capability ladder

Autonomy is a capability ladder, not a model personality claim and not a mode: the levels below are *observed* evidence states that the runtime reports for a session, never options a user selects (§23.3; ADR-226). Each level is achieved only when the listed capability rows and evidence gates pass:

| Level | Runtime meaning | Required capability evidence |
|---|---|---|
| `ASSISTED` | The observed floor: only intent, authority, workspace, and validation records exist yet; the runtime is still in Autonomous-build and does not wait for the user to initiate actions | Intent, authority, workspace, and validation records |
| `SUPERVISED` | The system executes approved local work continuously while policy boundaries remain visible | Background execution, worker, trigger, and evidence records |
| `UNATTENDED_LOCAL` | The system continues routine Android work without per-step clicks under the Autonomous-build policy | Resource-aware autonomy, trusted extensions, context governance, and recovery evidence |
| `ADAPTIVE_RECOVERY` | The system diagnoses failures, changes strategy, repairs, and revalidates without blind retries | Failure fingerprints, specialist gates, reconciliation, and runtime evidence |
| `CERTIFIED_AUTONOMY` | The system satisfies the declared Android goal and delivery conditions with complete provenance | Runtime integrity, preview, validation, signing, artifact, and completion decisions |

A higher level cannot be claimed merely because a model is capable of longer responses. The capability registry, policy authority, evidence authority, and completion predicate determine the achieved level. A missing environment, credential, device, provider, or required decision lowers the observed level or produces a truthful blocker.

A self-improvement proposal may modify prompts, task decomposition, model routing, context retrieval, tool schemas, failure classifiers, worker roles, skills, provider adapters, validation rules, or runtime code. Changes to the supervisor, policy engine, sandbox, credentials, updater, database migrations, or evidence engine require the highest validation level and must not be promoted solely from a model-generated proposal.

### 28.6 Candidate evaluation and promotion

Self-improvement must happen in an isolated worktree and candidate runtime. A candidate must pass targeted tests, broad regression fixtures, provider compatibility tests, sandbox and permission tests, migration tests, recovery tests, candidate health checks, smoke tasks, and representative end-to-end task replay.

Promotion should support observe-only, candidate-only, canary, trusted auto-promotion, and manual-promotion modes. Trusted auto-promotion may be enabled for low-risk scoped changes, but stable-controller recovery, rollback artifacts, credential protections, and sandbox boundaries remain non-bypassable.

After promotion, Nirman must monitor candidate outcomes against the previous baseline and automatically roll back or disable the candidate scope when quality, stability, security, or recovery metrics degrade.

### 28.7 Runtime memory boundaries

Nirman should maintain separate task memory, project memory, and runtime-improvement memory. Memory must be generated from validated events and user-confirmed decisions rather than every model statement. The user must be able to inspect, correct, export, and delete memory. Credentials, protected files, and unclassified private content must never enter long-term improvement memory.

Within project memory, the `CorrectionMemoryStore` (technical architecture §44.3.3, §57.12) is a named partition of `ProjectMemoryStore` (§59.1) reserved exclusively for user-confirmed correction facts — cases where the user explicitly rejected an agent output and provided the correct alternative. Every `CorrectionMemoryStore` entry requires a source `FeedbackRecord.feedbackId`, an `EpisodeRecord.episodeId`, and the original agent output as mandatory provenance. Model-generated statements without durable user confirmation are ineligible for the correction partition. The `UserPreferenceLearner` (technical architecture §44.3.3) extracts and validates user preference facts (naming conventions, architectural choices, visual style) from confirmed episode decisions and correction feedback before writing them to `ProjectMemoryStore` through `MemoryWriter`.

The self-healing toolchain maintenance loop incorporates `DependencyVulnerabilityAutomerger` (technical architecture §73.18.8, §57.12). When vulnerability scanning or security advisories detect high-severity CVEs in third-party Gradle dependencies, `DependencyVulnerabilityAutomerger` derives the minimum non-breaking patch version update in `gradle/libs.versions.toml`, stages an isolated `ConstructionTransaction`, executes the test suite and headless emulator smoke gate, and promotes the patched dependency catalog only upon verified evidence.

### 28.8 End-to-end runtime acceptance criteria

The complete runtime is not considered implemented until it can accept one broad goal, extract requirements, create a durable task graph, run multiple workers, persist events, execute the validation loop, recover from worker/provider/environment failure, survive application restart, produce evidence-backed completion, and continue until the goal is complete or a genuine hard stop condition exists.

The self-improvement loop is not considered implemented until Nirman can observe episodes, detect recurring failures, produce a scoped improvement proposal, build and evaluate a candidate, run a canary, promote it through the stable controller, monitor post-promotion behavior, and automatically roll back without corrupting the active application or user projects.

### 28.9 Core Autonomous Runtime Capabilities

Nirman’s first-class autonomous behavior is defined by the following seven capabilities. These are product-level requirements and must remain visible in the master specification even though their detailed implementation is defined in the technical architecture.

| Core capability | Required behavior |
|---|---|
| **Specialized workers** | Use separate, permission-scoped workers for architecture, coding, debugging, testing, security, visual QA, performance, and release preparation. Workers must communicate through durable task contracts and return evidence-backed handoffs. |
| **Self-healing loop** | Detect failures, classify their causes, change strategy, backtrack to a known-good checkpoint, delegate diagnosis when useful, and continue validation without repeating the same failed approach. |
| **Evidence-based completion** | Never accept a model claim as proof. Require appropriate tests, builds, screenshots, health checks, security results, device results, review findings, or artifacts before marking work complete. |
| **Adaptive resource management** | Compact context, change models, reduce concurrency, retry transient failures, repair the environment, and continue long-running work without arbitrary time or token completion locks. |
| **Self-development mode** | Modify Nirman only in an isolated worktree, build and test a candidate, launch it separately, run health and smoke checks, promote it through the stable controller, and automatically roll back if validation fails. |
| **Project memory** | Remember validated decisions, architecture, conventions, previous fixes, failed strategies, task outcomes, and user preferences across sessions while excluding credentials and protected content. |
| **Environment repair** | Detect missing SDKs, broken dependencies, incompatible versions, occupied ports, unavailable emulators, and toolchain failures, then repair or install project-scoped requirements where policy allows. |

A task is not considered autonomously complete unless the relevant capabilities have either succeeded or been explicitly classified as unnecessary, unavailable, or blocked with evidence. The runtime should continue automatically through these capabilities whenever a safe next action exists.

## 29. End-to-End Android Generation Contract

The primary product promise is that one user instruction and optional screenshots launch one durable Android engineering session. The session must continue through input analysis, visual specification, technology selection, project synthesis, live preview, implementation, testing, repair, validation, packaging, and evidence-backed completion without routine human intervention.

### 29.1 Input fusion

The session combines the user’s chat instruction, screenshots, supplied assets, existing project files, emulator requirements, integrations, and delivery requirements into three authoritative inputs: an `AndroidConstructionContract` (§42.1, ADR-158), a `VisualSpecification`, and an `AndroidTechnologyPlan`. The user does not select a framework or template. The configured AI resolves the implementation from these inputs.

### 29.2 Autonomous Android session

> **Schema projection:** `AutonomousAndroidSession` is defined in `nirman-schemas.md` §1.14. Owner: BS §29.2.

The session owns the complete task independently of the chat interface. It remains resumable after the interface closes, the process restarts, or the host resumes from sleep where the operating system permits it.

### 29.3 Live preview and execution synchronization

The live Nirman-managed local Android emulator is a first-class execution surface. Every preview state must expose the project revision, checkpoint ID, emulator identity, installation state, reload state, Logcat, runtime errors, latest screenshot, visual comparison result, and the worker or task responsible for the current change.

If a candidate change breaks the application, the preview must show the last valid revision and identify the failed candidate. The execution tree and preview must share a revision identifier so the user can see exactly which work produced the running application.

Preview and validation MUST NOT fight over one emulator (ADR-225). When resource integrity (§72) admits one emulator slot, the preview panel is a viewer of the validation device: while a scenario or exploration pass is running, the preview carries a visible `DRIVEN_BY_SCENARIO` state naming the scenario, user input is queued rather than injected into the running scenario, and a golden-snapshot restore is announced in that state before it happens; the user regains the device when the run ends or on an explicit stop. When resource integrity admits a second slot, validation runs on its own device and the preview device is the user's alone. In neither case is a user interaction silently mixed into scenario evidence, and in neither case does the user wait for validation to finish before seeing the last valid revision.

### 29.4 Progress ledger and stall detection

The runtime must maintain a progress ledger recording changed files, new evidence, preview revision movement, test transitions, worker handoffs, strategy changes, and validated requirements. A stall detector must identify repeated commands, repeated patches, repeated failure fingerprints, unchanged workspaces, unchanged previews, missing evidence, unresponsive processes, and heartbeats without useful progress.

When a stall is detected, the runtime must refresh context, change strategy, change technology, delegate diagnosis, repair the environment, restore a checkpoint, or construct an isolated alternative. It must not repeat the same action indefinitely, and it must not pause: a stall is a recovery event owned by `RecoveryAuthority`, never a waiting state (ADR-226).

**The loop watches itself (ADR-226).** Worker heartbeats prove that a process is alive; they do not prove that the loop is moving. Every kernel transition of the canonical cycle machine of technical architecture §71.4 therefore stamps a `LoopHeartbeat` — task, agent instance, the coarse build spec §52.2 projection of the state entered, the `progressDelta` the transition carried, and the event sequence — and `SupervisorLifecycle` (technical architecture §57.4) scans them on the same schedule as worker staleness. A `RUNNING` task whose newest `LoopHeartbeat` is older than the stall detection window of §80.3 is a hung loop: the supervisor retires the worker lease, records the fingerprint `LOOP_HUNG` with the last state entered, and forces `RECOVER` on a fresh lease. A worker whose proposals are rejected `EVIDENCE_NOT_ACQUIRED` (§52.3) three consecutive times is retired the same way, with the three rejected proposals attached, so a worker that cannot find the frontier is replaced rather than left proposing.

> **Schema projection:** `LoopHeartbeat` is defined in `nirman-schemas.md` §1.78. Owner: BS §29.4.

**Blocked requirements never idle the goal (ADR-226).** When one requirement reaches recovery level 8 or 9 of technical architecture §28.1, its `USER_REQUIRED` or `BLOCKED` decision is recorded on that requirement and every requirement that does not depend on it continues immediately, exactly as §69.11 continues around an unanswered question. The goal reports `PARTIALLY_BLOCKED` only when no independent requirement remains, and that report names the blocked requirements, their decisions, and the automatic paths attempted; it is never presented as completion and never as a pause.

### 29.5 Swarm handoff and reconciliation

Parallel workers must receive explicit contracts, complete interface agreements, isolated workspaces, and revision/fencing bindings. Each handoff must include changed files, assumptions, dependencies, tests, evidence, unresolved issues, and recommended next actions. The handoff record is the `WorkerHandoff` block (`nirman-schemas.md` §2.113); its fields are the union of the §23.4, §29.5, TA §6.4, and TA §34.4 lists, so a handoff satisfying the block satisfies every list. The `worker.handoff.submit` payload is the `WorkerHandoff` record. The reconciliation worker integrates only validated outputs, resolves conflicts, runs integrated Android checks, updates the live preview, and creates the next checkpoint.

> **Schema projection:** `WorkerHandoff` is defined in `nirman-schemas.md` §2.113. Owner: BS §29.5.

`WorkerHandoff` is admissible only when its project revision, task-graph revision, plan revision, context integrity, lease/attempt, reservation epoch, source fingerprints, and evidence watermark still match authoritative state. Otherwise reconciliation rejects the handoff as stale and requests re-grounding/revalidation. When a worker process fails, times out, or is evicted, the supervisor executes `WorkerFailoverReconstitutionProtocol` (technical architecture §58.1), reseeding clean context from the last validated checkpoint and quarantining tainted intermediate edits before dispatching a replacement worker.

### 29.6 APK completion gates

A task is complete only when its applicable completion conditions are proven. For Android delivery, the evidence must include a successful build, an APK artifact or an AAB artifact only when the active PackagingProfile requires `APK_AND_AAB`, a checksum, artifact scanning, installation or launch evidence, main-flow results, screenshot or visual validation, required permission behavior, and no unresolved fatal runtime errors. The final artifact must link to the project revision and evidence ledger.

### 29.7 No-routine-intervention policy

Routine project-local actions continue automatically under the Autonomous-build policy of §23.7, including editing, dependency installation, terminal commands, emulator launches, builds, tests, screenshots, repair attempts, checkpoints, worker handoffs, and local artifact creation. Only protected credentials, destructive operations, external publishing, signing policy, protected paths, missing required information, hard safety violations, or unrecoverable technical blockers may interrupt the session.

### 29.8 Full Android capability acceptance

The product must validate AI-selected generation across Kotlin, Java, Android Views, Jetpack Compose, mixed native architectures, custom NDK/CMake native modules, background services, WorkManager, notifications, camera and media, location and sensors, Bluetooth and NFC, offline-first storage, API-heavy applications, authentication and permissions, tablet and multi-orientation layouts, device-integrated applications, and APK delivery. These are internal acceptance categories, not user-facing templates.

---

## 30. Android Completion Report

The final completion screen must show the application identity, selected technology plan and reasons, final emulator state, build and validation results, APK paths and checksums, recovery history, source revision, checkpoints, warnings, and unresolved issues. A model-generated statement that the work is complete is never sufficient evidence.

`CompletionReportComposer` (technical architecture §44.3.2, §57.12) assembles the final `TaskResult` (§23.9, SCHEMAS §1.11) from the `EvidenceAuthority` ledger, `EventStore` records, and `ArtifactAuthority` promotion records when `EvidenceAuthority` issues the completion decision. It reads authoritative records only — it does not produce evidence or decide completion. `OutputWalkthroughGenerator` (technical architecture §44.3.2, §57.12) produces the accompanying human-readable post-task walkthrough artifact from the `EpisodeRecord` and committed event sequence, persisted in the task directory and linked from the completion screen. Both are read-only composition modules with no authority.

---

## 31. Final System Principle

> **The user gives one Android application idea and optional screenshots once. The system works continuously in the background, dynamically chooses the Android implementation, updates the live preview, coordinates terminals and workers, heals failures, validates the result, and returns a working APK with evidence.**

The complexity belongs inside the runtime rather than inside the user’s workflow. Deterministic lifecycle, permission, sandbox, storage, evidence, recovery, promotion, rollback, and termination authorities remain in control while the configured AI proposes and executes development work within the approved policy.

---

## 32. Autonomous Runtime Capability Contract

The runtime must provide specialized workers, a self-healing loop, evidence-based completion, adaptive resource management, self-development, project memory, and environment repair as core capabilities. These capabilities are mandatory parts of the end-to-end Android session rather than optional extensions.

**Acceptance statement:** A representative Android task can be launched from one instruction and optional screenshots, continue through background implementation, update the live preview, recover from injected worker/process/provider/device failures, produce evidence for each completion condition, and return a validated APK without routine approval pauses.


## 33. Production Runtime Contract

**ContractId:** `CONTRACT.RUNTIME.AUTHORITY`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.AUTHORITY` (see §67.8)

Nirman must treat the autonomous Android build as a deterministic runtime session rather than a sequence of independent chat responses. The model proposes plans and actions; the runtime owns lifecycle, permissions, filesystem access, process execution, emulator access, persistence, evidence, recovery, promotion, rollback, and termination.

### 33.1 Canonical runtime contracts

The implementation must define versioned, validated contracts for:

| Contract | Responsibility |
|---|---|
| `AutonomousAndroidSession` | Owns the full task from one user request to validated APK output |
| `AndroidConstructionContract` | Captures features, screens, behavior, integrations, devices, permissions, and acceptance conditions (§42.1; schema in §80.5.3) |
| `VisualSpecification` | Captures screenshot-derived layouts, states, components, typography, color, spacing, and comparison rules |
| `AndroidTechnologyPlan` | Records AI-selected languages, UI systems, native modules, SDKs, libraries, device APIs, and build strategy |
| `TaskGraph` | Defines phases, dependencies, workers, inputs, outputs, checkpoints, and completion conditions |
| `WorkerContract` | Defines worker purpose, workspace, tools, permissions, inputs, outputs, and validation rules |
| `TerminalSession` | Tracks shell, working directory, environment, process tree, PTY, input policy, output, and recovery |
| `PreviewRevision` | Binds Nirman-managed local Android emulator state to a project revision and checkpoint |
| `EvidenceRecord` | Stores proof from tests, builds, screenshots, Logcat, permissions, scans, and artifacts |
| `RecoveryRecord` | Stores failure fingerprints, attempted strategies, backtracking, and outcomes |
| `ArtifactRecord` | Stores APK metadata, checksum, build profile, signing state, scans, and source revision |
| `ProviderProfile` | Stores endpoint, model ID, protocol, capabilities, privacy policy, and routing role |

All durable contracts require explicit versioning, schema validation, atomic persistence, migration, backup, and rollback. No model output may create undocumented fields or alter authority rules.

### 33.2 Authoritative lifecycle

The session lifecycle must be explicit and persisted:

```text
Created → Understanding → Planning → EnvironmentPreparing
  → ProjectSynthesizing → Implementing → Previewing
  → Testing → Recovering → Revalidating → Packaging → Completed
```

Safe terminal states are `BlockedByPolicy`, `BlockedByMissingInformation`, `ProviderUnavailable`, `EnvironmentUnrecoverable`, `Cancelled`, and `SafelyFailed`. Models, workers, skills, hooks, and UI events may propose transitions but cannot commit them directly.

This PascalCase machine is the human-readable form of the session `ProductLifecycleState` enum fixed in §5.7.2; the two are one lifecycle with one committer, related name by name:

| §33.2 session state | §5.7.2 `ProductLifecycleState` |
|---|---|
| `Created` | `CREATED` |
| `Understanding`, `Planning`, `EnvironmentPreparing` | `PLANNING` |
| `ProjectSynthesizing` | `SYNTHESIZING` |
| `Implementing` | `IMPLEMENTING` |
| `Previewing` | `PREVIEWING` |
| `Testing`, `Revalidating` | `VALIDATING` |
| `Recovering` | `RECOVERING` |
| `Packaging` | `PACKAGING` |
| `Completed` | `COMPLETED` |
| `BlockedByPolicy`, `EnvironmentUnrecoverable` | `BLOCKED` |
| `BlockedByMissingInformation`, `ProviderUnavailable` | `USER_REQUIRED` |
| `Cancelled` | `CANCELLED` |
| `SafelyFailed` | `SAFELY_FAILED` |

The session lifecycle contains the per-task execution states of §26.14 (`TaskExecutionState`): a task's `COMPLETED` or `ESCALATED` is an input to the session's next transition, never a session state itself. Two further vocabularies project onto these sets and add no states: a kernel cycle outcome (technical architecture §71.4: `COMPLETED`, `BLOCKED`, `WAITING`, `RECOVERED`, `SAFELY_FAILED`, `ESCALATED`) is the result of one reasoning cycle inside a `RUNNING` task and maps to the task states `VALIDATING`/`COMPLETED`, `WAITING_APPROVAL`/`WAITING_RESOURCE`, `RECOVERING`, `ESCALATED`, and to the session terminal `SafelyFailed`; a completion classification (§27.10: Completed, Completed with warnings, Blocked, Escalated, Cancelled, Failed, `PARTIALLY_BLOCKED`) is the user-facing report of the terminal state a task or session reached and is derived from it.

Exactly one component commits transitions in either set: `LifecycleAuthority`, which is the pure session reducer of technical architecture §45.1 (`SessionReducer`; ADR-066, ADR-159). The kernel's `AgentLoopReducer` (technical architecture §58.2) derives the next *proposed* task state from a cycle outcome and submits it as a validated event; it holds no commit right. No other reducer, authority, projection, or continuity record may commit a lifecycle transition.

### 33.3 Renewable leases and operation capabilities

Long-running work must use a renewable session lease rather than a short fixed execution token. The supervisor renews the lease only while heartbeats, progress, and authority checks remain valid. Individual sensitive operations use scoped, single-use operation capabilities bound to the session, worker, workspace, project revision, action type, and expiry.

An operation capability is required for actions such as installing a risky dependency, changing protected configuration, accessing a device capability, signing an artifact, publishing, or promoting a self-update. A model cannot mint, extend, or broaden a capability.

## 34. Android Project Ingestion and Integrity

The project-ingestion layer must understand Android source files, Gradle settings, manifests, resources, assets, fonts, localization, NDK/CMake native-module boundaries, Nirman-managed local Android emulator configuration, generated build directories, secrets, keystores, local properties, environment files, Git state, and uncommitted changes.

The layer must apply hard exclusions, canonical path normalization, project-root boundaries, scope fingerprints, content hashes, and revision checks. Before reconciliation, preview installation, packaging, or self-development promotion, it must detect external changes and revalidate the active project revision. A stale or mismatched revision must be rejected rather than silently overwritten.

### 34.1 Project Ingestion Version Compatibility

When ingesting an existing Android codebase, the project-ingestion layer evaluates the project's Android Gradle Plugin (AGP), Gradle wrapper version, Kotlin version, and JDK level against `AndroidToolchainLock` (technical architecture §49.1), producing a three-outcome compatibility classification:

1. `COMPATIBLE`: The existing project's toolchain matches the active `AndroidToolchainLock`. Admitted directly to the workspace without toolchain modification.
2. `MIGRATABLE`: The project uses older but supported toolchain versions (e.g. AGP 8.0–8.5, Gradle 8.0–8.7). Admitted under a mandatory automated migration transaction: `GradleConfigSynthesizer` (technical architecture §73.18.3) upgrades AGP, Gradle wrapper, and Kotlin version catalog definitions to modern locked versions within an isolated `ConstructionTransaction`, verified via dry-run build prior to user task execution.
3. `UNSUPPORTED`: The project uses legacy, incompatible toolchain versions (e.g. AGP < 7.0, Eclipse ADT, non-Gradle builds, unsupported Java 8/11 requirements). Ingestion halts with `USER_REQUIRED`, emitting an Action Center card that identifies the exact toolchain mismatches and required manual upgrade steps before Nirman admission.

## 35. Provider Gateway and Controlled Tool Protocol

The Model Gateway must normalize configured Chat Completions, Responses-style requests, message history, screenshot inputs, structured outputs, tool calls, tool results, streaming task events, cancellation, usage, context limits, provider errors, and model capabilities.

The user owns each endpoint, API key, base URL, and model ID. Nirman must not silently replace a configured model. Explicitly approved role profiles may route planning, coding, visual inspection, debugging, testing, and review to different providers or models.

Every tool call must have a typed name, version, schema-validated arguments, session ID, worker ID, project policy, privacy classification, requested capabilities, and evidence result. Unknown tools, unknown arguments, unapproved routing, secret access, and malformed tool results must be rejected before execution.

## 36. Execution Isolation and Sandbox Boundaries

The runtime must separate the Windows host, control-plane supervisor, worker processes, Android build processes, Nirman-managed local Android emulator processes, preview application, provider network access, project files, credentials, and signing material.

Generated code must not automatically access personal files, browser cookies, SSH keys, API keys, signing keys, unrelated projects, or arbitrary network resources. Each process receives the minimum filesystem, network, process, and device permissions required by its contract. Sandbox policy is enforced by deterministic runtime authorities and cannot be weakened by model output.

## 37. Event, Evidence, and Completion Authority

**ContractId:** `CONTRACT.RUNTIME.EVIDENCE`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.EVIDENCE` (see §67.8)

**ContractId:** `CONTRACT.RUNTIME.AUTHORITY`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.AUTHORITY
- authoritySection: §33
- extendingSection: §37
- extensionType: adds_clauses
- extendedClauses: CLAUSE.EVIDENCE.CLAIM_SEPARATION, CLAUSE.EVIDENCE.FRESHNESS
- nonOverriddenClauses: CLAUSE.AUTHORITY.MODEL_PROPOSES, CLAUSE.AUTHORITY.NO_SELF_ELEVATION

**ContractId:** `CONTRACT.RUNTIME.PLATFORM_CAPABILITY`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.PLATFORM_CAPABILITY
- authoritySection: §79
- extendingSection: §37
- extensionType: adds_component
- extendedClauses: none
- nonOverriddenClauses: CLAUSE.PLATFORM.HOST_TARGET_SEPARATION, CLAUSE.PLATFORM.NO_RUNTIME_INFERENCE, CLAUSE.PLATFORM.DETERMINISTIC_CLASSIFICATION, CLAUSE.PLATFORM.EVIDENCE_ENV_BINDING, CLAUSE.PLATFORM.VALIDATION_ENV_RESERVATION, CLAUSE.PLATFORM.NO_SUBSTITUTE_TARGET

Nirman must distinguish among model claims, runtime events, and evidence records. A model statement such as “the login screen is complete” is not completion evidence. Completion requires applicable proof from builds, installation, automated flows, screenshots, visual comparison, Logcat, permissions, security scans, performance checks, and APK metadata.

The final report must identify what passed, what failed, what was repaired, what could not be tested, the source revision, the active checkpoint, the artifact checksum, and any unresolved warnings. No model claim may mark a requirement complete without a corresponding evidence record.

## 38. Privacy-Scoped Memory, Replay, and Recovery History

**ContractId:** `CONTRACT.RUNTIME.MEMORY`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.MEMORY` (see §67.8)

Memory must be divided into session memory, project memory, runtime-improvement memory, and credential storage. Every memory entry must include source, confidence, project scope, timestamp, revision, retention policy, and deletion support. Credentials, signing keys, raw secrets, and unclassified private content must never enter semantic memory.

Users must be able to reopen a completed or failed session, inspect the task and worker timeline, compare preview revisions, rerun validation, fork a failed task into a new strategy, replay a task with an approved provider, restore a checkpoint, download APK evidence, and inspect why the technology resolver selected a particular implementation.

## 39. Production Windows Host Requirements

The desktop host must use backend-only file access, explicit capability permissions, atomic state writes, file locking, versioned migrations, crash recovery, offline startup, prerequisite validation, signed per-user installers, upgrade rollback, state preservation, memory-leak testing, large-project virtualization, local editor assets, and privacy-filtered local logs.

Provider unavailability must not prevent the host from opening projects, history, checkpoints, and settings. Execution must be disabled or marked unavailable until an approved provider is ready.

## 40. User-Facing Productivity Features

The core workspace must provide one-click goal launch, live task tree beside the Android preview, pause/resume/cancel/fork/retry-from-checkpoint, a technology rationale panel, a changed-files timeline, emulator-profile testing, visual comparison, build-health status, an APK artifact center, recovery explanations, an editable project-memory view, task replay, a privacy/network context panel, and an environment-repair center.

These features expose the runtime’s state without forcing the user to understand internal worker orchestration. The user gives the goal; Nirman manages the complexity.

## 41. Production Readiness Principle

> **Nirman must be autonomous in execution and recovery, but deterministic in authority.**

The application may continue automatically through routine project-local work, but no model, worker, skill, hook, or external tool may grant permission, bypass the sandbox, delete recovery state, mark work complete without evidence, promote an unvalidated candidate, or suppress a hard safety termination.


---

## 42. Integrated Android Construction and Runtime Contracts

This section incorporates the strongest reusable construction and runtime principles identified in the Sync-AI reference set. It does not change Nirman’s product scope: Nirman remains a Windows-first desktop host that generates Android applications only. No user-facing framework catalog is exposed, and the AI remains responsible for selecting and composing the Android implementation.

### 42.1 AndroidConstructionContract

Every autonomous build session MUST produce a versioned AndroidConstructionContract before implementation begins. The contract is the canonical handoff between user intent, planning, workers, preview, validation, and artifact production.

| Contract area | Required contents |
|---|---|
| Application identity | Display name, package ID, namespace, version, description, branding intent, privacy classification |
| Intent model | Original request, screenshot references, explicit constraints, assumptions, unresolved ambiguities, and requirement-source provenance |
| Feature model | User stories, feature IDs, dependencies, mandatory/optional status, acceptance tests, affected screens |
| Requirement model | Canonical `ConstructionRequirement` records admitted and stored by `ConstraintRegistry`, with stable requirement IDs, source-feature lineage, explicit/inferred origin, derivation lineage, requirement revisions, applicable contract revisions, supersession, mandatory classification, admission provenance, and acceptance criteria |
| UI model | Screens, components, navigation, visual states, interactions, accessibility semantics, localization, theme behavior |
| Data model | Entities, relationships, persistence choice, migrations, caching, synchronization, offline and corruption recovery behavior |
| Integration model | APIs, authentication, notifications, storage, camera, media, sensors, maps, biometrics, payments, and native services |
| Technology plan | Selected languages, UI systems, libraries, native modules, build systems, runtime versions, and rationale |
| Android requirements | Minimum/target/compile SDK, ABI, permissions, manifest entries, background behavior, API-level constraints |
| Device matrix | Nirman-managed local Android emulator profiles, API levels, orientations, densities, tablet/phone coverage |
| Validation model | Unit, integration, UI, visual, accessibility, performance, security, runtime, and release checks |
| Artifact model | APK variants, signing policy, version code, checksums, evidence requirements, export destinations |

> **Schema projection:** `ConstructionRequirement` is defined in `nirman-schemas.md` §1.81. Owner: BS §42.1.

> **Schema projection:** `LockedDecision` is defined in `nirman-schemas.md` §1.82. Owner: BS §42.1.

`ConstraintRegistry` remains the sole canonical authority and durable registry for settled construction requirements and locked decisions. The `AndroidConstructionContract.requirementIds` collection references the canonical `ConstructionRequirement.requirementId` values applicable to that contract revision; the contract does not create a second requirement authority or store a competing copy.

`ConstructionRequirement.sourceFeatureIds` owns the feature-to-requirement relation. It supports one feature producing multiple requirements and a shared requirement serving multiple features. `originKind` distinguishes explicit from inferred requirements; `parentRequirementIds` and `derivationKinds` preserve inferred-companion, split, and merge provenance independently of supersession. Only requirements admitted by `ConstraintRegistry` are canonical. `ImplicitRequirementMiner` and model workers produce proposals only. A requirement retains its `requirementId` when its wording, acceptance criteria, source lineage, or applicability changes; `ConstraintRegistry` increments `requirementRevision` and atomically records the revised value and affected `AndroidConstructionContract.revision` bindings. A semantic replacement that must coexist for historical traceability receives a new `requirementId` and links through `supersedes`/`supersededBy`. Removal sets the prior record to `SUPERSEDED` or `INVALIDATED`; canonical history is never rewritten in place.

`ConstraintRegistry` is also the sole admission and persistence authority for canonical `LockedDecision` records. A decision retains `decisionId` while wording, rationale, source lineage, or scope is revised; each accepted change increments `decisionRevision`. A semantic replacement that must coexist historically receives a new identity linked by `supersedes`/`supersededBy`. `MemoryRecord.class = DECISION` is retrieval-oriented semantic memory and cannot admit, unlock, supersede, or replace a `LockedDecision`.

Before a construction contract is admitted, every mandatory `FeatureModel` MUST map to at least one `ACTIVE` canonical requirement listed in `requirementIds`, and every listed requirement MUST be bound to the same project and contract and include the construction contract revision in `applicableContractRevisions`. A mandatory feature with no current canonical requirement is a construction-contract defect. Completion remains requirement-centric: feature coverage resolves through `ConstructionRequirement` to `RequirementToImplementationGraph`, scenarios, current evidence, `ProofSynthesis`, and `CompletionDecision`.

A feature without an explicit optional marking is mandatory. A mandatory requirement with observable behavior is critical by default; downgrade from critical requires explicit recorded rationale, and model output MUST NOT silently downgrade or omit this classification.

The contract MUST use explicit schema versions, reject unknown fields where strict validation is required, record source references for inferred fields, and distinguish user-provided facts from model inferences. A worker MUST NOT invent a contract field absent from the canonical schema.

Pre-construction requirement elicitation, companion requirement expansion, and contract formalization are supported by `AndroidProductIntelligenceService` (TA §73.15). Explicit feature declarations are expanded with mandatory companion requirements via `ImplicitRequirementMiner` (TA §73.15.1), semantic and architectural contradictions are detected before code generation by `RequirementConflictDetector` (TA §73.15.2), observable post-conditions are verified by `RequirementTestabilityScorer` (TA §73.15.3), target user touch and accessibility profiles are derived by `PersonaInferenceEngine` (TA §73.15.4), idiomatic Room entities and lifecycle workflows are informed by `AndroidDomainKnowledgeCatalog` (TA §73.15.5), and Google Play policies and regional regulations are audited by `RegulatoryComplianceAnalyzer` (TA §73.15.6). Multi-pass deterministic build output and byte-for-byte reproducibility across clean builds are verified by `BuildReproducibilityChecker` (TA §83.4) under `ArtifactAuthority`.

### 42.2 ConstructionTransaction

Every mutation, dependency change, toolchain repair, preview promotion, signing operation, and artifact promotion MUST be represented by a ConstructionTransaction.

The transaction lifecycle is:

```text
PROPOSED → SCOPED → SNAPSHOTTED → VALIDATED → APPLIED
        → INDEXED → TESTED → PREVIEWED → COMMITTED
```

Any failed stage transitions to REJECTED, ROLLED_BACK, WAITING, RETRYABLE_FAILURE, or SAFE_FAILURE. A model response is never a commit. The runtime authority owns transaction acceptance, rollback, and promotion. Pre-commit validation enforces syntactic delimiter balance (`TruncatedFileDetector`, TA §47.4) and the absence of unexpanded placeholder residue (`PlaceholderResidueDetector`, TA §47.4).

### 42.3 Pure Reducer and Replayable State

The autonomous session state MUST be reconstructed by a deterministic reducer:

```text
previous durable state + validated runtime event = next durable state
```

The reducer MUST be side-effect free. Filesystem writes, process launch, provider calls, emulator commands, and artifact operations belong to command handlers that emit validated events. This enables crash recovery, deterministic replay, impossible-transition detection, and property-based testing.

The reducer MUST reject events for unknown sessions or tasks, stale project revisions, completion events without required evidence, promotion events without artifact checksums, worker events from expired leases, preview events for unrelated revisions, and transitions that bypass checkpoint, policy, or validation gates.

### 42.4 Recovery Governance

Nirman MUST provide autonomous recovery without uncontrolled mutation loops. Availability waits such as provider outage, emulator offline, device unavailable, or temporary locks may renew under an active session lease. Code, dependency, manifest, resource, and architecture changes use bounded attempts per strategy, checkpoint restoration, strategy changes, and escalation.

| Tier | Failure class | Typical examples |
|---|---|---|
| T1 | Environment/configuration | Missing JDK, SDK, Gradle wrapper, corrupted cache, invalid path |
| T2 | Dependency/toolchain | AGP/Kotlin/Compose mismatch, package conflict, NDK mismatch |
| T3 | Source/build | Kotlin, Java, XML, Gradle, TypeScript, native-module, or resource error |
| T4 | Runtime/integration | Crash, navigation failure, permission denial, API integration failure |
| T5 | Visual/behavioral | Screenshot mismatch, layout overflow, accessibility, orientation, or interaction failure |
| T6 | Structural | Invalid technology plan, missing capability, incompatible architecture, or broken contract |

A worker makes one repair proposal per attempt. The supervisor owns retry count, checkpoint restoration, memory reset, strategy changes, concurrency reduction, and safe terminal-state selection.

Autonomous error intelligence and proven repair selection are coordinated by `AndroidRepairIntelligenceService` (TA §51.4), which queries `AndroidRepairRegistry` (TA §51.1) and `EpisodicRepairPatternCatalog` (TA §47.4) for pre-verified AST fixes matching failure fingerprints before model deliberation. Cyclic patch regressions across checkpoints are detected and halted by `RepairOscillationDetector` (TA §58.1.1), which forces immediate escalation on the canonical recovery ladder (TA §28).

> Integrated principle: the model proposes the construction strategy; deterministic Nirman authorities validate, apply, observe, repair, roll back, and promote only evidence-backed Android artifacts.

## 43. Android Code Intelligence and Mutation Contract

### 43.1 Language-Neutral Android Code Intelligence

Nirman MUST use a language-neutral Android code-intelligence layer with adapters for Kotlin, Java, XML, Android manifests, Gradle Kotlin DSL, Gradle Groovy, C/C++ native modules, JSON, YAML, TOML, SQL, and lockfiles.

The graph MUST track files, modules, symbols, references, Gradle dependencies, manifest permissions, resource references, navigation routes, native-module boundaries, test-to-source relationships, API-level compatibility, and generated artifacts. Lightweight indexing may support discovery and browsing; full structural indexing — parser-derived symbols, references, imports, and typed dependency edges, never an embedding index — is required before high-impact mutation, reconciliation, packaging, signing, or promotion (ADR-264). Repository retrieval is served by that deterministic structural index — `ProjectIndex` (technical architecture §47.6; ADR-265) — and the Repository Semantic Graph; no embedding model, vector store, or precomputed embedding of repository source participates in repository intelligence, and no second repository index is permitted. Because a deterministic index can be incomplete or stale (ADR-011), the runtime MUST refresh it after edits, and a worker MUST be able to request the full source of any file when index-backed discovery is insufficient.

The typed query interface over this code-intelligence graph — symbol lookup, cross-reference expansion, fingerprint retrieval, impact-scope expansion, repair-pattern lookup, and analysis scheduling — is exposed to the agent kernel and registered IPC command handlers by `AndroidCodeIntelligenceService` (TA §47.5.1). `AndroidCodeIntelligenceService` is a read-only facade; it creates no second authority and routes all mutation proposals through the `MutationBroker` governed by §43.2. Pre-transaction architectural what-if analysis is provided by `AndroidArchitectureReasoningService` (TA §47.5.2), which traverses the `AndroidSymbolGraph` and `ImpactGraph` to compute a hypothetical impact surface before any `ConstructionTransaction` opens. On-demand code generation patterns, placeholder detection, syntactic truncation validation, and mock double leakage prevention are coordinated by `AndroidGenerationIntelligenceService` (TA §47.5.3). Staged mutations are scanned for unexpanded `TODO`, `FIXME`, and `Lorem ipsum` residue by `PlaceholderResidueDetector` (TA §47.4), premature stream cut-offs and delimiter imbalances are caught by `TruncatedFileDetector` (TA §47.4), and unauthorized mock doubles in production source sets are blocked by `MockResidualDetector` (TA §47.4) prior to transaction commit. Data layer schema validation, Room migration verification, query performance inspection, and offline-first synchronization planning are coordinated by `AndroidDataIntelligenceService` (TA §47.5.4). Staged Room database mutations are verified for migration safety and schema diff integrity by `RoomSchemaMigrationAnalyzer` (TA §47.4), Room DAO queries are inspected for N+1 patterns and SQL injection safety by `QueryPerformanceAnalyzer` (TA §47.4), and offline-first repositories and WorkManager outbox retry queues are validated by `OfflineSyncProtocolPlanner` (TA §47.4). API contract drift detection, third-party vendor integration verification, and mobile authentication security hardening are coordinated by `AndroidIntegrationIntelligenceService` (TA §74.7.1). Staged API models and client interfaces are audited for breaking changes and contract drift by `ApiContractDriftDetector` (TA §74.7.2), third-party SDK wrappers and webhook HMAC signatures are verified by `ThirdPartyIntegrationAnalyzer` (TA §74.7.3), and mobile OAuth PKCE, token refresh mutexes, and Keystore encryption are enforced by `AuthFlowSecurityHardener` (TA §74.7.4). Design token adherence, visual layout hierarchy, mobile accessibility compliance, string externalization, and dark pattern prevention are coordinated by `AndroidDesignIntelligenceService` (TA §73.16.1). Rendered frames and Compose layout trees are evaluated for contrast floors, layout overflows, and density bucket coverage by `VisualHierarchyAnalyzer` (TA §73.16.2), Android accessibility touch targets, TalkBack semantics, and focus order are audited by `AndroidAccessibilityAuditor` (TA §73.16.3), hardcoded UI strings, RTL layout mirroring, and localized plurals are validated by `StringExternalizationEngine` (TA §73.16.4), and deceptive UI hierarchies and pre-checked consent boxes are flagged by `DarkPatternDetector` (TA §73.16.5). Personal data privacy protection, PII field classification, data minimization compliance, privacy documentation, and open-source license attribution are coordinated by `AndroidPrivacyIntelligenceService` (TA §70.7.1). Sensitive data fields across Room entities, Compose inputs, and DTOs are classified by `PiiFieldClassifier` (TA §70.7.2), personal data collection is audited against functional necessity to prevent over-collection by `DataMinimizationChecker` (TA §70.7.3), legally grounded privacy policies and Google Play Data Safety forms are synthesized by `PrivacyPolicyGenerator` (TA §70.7.4), and third-party library licenses from verified SBOM records are composed into in-app notices by `OpenSourceNoticeComposer` (TA §70.7.5). Generated application observability scaffolding, in-app crash reporting, performance metrics, system tracing, debug diagnostics screens, and analytics event schemas are coordinated by `AndroidAppObservabilityService` (TA §73.17.1). Structured Logcat wrappers and R8 log-stripping rules are synthesized by `StructuredLoggingScaffolder` (TA §73.17.2), client-side uncaught exception hooks and local crash persistence are integrated by `CrashReportingScaffolder` (TA §73.17.3), AndroidX JankStats and startup latency markers are instrumented by `AppMetricsScaffolder` (TA §73.17.4), Perfetto trace sections are scaffolded by `TracingInstrumentationScaffolder` (TA §73.17.5), debug-variant health dashboards and diagnostic ZIP exporters are synthesized by `InAppDiagnosticsScaffolder` (TA §73.17.6), type-safe analytics event taxonomies are generated by `AnalyticsSchemaGenerator` (TA §73.17.7), and local feature adoption tracking is scaffolded by `FeatureUsageTracker` (TA §73.17.8). Android OS platform-specific generation, manifest permissions, Gradle configuration, shrinker rules, system notifications, deep links, and target SDK compliance are coordinated by `AndroidPlatformTargetService` (TA §73.18.1). Manifest `<uses-permission>` tags and runtime permission flows are derived by `ManifestPermissionDeriver` (TA §73.18.2), Kotlin DSL build scripts and version catalogs are reconciled by `GradleConfigSynthesizer` (TA §73.18.3), ProGuard/R8 consumer rules are synthesized by `ShrinkerRuleGenerator` (TA §73.18.4), Android 8.0+ notification channels and Android 13+ permission flows are created by `NotificationChannelSetup` (TA §73.18.5), manifest intent-filters and Navigation Compose deep links are generated by `DeepLinkIntentFilterGenerator` (TA §73.18.6), and Google Play target SDK submission deadlines are tracked by `TargetApiDeadlineTracker` (TA §73.18.7).

### Intelligence result boundary

Android intelligence components are analytical producers, never authorities. Their outputs MUST be typed, project/revision-bound, freshness-bound, and evidence-referenced. Only an existing canonical authority may interpret an intelligence result as a validation or promotion input. An analyzer/service cannot independently approve, deny, block, mutate, promote, or complete work. When no canonical result schema exists, the implementation MUST extend the owning finding/observation/evidence schema rather than create an opaque intelligence-specific authority or completion record (ADR-228).

### 43.2 Structured Mutation Broker

Model output MUST pass through the mutation broker. Direct model writes to project files are forbidden. The broker validates project scope, path normalization, base revision, file ownership, schema, syntax, mutation safety constraints, dependency policy, and evidence requirements. Mutation safety constraints are structural limits on a single transaction — declared change surface, owned paths, base revision, format validity, and whole-file fallback restrictions — enforced for integrity; they are not usage budgets and never count tokens, requests, cost, or time (§72).

| File category | Preferred transformation |
|---|---|
| Kotlin/Java | PSI, AST, symbol-aware patch, or validated structured generation |
| XML/manifest/resources | Schema-aware XML transformation |
| Gradle Kotlin DSL/Groovy | Parser-aware or block-aware transformation followed by syntax validation |
| C/C++ native module | Clang/parser-aware transformation where available |
| JSON/YAML/TOML | Schema-validated serialization |
| Unknown/generated/vendor file | Isolated whole-file replacement followed by syntax, build, and integrity validation |

The broker MUST reject blind search-and-replace mutations for high-risk source files. Whole-file generation is allowed only inside an isolated transaction and only when the resulting file passes syntax, graph, build, test, and content-integrity gates.

Every model-proposed mutation is a `StructuredPatch` bound to the `ContextPackage` it was proposed against:

> **Schema projection:** `StructuredPatch` is defined in `nirman-schemas.md` §1.15. Owner: BS §43.2.

`anchorHashes` are the hashes of the `EXACT` regions the proposal edits, as they appeared in the originating package; `premises` are the symbol identities and signature hashes the proposal relies on, as they appeared at `STRUCTURAL` or `EXACT` fidelity. Before syntax validation and before any `ConstructionTransaction` opens, the broker compares `baseRevision`, `anchorHashes`, and `premises` against the originating package and the current project revision. Any mismatch is rejected with the typed outcome `PREMISE_MISMATCH`, is recorded as a recall failure for the provider model's `AttentionReliabilityProfile` (§53.11), and is never repaired by silently re-anchoring the patch. A patch that names no anchors for an `EXACT` edit is rejected as malformed.

**Symbol identity and the signature hash (ADR-266).** A *symbol identity* is the tuple `(symbolId, declarationKind, qualifiedName)` minted by the language adapter when it parses the declaring file, where `symbolId` is stable for the same declaration across revisions of the same project and is never reused for a different declaration. A *signature hash* is a deterministic content hash over the symbol's **canonical declaration signature** — its declaration kind, qualified name, visibility, parameter types and names, return type, type parameters, and declared annotations — and deliberately **not** over its body, its formatting, its comments, or its byte offset. Two revisions therefore share a `signatureHash` for a symbol whose declaration is unchanged even when the body is rewritten, and differ when any element of the declaration changes. `premises` is a list of `(symbolId, declarationKind, qualifiedName, signatureHash, observedFidelity)` entries, each recorded as observed at `STRUCTURAL` or `EXACT` fidelity in the originating package.

Before syntax validation and before any `ConstructionTransaction` opens, the broker resolves every premise against the current project revision and rejects the patch with `PREMISE_MISMATCH` when any of the following holds: the `symbolId` does not resolve at the current revision; the resolved symbol's `declarationKind` or `qualifiedName` differs; or the resolved symbol's `signatureHash` differs from the recorded one. The comparison is exact and set-based — a premise with no matching declaration is a mismatch, never a warning. A body-only change does not produce `PREMISE_MISMATCH`, because the signature hash deliberately excludes the body; a declaration change does, even when the body is untouched. Because the signature hash is a function of the declaration alone, the same patch evaluated against the same revision always yields the same outcome.

Prior to transaction staging, `MutationBroker` validates that no patch targets lines guarded by `RegenerationSafeZoneMarker` boundaries (`// nirman:protected-start` ... `// nirman:protected-end` or `@NirmanProtected`); mutations touching protected zones are rejected with `PROTECTED_ZONE_VIOLATION`. Where manual workspace modifications diverge from base revisions during active generation, `MutationBroker` invokes `ThreeWayAstMergeEngine` (technical architecture §47.4) to reconcile non-overlapping AST subtrees or escalate unresolvable structural conflicts to the user.

### 43.3 Project Impact Graph

Before a refinement, Nirman MUST calculate affected files, modules, resources, tests, permissions, preview surfaces, and artifact outputs. The impact graph MUST support incremental indexing, affected-test selection, dependency conflict analysis, navigation and resource reachability, manifest/API usage correlation, long-horizon map sharding, checkpoint-aware invalidation, and reconciliation conflict detection.

---

## 44. Preview, Branding, and Data-Layer Requirements

### 44.1 Preview Fallback Matrix

The live preview coordinator MUST select a preview mode appropriate to the selected Android technology and current revision.

The canonical `previewMode` vocabulary is the eight-value `PreviewRevision.previewMode` enumeration of SCHEMAS §1.35, restated by the resolver in TA §73.11. This table is the crosswalk between that enumeration and the prose names used elsewhere in the specification; a prose name is not a separate mode.

| Canonical `previewMode` | Prose name | Use case | Required evidence |
|---|---|---|---|
| `COMPOSE_RELOAD` | Compose reload | Compose-compatible UI change | Reload event, state continuity, screenshot |
| `INCREMENTAL_APK_INSTALL` | Incremental emulator install | Native changes that compile successfully | Install result, process health, screenshot |
| `FULL_APK_REINSTALL` | Full APK reinstall | Manifest, resource, dependency, native, or major build change | APK hash, install, launch, screenshot |
| `CONSERVATIVE_FULL_REINSTALL` | Conservative full reinstall | A full reinstall selected because the impact information was insufficient to prove a faster safe path, not because a faster path was proven unsafe (TA §73.11) | APK hash, install, launch, screenshot |
| `HEADLESS_SMOKE` | Headless smoke test | Preview device unavailable | Test output, runtime logs, health result |
| `DIAGNOSTIC_SOURCE_ONLY` | Diagnostic/source preview | Build unavailable during recovery | Diagnostics only; cannot satisfy completion |
| `USER_REQUIRED` | User input required | The requirement, permission, or external fact the preview needs is genuinely missing (BS §27.10) | The recorded requirement-level decision; no preview is produced |
| `BLOCKED` | Blocked | A dependency, environment capability, or permission is missing at the current recovery level (BS §27.10) | The recorded requirement-level decision; no preview is produced |

The Nirman-managed local Android emulator is the canonical preview **runtime** (TA §10.7), not a preview mode: every mode that executes a build or interaction runs on it, and it is not an alternative to any row above.

Every preview is bound to PreviewRevision, project revision, emulator identity, build variant, and technology plan. A stale preview MUST be visibly labeled and MUST NOT satisfy final completion gates.

### 44.2 Android BrandManifest

Nirman may infer branding from the application contract, screenshots, domain semantics, and user preferences, but it MUST not use Windows-specific visual assumptions. `BrandManifest` and its versioned `AssetManifest` entries jointly cover display name, semantic description, light/dark colors, typography, spacing, adaptive icon assets, splash assets, notification icons, empty states, density variants, accessibility contrast, provenance, prompt hash, provider/model ID, and output hashes.

AI image seeds are recorded as inputs, but exact reproducibility MUST be verified from output hashes rather than assumed. Content-addressed caching and explicit regeneration records are required.

### 44.3 Android Data-Layer Resolver

Nirman MUST choose a data strategy from the application contract rather than enforcing one fixed database technology. Valid choices include Room with SQLite, direct SQLite, DataStore, encrypted local storage, a justified alternative local store, network cache/synchronization, or a composed strategy.

The resolver MUST produce migration rules, corruption recovery rules, seed-data policy, offline behavior, encryption requirements, test fixtures, and an evidence plan. The selected data strategy becomes part of the technology plan and cannot be changed by a worker without a versioned plan update and reconciliation.

### 44.4 Default visual system

When the user states no brand direction, color, or aesthetic preference, generation starts from a defined baseline rather than an arbitrary one. These are defaults, not contract: any explicit user preference overrides them, and conformance to them is never a certification criterion.

| Dimension | Default |
|---|---|
| Design system | Material 3 baseline, with dynamic color where the target supports it |
| Spacing | 8dp grid for all margins, padding, and component sizing; 4dp permitted only for dense inline elements |
| Typography | Material 3 type scale; system default font family |
| Elevation | Applied only to express hierarchy or interactive affordance, never decoratively |
| Contrast | WCAG AA minimum, 4.5:1 for body text and 3:1 for large text and meaningful non-text elements |
| Component styling | Material 3 default component states before any customization |

Contrast is the only row that is more than a preference: a generated screen that fails the AA minimum is a defect, because it is unreadable for a real population of users rather than merely unattractive.

The resolved values MUST be recorded in `BrandManifest` (§44.2) so that a generated appearance is reproducible and auditable, whether it came from a user preference or from these defaults.

### 44.5 Default application states and motion

A user instruction describes what an application does when it works. It almost never describes what the application shows when it is empty, loading, failing, or launched for the first time. These states are the majority of a real user's experience, so they have defined defaults rather than being left to per-generation improvisation.

These are defaults, not contract: an explicit user preference overrides any row, and conformance is never a certification criterion.

| State | Default |
|---|---|
| Empty collection | Muted illustrative icon, one line naming what belongs here, and the primary creation action. A bare "No items" string is insufficient |
| Loading, known content shape | Skeleton placeholders matching the eventual layout |
| Loading, unknown shape or duration | Indeterminate progress indicator |
| Loading under approximately 300 ms | No indicator at all; a control that flashes and disappears reads as a defect |
| Transient operation failure | Snackbar carrying a retry action |
| Field or input validation failure | Inline message beneath the offending field, with the field marked |
| Blocking or destructive failure | Dialog requiring acknowledgement |
| First launch, no data | Empty shell with its empty state; no seeded example data |
| Irreversible action | Confirmation, plus undo where the operation permits it |

Two rows carry reasoning that must not be lost if the table is ever revised.

First launch MUST NOT seed fabricated example data. Example rows the user must identify and delete are a poor first impression, and they place content in the application's own data store that the user never created. Where a data strategy defines a seed-data policy under §44.3, that policy governs; the default in the absence of one is an empty store. A generated screenshot or preview showing seeded rows MUST identify them as seeded, because an observation that displays fabricated data as user data misrepresents application state.

A user-facing failure message states what failed and what the user can do next. An exception type, stack frame, error code, or raw provider string is not a user-facing message. Diagnostic detail remains available in the evidence record, not in the application's own UI.

Motion defaults, when the instruction says nothing about motion:

| Motion | Default |
|---|---|
| Touch and state feedback (ripple, pressed, focused, disabled) | Always present; absence reads as an unresponsive application |
| Standard navigation transitions | Platform defaults |
| List insertion, removal, and reorder | Animated, so the change is legible |
| Haptic feedback | Destructive or irreversible confirmations only |
| Parallax, hero transitions, spring physics, custom easing, decorative loops | Never added unless requested |

The distinguishing test is whether the motion communicates causality or continuity — what caused this, and where did it come from. Motion that only draws attention to itself is decoration and is not added by default. Motion beyond these defaults falls under §5.4's inference ceiling: timing and feel are not reliably inferable from prose, and a request for elaborate motion warrants a clarifying question under §69.11 rather than an invented interpretation.

Dark theme, orientation change, and larger screens are not optional polish and are not deferred to a later revision:

| Dimension | Default |
|---|---|
| Dark theme | Always generated, through Material 3 color roles. Hardcoded color literals in layouts or composables are the defect that breaks dark theme, not the theme itself |
| Orientation change | Both orientations supported. State survives configuration change through retained state holders and saved instance state |
| Larger screens | Layout adapts at the standard width breakpoints. Full-width single-column form fields and hardcoded single-pane assumptions are the common failure |

Locking an application to portrait, or omitting a dark theme, to avoid handling configuration change is prohibited. It converts a generation defect into a permanent product limitation, and it does so invisibly to the user who never asked for either restriction.

The dominant failure on orientation change is loss of state, not layout distortion. §56's configuration-change scenario class is the evidence path for this behavior; this subsection states the generation default, and does not add, alter, or duplicate any test.

---

## 45. Autonomous UX, Decision Trace, and Resource Governance

### 45.1 Progressive Disclosure

Nirman MUST hide unnecessary implementation complexity by default without hiding truth. The UI provides three levels:

| Mode | Visible information |
|---|---|
| Calm | Current phase, meaningful progress, live preview, latest update, working/waiting state |
| Inspect | Task graph, workers, terminal summaries, changed files, checkpoints, devices, recovery, evidence |
| Developer | Structured diagnostics, provider/model provenance, decision trace, command details, environment snapshot, replay controls |

Raw secrets, private keys, and unfiltered prompts are never displayed. Blocked, waiting, recovering, and safely-failed states MUST be explicit.

### 45.2 DecisionTrace

For each material autonomous decision, Nirman records a concise DecisionTrace containing decision ID, session/task/worker IDs, input references, constraints, candidate actions, selected action, deterministic procedure identity (`decisionProcedureId` and `decisionProcedureVersion`), evaluation criteria record (`orderedCriteriaApplied` and `firstDiscriminatingCriterion`), deterministic policy checks, provider/model provenance, confidence, outcome event, and evidence IDs. Hidden chain-of-thought is not stored or exposed.


### 45.3 ResourceGovernor

`ResourceGovernor` is the process-topology name of the `ResourceIntegrityAuthority` defined by §72 (TA §59, §77); the two names denote one service and one authority, and no second resource authority exists. The resource governor monitors CPU, memory, disk, checkpoint storage, emulator memory, Gradle memory, worker concurrency, provider concurrency, context size, log volume, build duration, and device slots.

Under pressure it may compact context, reduce concurrency, prune safe caches, stop redundant workers, run affected tests, defer nonessential visual checks, or switch to an approved lighter provider profile. It MUST NOT silently weaken sandboxing, permissions, evidence, signing, or artifact gates.

### 45.4 EnvironmentSnapshot

Every substantial build, recovery cycle, and final artifact MUST include an environment snapshot recording operating-system host metadata, toolchain versions and hashes, relevant environment variables, emulator identity/API level, provider profile and model metadata without secrets, workspace revision, lockfile hashes, and build flags.

---

## 46. Non-Goals Preserved by This Integration

The following remain explicitly outside Nirman’s generated-target scope: Windows application generation; web application generation; WinUI, WPF, WinForms, Win32, WinRT, MSBuild, MSIX, MSI, or Windows-manifest target generation; Roslyn, XAML, or EF Core as mandatory implementation technologies; a user-facing framework or template catalog; direct model writes to files; unrestricted model shell authority; unauthenticated local provider access; uncontrolled infinite mutation retries; and completion based solely on model claims.

Internal bootstrap scaffolding is permitted only when required to create a valid Android project; it is not a user-facing template limitation and does not constrain the AI’s technology selection.

Also explicitly outside Nirman's scope: submission to app stores or external distribution services; monitoring, telemetry, or crash/ANR collection from a published or installed application; ingestion of field or usage data of any kind; and generation or auto-application of spec or code changes based on such data. Nirman's product boundary is the certified local build artifact, not the application's post-publish lifecycle (ADR-020, ADR-224).

### 46.1 Product Acceptance Additions

The integration is complete only when a complete AndroidConstructionContract can be created, versioned, validated, and replayed; every mutation is represented by a ConstructionTransaction with a checkpoint and project revision; the session can be reconstructed after forced process termination; a clean-machine build uses only the locked Android toolchain; provider bridge failures are handled without corrupting the session; multi-language changes pass the structured mutation broker; parallel workers reconcile through a serialized commit barrier; Android permission and requirement drift is detected before artifact promotion; preview is revision-bound; resource pressure changes scheduling without weakening safety; and a completed APK contains checksums, environment snapshot, validation evidence, source revision, and artifact provenance.


---

## 47. Integrated Android Workflow and Quality Intelligence

**ContractId:** `CONTRACT.RUNTIME.EVIDENCE`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.EVIDENCE
- authoritySection: §37
- extendingSection: §47
- extensionType: adds_verification
- extendedClauses: none
- nonOverriddenClauses: CLAUSE.EVIDENCE.CLAIM_SEPARATION, CLAUSE.EVIDENCE.FRESHNESS

**ContractId:** `CONTRACT.RUNTIME.VERIFICATION`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.VERIFICATION
- authoritySection: §57
- extendingSection: §47
- extensionType: adds_verification
- extendedClauses: none
- nonOverriddenClauses: CLAUSE.VERIFY.IN_LOOP, CLAUSE.VERIFY.ASSERTION_ORDER, CLAUSE.VERIFY.NON_VACUITY

### 47.1 IntegratedAndroidWorkflowCoordinator

Nirman MUST provide one canonical coordinator for the complete Android construction lifecycle (`IntegratedAndroidWorkflowCoordinator`; the `WorkflowCoordinator` of TA §53.1 and the `AndroidWorkflowCoordinator` of the §51.2 and TA §57.2 process topology are the same service). This is a runtime service, not a single oversized prompt. It connects user input, screenshots, contract generation, feasibility analysis, technology selection, worker allocation, transactional mutation, build, preview, testing, self-critique, repair, packaging, and evidence-backed promotion.

```text
User request and screenshots
        ↓
Prompt normalization
        ↓
AndroidConstructionContract
        ↓
Preflight risk and feasibility gate
        ↓
AndroidTechnologyPlan
        ↓
Task graph and worker allocation
        ↓
Structured mutation transactions
        ↓
Build, preview, and tests
        ↓
Independent quality and security review
        ↓
Device validation
        ↓
APK packaging and evidence promotion
```

The coordinator MUST persist each boundary as a durable event and MUST be able to resume from the last validated boundary after a supervisor, worker, provider, emulator, or host interruption.

### 47.2 PreflightReport and feasibility gate

> **Schema projection:** `PreflightReport` is defined in `nirman-schemas.md` §2.134. Owner: TA §53.2.

Before expensive generation begins, Nirman MUST produce a `PreflightReport`. The report evaluates the selected or candidate technology plan against the local environment, project constraints, provider capabilities, privacy policy, emulator availability, and expected validation work.

| Preflight area | Required checks |
|---|---|
| Provider | Authentication, protocol, model capabilities, context limit, vision/tool support, privacy policy |
| Toolchain | JDK, Gradle, Android Gradle Plugin, Kotlin, SDK, build tools, platform tools, and NDK/CMake when needed (ADR-257) |
| Workspace | Writable scope, disk space, project fingerprint, lockfiles, credentials exclusion, checkpoint capacity |
| Device | Nirman-managed local Android emulator, API level, ABI, storage, ADB health, orientation, required hardware capabilities |
| Dependencies | Availability, compatibility, vulnerability/license policy, lockfile status, native build requirements |
| Requirements | Permissions, manifest entries, background rules, accessibility, localization, offline behavior, signing prerequisites |
| Resource forecast | CPU, memory, disk, emulator memory, worker count, provider concurrency, expected validation stages |

Each risk records severity, probability, affected phase, evidence, mitigation, fallback, and whether autonomous repair is permitted. Routine toolchain or cache repair may proceed under policy. Credentials, privileged access, unavailable required devices, and policy restrictions become explicit waiting or blocked conditions rather than endless retries.

### 47.3 AndroidQualityGate

Before artifact promotion, independent read-only workers — the Critic Worker with the Security, Performance, and Visual QA Workers (§23.4; ADR-227) — MUST evaluate correctness, architecture, security, dependencies, runtime behavior, visual fidelity, accessibility, performance, test coverage, and release integrity.

| Finding class | Completion behavior |
|---|---|
| Blocking | Must be repaired, independently waived by an allowed policy, or prevent artifact promotion |
| Warning | May proceed only with recorded rationale and evidence |
| Informational | Recorded for improvement and does not block completion |

The quality gate MUST be independent from the worker that produced the implementation. A quality score alone is never completion evidence.

### 47.4 FailureModeRecord

Nirman MUST maintain a proactive Android failure-mode catalogue. Every important failure mode has a trigger, prevention check, classifier, recovery strategy, scope, stop condition, and evidence requirement.

Initial failure families include toolchain incompatibility, missing SDK components, dependency conflicts, lockfile drift, resource linking failures, manifest merge failures, duplicate classes, DEX/R8 errors, native-module failures, emulator and ADB failures, install failures, runtime crashes, ANRs, permission denials, offline-data corruption, visual regressions, inaccessible controls, signing failures, and invalid APK metadata.

### 47.5 Acceptance-test traceability

Every mandatory requirement MUST map to at least one executable acceptance criterion and one validation path.

```text
Requirement → acceptance criterion → test → execution result → evidence → artifact revision
```

The traceability matrix records skipped, blocked, flaky, and passing tests honestly. A final artifact cannot claim complete implementation when a mandatory requirement has no executable validation or has unresolved blocking evidence.

The typed query interface for on-demand test and coverage comprehension — bi-directional test-to-code mapping, prioritized coverage gap location, untested branch detection, test intent extraction, assertion strength analysis, flaky test signature detection, fixture dependency tracing, mock and stub boundary analysis, test pyramid balance evaluation, and redundant test elimination — is exposed to the agent kernel and desktop IPC command handlers by `AndroidTestIntelligenceService` (TA §53.5.1). `AndroidTestIntelligenceService` is a read-only facade; it creates no second authority and routes all mutation proposals through the `MutationBroker` governed by §43.2.

### 47.6 Architecture and contract drift

After every major transaction, Nirman MUST compare the project against the approved `AndroidConstructionContract` and `AndroidTechnologyPlan`. Drift detection identifies missing features, undocumented permissions, unreachable screens, data models without migrations, acceptance criteria without tests, dependencies outside the approved plan, unauthorized architecture changes, stale generated files, and preview or artifact outputs from unrelated revisions.

Drift findings are classified as blocking, repairable, warning, or informational. A worker cannot silently update the contract to make drift disappear; contract changes require a versioned plan update and reconciliation event.

### 47.7 Project handbook and release intelligence

Each managed Android workspace MUST contain a concise generated project handbook describing purpose, selected technology plan, modules, commands, toolchain lock, environment assumptions, privacy rules, permissions, build/test instructions, known limitations, current revision, and recovery notes.

Each promoted APK MUST have a release-intelligence report containing dependency inventory, permission inventory, data-handling summary, test and device results, performance summary, known warnings, artifact hashes, signing status, source revision, toolchain lock, and environment snapshot.

### 47.8 Worker quality metrics and validated repair promotion

Nirman SHOULD measure worker and strategy quality using success rate, regression rate, time-to-evidence, false-positive review rate, repair reuse rate, handoff completeness, affected-test precision, and rollback frequency. Metrics are for routing and improvement; they do not grant permissions.

A learned repair or pattern may enter the trusted registry only after repeated successful validation on the originating project and independent fixtures. The stored record includes failure fingerprint, environment, strategy, changed scope, validation evidence, regression results, and confidence. Model suggestions remain untrusted until promoted by deterministic evidence.

### 47.9 Bounded structured reasoning

Nirman MAY use prompt normalization, self-critique, logical consistency checks, alternative-solution analysis, risk prediction, reflection, and strategy scoring. These services MUST return bounded structured outputs such as assumptions, alternatives, selected action, constraints, confidence, and evidence references. Hidden chain-of-thought MUST NOT be stored or shown. No reasoning service may override the runtime authorities.

---

## 48. Product Scope Decisions from the Integrated Review

The following are explicitly not adopted: web application generation, Windows application generation, PWA delivery, a universal web-wrapper architecture, exposed hidden reasoning transcripts, unbounded recursive worker spawning, automatic remote publication, and completion claims based on module counts or unsupported implementation percentages.

Nirman uses native Windows isolation as its required execution model: restricted tokens, Windows Job Objects, ACL-scoped workspaces, environment filtering, process-tree supervision, resource quotas, toolchain isolation, and disposable Android emulator snapshots. Remote Git operations, publication, store submission, and release signing remain explicit policy-controlled operations.

The central product rule remains:

> **One instruction plus optional screenshots should produce a complete, validated Android application through a durable, recoverable, inspectable, and evidence-backed autonomous workflow.**

### 48.1 Additional acceptance criteria

1. A preflight report identifies blockers before expensive generation.
2. The integrated coordinator resumes from durable boundaries after interruption.
3. Independent quality workers can block promotion with evidence-backed findings.
4. Every mandatory requirement is traceable to a test and evidence record.
5. Architecture or contract drift cannot be silently ignored.
6. A generated project contains a concise handbook and a promoted artifact contains a release-intelligence report.
7. Learned repairs require independent validation before trusted reuse.
8. Resource pressure and model strategy changes never weaken runtime safety or evidence gates.


---

## 49. Private Internal Reasoning and Visible Structured Reasoning Stream

### 49.1 Product decision

Nirman MAY use private internal model reasoning to support planning, hypothesis generation, self-critique, alternative comparison, error diagnosis, and strategy selection. Private reasoning is an internal computation boundary; it is not displayed to users, persisted as a verbatim transcript, treated as evidence, or granted runtime authority.

Nirman MUST provide a separate live `ReasoningStream` so the user can see what the system is doing during long autonomous sessions. The stream contains concise, useful, filtered summaries rather than raw hidden chain-of-thought.

> **Private reasoning may guide the strategy. Visible structured reasoning explains the strategy. Deterministic runtime authorities control execution.**

### 49.2 Visible reasoning event types

| Event type | User-visible purpose | Example |
|---|---|---|
| `UNDERSTANDING` | Summarize the interpreted request | “This app needs offline task storage, reminders, and dark mode.” |
| `CONSTRAINT` | Show relevant requirements and limits | “Camera is not required; notification permission is required.” |
| `PLAN` | Show the next construction stages | “I will create the data layer, reminder service, screens, and tests.” |
| `ALTERNATIVE` | Show bounded alternatives considered | “A native implementation has lower background-service risk for this requirement.” |
| `DECISION` | Explain a selected technology or strategy | “Selected Kotlin, Compose, Room, and WorkManager for this revision.” |
| `ACTION` | Show an operation currently being performed | “Implementing the reminder scheduler.” |
| `OBSERVATION` | Report an environment, build, preview, or test result | “The first build reports a missing Android SDK platform.” |
| `RECOVERY` | Explain a repair or strategy change | “Repairing the SDK, then retrying the affected build.” |
| `EVIDENCE` | Report proof collected | “Reminder instrumentation test passed on the API 35 emulator.” |
| `NEXT_STEP` | State the immediate planned continuation | “Running accessibility and visual validation next.” |
| `WAITING` | Explain a blocked or waiting condition | “Waiting for the Nirman-managed local Android emulator to reconnect.” |
| `DELIBERATION` | Show that the runtime entered additional progress-governed reasoning | “Deep deliberation started because two competing hypotheses remain unresolved.” |
| `EFFORT` | Show requested versus granted effort | “Requested DEEP; granted DEEP within the task policy and available execution capacity.” |
| `HYPOTHESIS` | Show competing diagnostic candidates | “Three plausible causes remain.” |
| `REFUTATION` | Show evidence that eliminated a hypothesis | “The discriminating test ruled out the dependency-initialization hypothesis.” |
| `MODEL_ESCALATION` | Show a provider/model capability change | “Escalating to the approved reasoning-capable model because uncertainty remained above threshold.” |
| `NO_PROGRESS` | Show why the current reasoning approach stopped | “Further reasoning produced no measurable movement; gathering new evidence.” |
| `DELIBERATION_RESUMED` | Show continuation after compaction/failover | “Resumed deliberation with two rejected hypotheses and evidence state intact.” |
| `COMPLETION` | Summarize validated output | "APK passed the required gates; optional AAB passed only when the declared packaging profile requires it." |

Every event MUST contain a concise title, human-readable summary, event sequence, session/task/worker IDs, project revision, timestamp, status, provenance references, and evidence IDs when applicable.

### 49.3 Stream behavior

The stream MUST be available while the desktop UI is open and MUST remain recoverable after reconnect, minimization, sleep, reboot, provider restart, or control-plane restart. The UI must show the newest event immediately while retaining a scrollable session history.

The user can pause visual auto-scroll without pausing execution, collapse repeated low-value events, filter by worker or phase, expand evidence links, and switch between Calm, Inspect, and Developer presentation levels. The stream must clearly distinguish model reasoning summaries, runtime actions, observations, policy decisions, recovery, and evidence.

Streaming must not imply that a model has authority. A visible `DECISION` event means that a strategy was selected; it does not mean that a tool, mutation, permission, or artifact promotion was authorized. The runtime must emit a separate policy and execution event for those actions.

### 49.4 Privacy and safety filters

Before a reasoning summary reaches the UI or durable history, `ReasoningStreamFilter` MUST remove or mask API keys, access tokens, private keys, passwords, cookies, personally identifying data, complete source-file contents, sensitive user data, hidden system instructions, raw provider messages, and private internal reasoning.

The stream must not reveal unrestricted shell commands when the command contains secrets or sensitive paths. It may show a safe command category, redacted arguments, operation ID, and result. Detailed diagnostics remain available only through policy-controlled Developer mode and still undergo redaction.

### 49.5 Honest status semantics

The stream MUST distinguish:

| Status | Meaning |
|---|---|
| Working | A supervised operation is active and making measurable progress |
| Waiting | Progress is intentionally paused for a provider, device, resource, or policy condition |
| Recovering | The supervisor is applying or evaluating a repair strategy |
| Blocked | A deterministic policy or required input prevents continuation |
| Stale | The displayed information no longer matches the current project revision |
| Complete | Completion gates passed with evidence |
| Safely failed | No safe approved strategy remains; checkpoint and recovery options are available |

An unchanged stream, repeated message, or active spinner is not sufficient evidence of progress. Stall detection must operate independently of the stream.

### 49.6 User controls

The user may hide or show the stream, change its detail level, filter event categories, inspect evidence, pause new autonomous work, cancel the session, request a summary, or open the relevant checkpoint. Hiding the stream does not stop execution or delete history.

The user cannot edit a stream event, mark an unsupported event as evidence, approve a mutation by editing text, or use the stream to bypass policy. Any approval remains a separate explicit runtime action.

### 49.7 Acceptance criteria

1. A long-running session streams understanding, plan, action, observation, recovery, evidence, and next-step events in order.
2. Stream reconnection resumes from the last acknowledged sequence without duplicate or missing events.
3. Private reasoning never appears verbatim in the UI, event store, logs, exports, or provider handoffs.
4. Secrets, sensitive paths, source contents, and raw provider messages are redacted before display and persistence.
5. Visible decisions are linked to runtime policy, execution, and evidence events.
6. Waiting, blocked, stale, complete, and safely-failed conditions are visually distinct from working.
7. Stream presentation can be changed without changing execution behavior.
8. Replay reconstructs the visible stream from durable filtered events without re-running model reasoning.


---

## 50. Mandatory Brand and Asset Completion Gate

### 50.1 Product requirement

Branding and visual assets are first-class Android product requirements. When the user requests a logo, icon, splash screen, notification icon, illustration, branded color system, or visual identity, Nirman MUST generate or safely derive the requested assets, integrate them into the Android project, show them in the live preview, and validate them before the APK can be promoted.

The implementation must not finish at source-code generation while leaving the application with missing, generic, stale, or unintegrated branding.

### 50.2 BrandAssetPipeline

```text
User instruction and screenshots
        ↓
Brand intent extraction
        ↓
BrandManifest creation
        ↓
Asset generation or approved vector fallback
        ↓
Android resource adaptation
        ↓
Project integration
        ↓
Asset validation
        ↓
Live preview verification
        ↓
APK asset inspection
        ↓
BrandAssetCompletionGate
```

The pipeline covers the application label, adaptive launcher icon, legacy launcher variants where required, monochrome icon where supported, splash screen, notification icon, in-app logo, color system, theme tokens, typography intent, empty-state art, onboarding illustrations, and other assets explicitly requested by the user.

### 50.3 BrandManifest and AssetManifest

`BrandManifest` records display name, semantic brand description, logo/icon/splash intent, source screenshot references, light and dark colors, typography and spacing intent, theme behavior, asset requirements, accessibility expectations, and manifest version.

`AssetManifest` records each asset’s ID, type, BrandManifest version, source intent, screenshot references, output path, format, dimensions, density or adaptive variant, content hash, provider/model metadata, generation status, integration status, validation status, regeneration history, source prompt hash, and optional seed.

Provider/model metadata and prompt hashes are retained for provenance, but raw prompts, private data, and secrets are not exposed in the user-facing stream or ordinary logs. A seed may be recorded when available, but exact reproducibility is verified from output hashes rather than assumed.

### 50.4 Asset completion rules

The final artifact MUST NOT be marked complete when a requested asset is missing, references an invalid path, is not packaged, is stale relative to the source revision, fails format/dimension/transparency/contrast checks, or has not been verified in the active preview. A temporary placeholder may be used during recovery, but it cannot silently satisfy the final gate when branded assets were requested.

The gate must inspect the built APK, not only the workspace. It must confirm that launcher resources, splash resources, notification assets, in-app assets, theme resources, and referenced fonts or illustrations are present and reachable in the final artifact.

### 50.5 Asset change behavior

When the user requests a branding change, Nirman creates a new BrandManifest revision, regenerates only affected assets, updates Android resources, refreshes the preview, invalidates stale asset evidence, and reruns the asset gate. Unaffected source code and assets should remain unchanged where impact analysis proves they are independent.

### 50.6 Visible asset progress

The reasoning stream should show safe events such as:

```text
Understanding: “You requested a fitness brand named FitPulse.”
Brand decision: “Using an energetic green palette with a heart-and-lightning symbol.”
Asset action: “Generating adaptive launcher icon variants.”
Asset action: “Integrating the icon into Android resources.”
Validation: “Launcher icon and splash screen verified on the API 35 emulator.”
Next step: “Running final APK asset inspection.”
```

### 50.7 Acceptance criteria

1. A user request for branded assets creates a versioned BrandManifest and AssetManifest.
2. Requested launcher, adaptive, monochrome, splash, notification, in-app, and theme assets are generated or explicitly governed by a fallback record.
3. All assets are integrated into the correct Android resource locations and referenced by the project.
4. The active PreviewRevision displays the current asset revision.
5. The built APK is inspected for asset presence, reachability, and content hashes.
6. Missing, stale, invalid, unintegrated, or placeholder-only requested assets block final completion.
7. Branding changes regenerate only affected assets and invalidate stale evidence.
8. Asset generation, integration, validation, fallback, and release results are visible in the structured reasoning stream and retained in replayable evidence.


---

## 51. Locked Nirman Implementation Stack and Executable Architecture

### 51.1 Stack decision

The following stack is the implementation baseline for Nirman. It does not change the Android-only generated target.

| Layer | Locked implementation |
|---|---|
| Windows desktop shell | C#/.NET + WinUI 3 |
| Frontend | C# + XAML (WinUI 3) |
| Styling | WinUI 3 Fluent Design System |
| Presentation state | WinUI 3 MVVM or equivalent presentation-only state layer |
| Core runtime | Rust with Tokio |
| Control plane | Rust authoritative supervisor and runtime services |
| Local database | SQLite with versioned migrations |
| Initial database access | SQLx preferred; rusqlite remains an evaluated alternative if isolated safely |
| UI IPC | Authenticated SupervisorConnection over named pipes |
| Durable event stream | Supervisor-owned durable event log with cursor-based replay; UI transport is an authenticated projection channel |
| Editor | Native WinUI editor surface (AvalonEdit or equivalent) |
| Terminal renderer | Native WinUI terminal surface |
| Windows terminal runtime | Native ConPTY supervised by Rust |
| Worker execution | One Rust `NirmanWorker.exe` child process per worker lease — restricted AppContainer token, own Job Object, no network, no workspace access — reaching the model and every tool through the supervisor's `WorkerConnection` (TA §3.5, §57.11) |
| Windows isolation | Restricted tokens, Job Objects, ACL workspaces, environment filtering, process supervision, quotas |
| Credentials | Windows Credential Manager and DPAPI-backed secure storage |
| Version control | Git and Git worktrees |
| Android toolchain | JDK, Gradle, AGP, Android SDK, ADB, emulator, NDK/CMake when required |
| Packaging | MSIX installer, with optional MSI packaging |
| Update flow | User-initiated MSIX App Installer check from Settings; never automatic (ADR-239) |

Nirman orchestrates the Android ecosystem; it does not replace JDK, Gradle, AGP, Android SDK, ADB, emulator, native compilers, or Git.

### 51.2 Two-executable production architecture

The first vertical slice may host the Rust control plane in-process inside `Nirman.exe` alongside the WinUI 3 shell, rather than running it as a separate `NirmanSupervisor.exe`, to reduce initial process complexity. This allowance is bounded: it applies only to the pre-M7 vertical slice (M1–M6), every UI call MUST still cross the `SupervisorConnection` protocol boundary (ADR-117) so that extraction changes the transport and nothing else, and from M7 onward `Nirman.exe` and `NirmanSupervisor.exe` MUST be distinct processes. An in-process build MUST NOT claim the M7 exit gate, `CAP.ANDROID.BACKGROUND_CONTINUITY`, or `CLAUSE.CONTINUITY.NO_UI_DEPENDENCY`. The allowance never extends to workers: from M5 onward every worker is a `NirmanWorker.exe` process (technical architecture §3.5), whichever process hosts the control plane. The production durable-autonomy architecture separates presentation from the long-running supervisor:

```text
Nirman.exe
└── C#/.NET + WinUI 3
    ├── Chat
    ├── Project navigation
    ├── Code/editor surface
    ├── Preview presentation
    ├── Task graph and reasoning stream
    ├── Settings and user controls
    └── SupervisorConnection client
              │ authenticated Supervisor protocol (named pipes)
              ▼
NirmanSupervisor.exe
├── LifecycleAuthority
├── TaskScheduler
├── WorkerRegistry
├── PolicyAuthority
├── ToolBroker
├── ModelGateway
├── RecoveryAuthority
├── EvidenceAuthority
├── ArtifactAuthority
├── CheckpointManager
├── ResourceGovernor
├── TerminalSupervisor
├── AndroidWorkflowCoordinator
├── PreviewCoordinator
├── WorkerRuntime
└── SQLite execution ledger
              │ WorkerConnection (one named pipe per worker lease)
              ▼
NirmanWorker.exe × N
└── reasoning engine and deliberation runtime of one worker; no authority
```

`Nirman.exe` is a reconnectable client. It must not own authoritative task state, credentials, lifecycle, worker leases, filesystem authority, process supervision, recovery, evidence, or artifact promotion. `NirmanSupervisor.exe` starts with Windows user login when eligible work exists, survives UI closure, scans SQLite after reboot or sleep/resume, and allows the UI to reconnect later.

### 51.3 User-visible implementation contract

Nirman should feel like one application even when the supervisor is a separate executable. The UI must show supervisor health, connection state, session state, reasoning stream, task progress, terminal summaries, preview revision, evidence, and recovery status. Supervisor installation, update, version handshake, and graceful shutdown are runtime concerns and must not require users to manually operate a second application.

### 51.4 First-release editor and terminal boundaries

A native WinUI editor surface is the first editor implementation because Nirman’s primary product is autonomous construction, preview, validation, recovery, and artifact delivery rather than a full standalone IDE. AvalonEdit or an equivalent native editor surface may be evaluated later without changing the control-plane architecture.

A native WinUI terminal surface is the terminal renderer. Rust owns ConPTY sessions, shell profiles, process trees, input policy, output capture, cancellation, resource limits, and recovery. Supported shells may include PowerShell, `cmd.exe`, Git Bash, or another explicitly approved profile.

### 51.5 Completion invariants

The stack is considered correctly implemented only when the UI can restart without losing a session, the supervisor can continue without the UI, Android toolchains execute through supervised local processes, model proposals pass through ModelGateway, ToolBroker, and PolicyAuthority, and APK promotion remains evidence-backed. No framework selector, web target, Windows generated target, or cloud execution environment is introduced.


---

## 52. Core Agent Execution Kernel and Autonomous Loop Contract

**ContractId:** `CONTRACT.RUNTIME.AUTHORITY`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.AUTHORITY
- authoritySection: §33
- extendingSection: §52
- extensionType: adds_component
- extendedClauses: none
- nonOverriddenClauses: CLAUSE.AUTHORITY.MODEL_PROPOSES, CLAUSE.AUTHORITY.NO_SELF_ELEVATION

**ContractId:** `CONTRACT.RUNTIME.SKILL`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.SKILL
- authoritySection: §23
- extendingSection: §52
- extensionType: adds_component
- extendedClauses: none
- nonOverriddenClauses: CLAUSE.SKILL.NO_PERMISSION_GRANT, CLAUSE.SKILL.SESSION_PINNING

**ContractId:** `CONTRACT.RUNTIME.PLATFORM_CAPABILITY`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.PLATFORM_CAPABILITY
- authoritySection: §79
- extendingSection: §52
- extensionType: adds_component
- extendedClauses: none
- nonOverriddenClauses: CLAUSE.PLATFORM.HOST_TARGET_SEPARATION, CLAUSE.PLATFORM.NO_RUNTIME_INFERENCE, CLAUSE.PLATFORM.DETERMINISTIC_CLASSIFICATION, CLAUSE.PLATFORM.EVIDENCE_ENV_BINDING, CLAUSE.PLATFORM.VALIDATION_ENV_RESERVATION, CLAUSE.PLATFORM.NO_SUBSTITUTE_TARGET

### 52.1 Purpose

Nirman must expose a first-class **AgentExecutionKernel** between the goal/task graph and worker, skill, and tool execution. Existing worker lifecycle states describe whether a process is created, active, waiting, or stopped; the kernel describes how autonomous reasoning and verified execution progress from an observation to the next evidence-backed state.

The kernel must be deterministic at the authority boundary. Models may propose interpretations, plans, actions, delegations, repairs, and validation strategies. The kernel, reducer, policy authority, transaction manager, process supervisor, and evidence authority decide what may actually happen.

The mandatory control invariant is:

```text
Model output
    ↓
Structured proposal
    ↓
Schema validation
    ↓
Revision and scope validation
    ↓
Policy and capability authorization
    ↓
Construction transaction or supervised tool session
    ↓
Observation and evidence
    ↓
State transition
```

Nirman must never implement a direct `model → execute` path.

### 52.2 Agent loop states

The kernel must maintain a separate reasoning/execution state machine from the worker-process lifecycle state machine. The canonical cycle machine and the only authority over cycle transitions is technical architecture §71.4 (ADR-230). This section defines the **coarse durable-projection vocabulary**: the nine names under which cycle states are recorded in `LoopHeartbeat.stateEntered` and reported to the supervisor. It is a projection of the technical architecture §71.4 machine, not a second machine, and it introduces no transition that technical architecture §71.4 does not already permit:

```text
OBSERVE
   ↓
UNDERSTAND
   ↓
PLAN
   ↓
SELECT_ACTION
   ↓
AUTHORIZE
   ↓
EXECUTE
   ↓
OBSERVE_RESULT
   ↓
UPDATE_STATE
   ↓
EVALUATE_PROGRESS
   ├── CONTINUE
   ├── RECOVER
   ├── DELEGATE
   ├── REPLAN
   └── COMPLETE
```

The projection is **total and surjective**: every one of the thirteen technical architecture §71.4 cycle states maps to exactly one coarse state, and every coarse state has at least one fine preimage, so no cycle state is unrecordable and no recorded name is unreachable.

| Coarse state (this section) | Fine states projected onto it (technical architecture §71.4) |
|---|---|
| `OBSERVE` | `OBSERVE` |
| `UNDERSTAND` | `UNDERSTAND`, `HYPOTHESIZE` |
| `PLAN` | `STRATEGIZE`, `SPECULATE` |
| `SELECT_ACTION` | `SELECT` |
| `AUTHORIZE` | `AUTHORIZE` |
| `EXECUTE` | `EXECUTE` |
| `OBSERVE_RESULT` | `OBSERVE_RESULT`, `REFLECT` |
| `UPDATE_STATE` | `UPDATE` |
| `EVALUATE_PROGRESS` | `DECIDE`, `DELEGATE` |

The former `VALIDATE` branch of `EVALUATE_PROGRESS` is **folded into `DECIDE`** (ADR-230). Validation is not a cycle branch: it is owned by the completion evaluator and the evidence gates, and a validated goal leaves the cycle through technical architecture §71.4's `DECIDE terminate -> COMPLETED`, never through a separate validation transition. The five remaining coarse branches are the coarse view of the technical architecture §71.4 `DECIDE` edges: `CONTINUE` ← `continue`, `RECOVER` ← `repair`, `REPLAN` ← `replan`, `DELEGATE` ← `delegate`, `COMPLETE` ← `terminate` reaching `COMPLETED`; the technical architecture §71.4 `branch` edge projects onto `PLAN` through `SPECULATE`.

Every transition must include the session, task, agent instance, project revision, plan revision, input evidence, output reference, policy decision, and next permitted transition, and every transition stamps a `LoopHeartbeat` (§29.4) so the supervisor can distinguish a moving loop from a live process. Impossible transitions must be rejected and recorded as runtime faults. A transition is impossible when technical architecture §71.4 draws no such edge; the coarse projection above never makes an otherwise-illegal transition legal.

### 52.3 Progress evaluation

After every meaningful observation, the kernel must determine whether the current goal is progressing, blocked, contradicted, unsafe, stale, or satisfied. Progress evaluation must consider requirement coverage, changed files, test results, preview revision, environment capability state, worker handoffs, unresolved uncertainty, failure fingerprints, resource pressure, and artifact readiness.

**Frontier-first action selection (ADR-225).** `SELECT_ACTION` is bound to the `EvidenceFrontier` (§53.6), not to the model's preference. When the requirement the cycle is working on has an `UNRESOLVED`, `CONTRADICTED`, or `REQUIRED_VALIDATION` frontier item, or an untested discriminating test for an open hypothesis (§66.6), the kernel MUST select an observation action — a scenario run, a state probe, a UI-hierarchy or Logcat capture, a focused test — before any mutation action for that requirement. A mutation proposal MUST name the frontier item it targets (`targetFrontierItemId`) and the observation that motivated it (`motivatingEvidenceId`); a mutation proposal that names neither is rejected at `AUTHORIZE` as `EVIDENCE_NOT_ACQUIRED`, and the rejection is a fingerprinted event so that a worker repeatedly editing without observing surfaces in the stall detector (§29.4) rather than in the token count. The rule is deterministic runtime behavior: the model may propose either kind of action, but only the kernel decides which kind is admissible in the current frontier state.

Completion is permitted only when the appropriate requirement, test, preview, device, quality, branding, and APK evidence gates pass. A model statement that a task is complete is never sufficient evidence.

Progress has two dimensions: execution liveness and coordination progress. `LoopHeartbeat` proves the kernel is moving; `CoordinationStallRecord` proves whether the swarm frontier is moving. Coordination progress includes at least frontier reduction, dependency resolution, validated evidence acquisition, accepted revision advancement, or an integration checkpoint. Message traffic and worker heartbeats alone are not progress.

Progress evaluation remains the normative integration point for trajectory reassessment (technical architecture §72.7.1; it is not a second authority). A trajectory assessment compares accepted original intent against current trajectory evidence and emits `TRAJECTORY_ALIGNED` or `TRAJECTORY_DRIFTED` with a `CONTINUE`/`REPLAN`/`BRANCH_ALTERNATIVE` proposal; only existing authoritative planning/reconciliation machinery may enact a change of course. Triggers fire only on execution boundaries — never standalone elapsed time — and are deduplicated per (graphRevision, planRevision, executionEpochId, triggerKind) boundary.

### 52.4 SkillRuntime and skill composition

The existing skill registry describes packages and permissions. Nirman must also provide a `SkillRuntime` that performs:

```text
DISCOVER
  ↓
SELECT
  ↓
CHECK_COMPATIBILITY
  ↓
BIND_INPUT
  ↓
ASSEMBLE_CONTEXT
  ↓
EXECUTE
  ↓
MEDIATE_TOOLS
  ↓
VALIDATE_OUTPUT
  ↓
CAPTURE_EVIDENCE
  ↓
RETURN_RESULT
```

A skill lifecycle must include `DISCOVERED`, `INSTALLED`, `SCANNED`, `TRUSTED`, `AVAILABLE`, `SELECTED`, `BOUND`, `RUNNING`, `WAITING_TOOL`, `WAITING_APPROVAL`, `VALIDATING`, `COMPLETED`, `FAILED`, and `ROLLED_BACK`.

Skills may compose into bounded Android workflows. For example, Android UI implementation may compose with accessibility review, visual regression, Android build diagnostics, and release validation. Composition must check skill dependencies, version compatibility, required worker roles, required tools, required Android profiles, input/output schemas, resource limits, and permissions.

Loading or composing a skill never grants a permission. The PolicyAuthority must authorize every capability independently.

Every invocation must produce a `SkillExecutionRecord` containing the skill version, worker, task, input hash, context references, tools used, permissions used, files changed, evidence IDs, duration, model usage, result status, and rollback reference.

### 52.5 Agent profiles and dynamic worker instances

A worker role defines responsibility. An `AgentProfile` defines how a particular instance operates:

> **Schema projection:** `AgentProfile` is defined in `nirman-schemas.md` §2.44. Owner: TA §58.3.

A worker instance must be constructed from a role, task contract, profile, skills, model, tools, workspace lease, permission profile, resource profile, context profile, parent task, and recovery policy. Dynamic creation must remain bounded and must not expand permissions or workspace scope.

### 52.6 SwarmPlanner and DelegationProtocol

Nirman must add a `SwarmPlanner` that decides whether a goal can be parallelized. It must analyze requirements, dependency graph, change surface, file and symbol boundaries, validation cost, workspace availability, tool capability requirements, risk, and resource capacity before selecting workers.

The planner must optimize for correct integration and evidence, not maximum worker count:

```text
Goal
  ↓
Dependency analysis
  ↓
Change-surface analysis
  ↓
Work decomposition
  ↓
Parallelism analysis
  ↓
Worker/profile selection
  ↓
Interface agreement
  ↓
Workspace allocation
  ↓
Swarm execution
  ↓
Reconciliation and validation
```

The typed delegation protocol must support `delegate`, `spawn`, `handoff`, `resume`, `cancel`, `replace`, `retry`, `escalate`, and `merge`. A delegation request must include the required capability, proposed role/profile, task scope, input references, expected outputs, validation requirements, parent task, workspace lease, and cancellation lineage. `delegate`, issued by the delegating parent, authorizes a child agent under a `DelegationGrant` (`nirman-schemas.md` §1.31) with ceilings checked by the `DelegationManager`. `spawn` instantiates an already-granted worker as a leased process through the scheduler and `WorkerRuntime`. `handoff`, requested by either peer worker, transfers a `TaskContract` (`nirman-schemas.md` §2.1) for peer or chain continuation, while `worker.handoff.submit` delivers a `WorkerHandoff` (`nirman-schemas.md` §2.113) to the Worker coordination authority; the two differ by destination and payload. `resume`, executed by the supervisor, restores a paused scope on its existing lease from durable state and mints no new attempt. `cancel`, owned by the requesting user or parent, records the request and propagates it along the operation's cancellation lineage through the `CancellationPropagationManager`, ending descendant scopes by acknowledgement or forced termination. `replace`, owned by the supervisor and scheduler, retires the current lease and mints the next `WorkerAssignment` with the next `attemptId`, carrying the replaced attempt's failure fingerprint and recorded previous owner. `retry`, requested by the worker or its delegating parent, re-attempts the same scope under a stated strategy; scheduler requeue instead recycles crashed or stale claims. `escalate`, raised by the worker, moves the scope to `ESCALATED` with its reason, requiring a new user action or explicit retry strategy. `merge`, owned by the orchestrator through the reconciliation worker, submits results into the §26.4 reconciliation pipeline through the §54.5 commit barrier. An operation naming an unknown scope, worker, or contract, or exceeding its grant ceilings, is rejected without state change and persisted as a policy or integrity event; ceiling breaches additionally trigger cascading revocation by the `DelegationManager`.

### 52.7 KnowledgeLedger and TaskBlackboard

Workers must communicate through typed, scoped knowledge rather than a shared mutable prompt or unbounded common memory. Nirman must maintain a `KnowledgeLedger` and a task-scoped `TaskBlackboard` containing goals, requirements, architecture facts, decisions, constraints, assumptions, active workers, completed work, blocked work, findings, conflicts, evidence, known failures, and next actions.

A `KnowledgeArtifact` may be a finding, decision, constraint, assumption, architecture fact, failure pattern, test result, artifact, or environment fact. It must include the source worker, source task, project revision, confidence, evidence IDs, validity period, scope, and its promotion and selection record.

Shared-memory selection must be explicit. Every artifact must record `promotionDecision`, `promotionRationale`, `supersededBy`, and `selectionRegime`, so that how an artifact entered the ledger, why, and whether a later artifact displaced it are readable without replaying the ledger. When `supersededBy` names a successor, `promotionDecision` must be `SUPERSEDED`, and a supersession chain must be acyclic.

Retained knowledge must not drift or poison. When evidence supporting a retained artifact is invalidated, revoked, or expired, `EvidenceAuthority` must re-evaluate the artifact and either re-admit it on remaining valid evidence or commit its supersession. No worker may promote, supersede, or evict an artifact; proposal and evidence attachment are worker actions, promotion is an authority action. Drift and poisoning defence introduces no new authority.

> **Schema projection:** `KnowledgeArtifact` is defined in `nirman-schemas.md` §2.47. Owner: TA §58.6.

Workers may read relevant entries, propose artifacts, attach evidence, request changes, and retrieve facts. Only deterministic authorities may commit decisions, mutate the task graph, mark requirements complete, change policy, or promote artifacts.

### 52.8 Workspace leases and stateful ToolSessions

Every isolated worktree, copy-on-write workspace, terminal, ADB session, emulator, debugger, LSP, preview process, and other long-lived execution resource must be represented by an ownership and lifecycle record.

A `WorkspaceLease` must include workspace ID, owner worker, task ID, parent checkpoint, lease state, acquisition time, heartbeat, expiration, cleanup policy, recovery policy, current revision, and stale-owner handling. Lease recovery must prevent orphan worktrees, duplicate ownership, zombie builds, and stale writes.

> **Schema projection:** `WorkspaceLease` is defined in `nirman-schemas.md` §2.117. Owner: BS §52.8.

A `ToolSession` must include session ID, tool type, owner, task and project scope, environment fingerprint, process group, current state, capability scope, input policy, output reference, heartbeat, reconnect policy, cleanup policy, and evidence references. Sessions must support reconnect after worker replacement or UI restart without granting a new scope.

### 52.9 Tool Capability Graph and environment capability planning

Nirman must map goals to required capabilities, then capabilities to skills, workers, tools, and environment prerequisites. For example, an Android BLE application may require BLE APIs, a compatible Android SDK, native modules, Bluetooth permissions, ADB, a Nirman-managed local Android emulator capability, and emulator validation.

Each required environment capability must be classified as `AVAILABLE`, `REPAIRABLE`, `USER_REQUIRED`, or `UNAVAILABLE` before the task commits to a validation path. The planner must surface the distinction early instead of discovering an impossible prerequisite after a long build.

Host platform, target platform, and validation platform are distinct, explicitly recorded fields of the environment record (§79.1 and §79.2). The planner classifies cross-compilation capability and native target-runtime capability as separate prerequisites and must never derive one from the other: a successful cross-build is an artifact-production result, not a runtime-validation result (§79.5 and §79.6).

### 52.10 ValidationPlanner and mutation/regression intelligence

The `ValidationPlanner` must choose checks from changed files, changed symbols, call graph, route graph, dependency graph, requirements, acceptance criteria, project type, risk level, previous failures, emulator profiles, and available resources.

A change to an Android screen, repository, permission, navigation route, data model, manifest, native module, or build file must expand validation to the affected behavior. The planner may select focused checks for low-risk changes and automatically expand to instrumentation, accessibility, security, visual, device, performance, regression, and release checks for high-risk changes.

#### 52.10.1 Mandatory-check skill resolution

A validation check is a check class, not an instruction body: selecting "visual validation" names a domain, not the package that implements it. Before any skill is admitted for a plan, the runtime MUST resolve every mandatory check named by `ValidationPlan.required_checks`, `ValidationPlan.focused_checks`, and `ValidationPlan.expanded_checks` to exactly one skill-resolution outcome, and MUST record that outcome in the plan's `check_bindings`.

Resolution is deterministic and runs before `SkillAdmission` (technical architecture §19.1). For each mandatory check the runtime resolves the implementing `SkillPackage.skillId` from the §79.7 registry — never from model memory — and admits it. The outcome is exactly one of:

- `ADMITTED` — the resolved skill was admitted and is the package that will execute the check;
- `BLOCKED` — the skill exists and was resolved, but a required capability is not `AVAILABLE` or `REPAIRABLE` in the current environment record (technical architecture §19.1);
- `NOT_FOUND` — the registry resolves no package for that check;
- `NOT_INVOCABLE` — the package is unscanned or its trust status is revoked (technical architecture §19.1);
- `NOT_APPLICABLE` — the check is not applicable to this project, recorded with the justification the inapplicability rule already requires (technical architecture §84.3).

The record shape of one `check_bindings` entry (its fields `check_id`, `skill_id`, `outcome`, `justification`) and of one `unresolved_mandatory_checks` entry (`check_id`, `outcome`) is fixed by the owning section, technical architecture §58.9; `validation.run` reports `VERIFIED` only when the declared check it ran is bound to an `ADMITTED` outcome in the plan for the task's current revision, and never from a zero exit code alone. When the plan itself declares the executable check — `program`, `args`, `expected_outcome` (`success` for exit zero, the empty default, or `failure` for non-zero exit), and `owner` (schema §2.49; technical architecture §58.9) — `validation.run` executes the plan-declared command instead of the request's and reports `VERIFIED` only when the observed exit matches `expected_outcome`.

`BLOCKED`, `NOT_FOUND`, `NOT_INVOCABLE`, and `NOT_APPLICABLE` reuse the existing `SkillAdmission.decision` and `applicability` value sets; no new state machine, enum, or authority is created.

**No mandatory check may vanish merely because no skill was selected.** Every mandatory check therefore appears in exactly one of two places: a `check_bindings` record naming its outcome, or `unresolved_mandatory_checks` carrying the check id and the canonical incomplete state that applies. A mandatory check absent from both is a defect, not a permitted outcome, and the runtime MUST refuse to report the plan as validation-complete while any such check exists.

`NOT_APPLICABLE` is the only outcome that discharges a mandatory check, and it requires a recorded justification. The remaining incomplete outcomes leave the check outstanding, and the completion evaluator (build spec §5.7.7) MUST treat an outstanding mandatory check as missing current mandatory evidence: `NOT_EVALUATED` and `NOT_COMPLETE` (build spec §5.7.2) are reachable precisely because the binding made the gap representable. A model, worker, or UI that selects no skill for a mandatory check cannot convert that check into a pass; it can only leave the binding unresolved, and the completion predicate then fails closed.

`WorkerContract.requiredSkills` (build spec §79.12) MAY carry the same skill ids as supporting worker-admission data, but it is not the canonical representation of which check a plan requires: the plan's own `check_bindings` is. The two must agree, and a disagreement is a defect.

**Persistence, restart, and invalidation.** The plan and its bindings are part of the task's durable state and MUST survive supervisor restart, so that a replayed or resumed task re-resolves against the same plan revision rather than re-deriving checks from a model. A project revision change, a requirement revision change, an environment capability record change, or an evidence dependency change MUST invalidate the affected bindings and re-resolve them; a binding is never carried across a revision it was not computed for. Storage remains with the existing storage authority and SQLite ledger (technical architecture §57.5) under the existing task and recovery semantics; this section adds no second validation authority and no second ledger.

The planner must emit a traceability chain:

```text
Requirement
  ↓
Acceptance criterion
  ↓
Environment requirement
  ↓
Capability resolution
  ↓
Task graph node
  ↓
Worker contract
  ↓
Skill execution
  ↓
Code change
  ↓
Validation run
  ↓
Evidence
  ↓
APK artifact
```

The environment requirement and capability resolution edges are populated by the platform capability contract of §79 before the task graph is compiled: the declared target platform, the observed host platform, and the classified capability set (`AVAILABLE`, `REPAIRABLE`, `USER_REQUIRED`, `UNAVAILABLE`) are part of the chain, and a plan that commits to a validation path whose capability is not `AVAILABLE` or `REPAIRABLE` without a durable `USER_REQUIRED`/`UNAVAILABLE` node is a planning defect.

### 52.11 Trajectory Replay and Simulation mode

Nirman must provide a side-effect-free `TrajectoryReplayEngine` that can replay a recorded goal, context references, structured model proposals, tool calls, tool results, state changes, observations, and next decisions against a new model, prompt, skill, tool schema, or runtime without touching the real project.

Nirman must also provide a clearly labeled **Simulation/Dry-Run Mode**. It may predict workers, skills, files, commands, permissions, devices, tests, resources, risks, and expected validation, but it must not mutate files, execute commands, start devices, or claim that predicted checks actually ran. Simulation output must be labeled `PREDICTED`, while executed evidence must be labeled `OBSERVED` or `VERIFIED`.

### 52.12 Deadlock, backpressure, cancellation, and pause/resume

The runtime must detect dependency cycles across tasks, workers, resource reservations, approvals, workspace leases, and ToolSessions. A detected deadlock must produce a typed finding and trigger safe recovery, reordering, worker replacement, or a structured decision node.

Swarm execution must apply backpressure when workers compete for Gradle, emulator slots, GPU capacity, storage, or provider concurrency. Reservations, priority, fairness, queues, and resource release must be visible in the task graph.

Cancellation must propagate from goal to task graph, workers, skills, ToolSessions, processes, PTY sessions, emulator operations, and pending provider requests. Each layer must support graceful cancellation, forced termination, cleanup, checkpoint preservation, and rollback semantics. A cancellation unacknowledged within the worker stale threshold (60 seconds, §26.3) escalates to forced termination.

Workers and skills must support independent pause and resume. Pausing must preserve context references, ToolSessions, leases, checkpoints, and unresolved questions while allowing unrelated work to continue.

### 52.13 Decision nodes, uncertainty, contradiction, and plan recompilation

When multiple valid Android architectures or recovery strategies exist, Nirman must represent a `DecisionNode` containing the question, options, evidence, trade-offs, recommendation, impact, and resume conditions. It is distinct from a generic command approval.

The runtime must track uncertainty as first-class state: `KNOWN`, `PROBABLE`, `ASSUMED`, `UNKNOWN`, `CONTRADICTED`, `VERIFIED`, and `BLOCKED`. Each uncertainty record must identify its scope, source, evidence, confidence, expiration, and next resolution action.

A contradiction detector must identify conflicting requirements, stale assumptions, invalidated decisions, changed device constraints, and architecture drift. It must create a controlled decision revision rather than silently selecting whichever statement appeared most recently.

The `PlanCompiler` and `Replanner` must produce plan revisions when evidence, environment, requirements, toolchain, worker availability, or validation results invalidate the current plan. Each plan revision must record `planRevision`, `supersedesPlan`, reason, trigger evidence, affected nodes, and migration/recovery action.

When `planRevision` is superseded, every in-flight assignment MUST be classified before its next consequential action as `RETAIN`, `REBASE`, `QUIESCE`, `CANCEL`, or `REPLACE`. `RETAIN` requires unchanged premises and compatible graph scope; `REBASE` requires a fresh ContextPackage and interface agreement; `QUIESCE` prevents new consequential actions while preserving artifacts; `CANCEL` releases resources and preserves outputs; `REPLACE` fences the old lease and creates a fresh assignment. No stale plan revision may reach authorization.

### 52.14 Execution history tiers

Long-running Android sessions must not retain every event, terminal output, screenshot, failed strategy, intermediate plan, and checkpoint in active memory. The `ExecutionHistoryManager` must provide:

| Tier | Contents | Retrieval behavior |
|---|---|---|
| Hot | Current graph, active workers, current plan, latest evidence, unresolved blockers | Always available to the kernel |
| Warm | Recent events, recent terminal summaries, recent checkpoints, recent preview and test results | Loaded on task or worker request |
| Cold | Older events, completed handoffs, historical failures, superseded plans, old screenshots | Retrieved by indexed query or replay request |
| Archived | Content-addressed logs, full traces, old artifacts, crash dumps, retired sessions | Restored explicitly for audit or investigation |

Compaction must preserve semantic summaries, evidence links, revision identity, and replay references. Garbage collection must never delete required completion evidence, active checkpoint parents, unresolved failure evidence, or artifact provenance.

### 52.15 Product acceptance invariants

The AgentExecutionKernel release is complete only when Nirman can run one Android goal through the loop state machine, execute a skill composition, dynamically configure a worker profile, delegate a typed task, exchange knowledge artifacts, lease a workspace, reconnect a ToolSession, plan environment capabilities, select affected validation, replay the trajectory without side effects, simulate the plan without mutation, detect a deadlock, apply backpressure, propagate cancellation, pause and resume a worker, surface a decision node, track uncertainty, recompile a plan, compact execution history, and deliver an evidence-backed APK.

The user-facing stream must show concise structured events for these transitions without exposing private chain-of-thought. The deterministic runtime remains the only authority over mutation, tools, permissions, lifecycle, evidence, recovery, and artifact promotion.

## 53. Agent Memory and Context Architecture

**ContractId:** `CONTRACT.RUNTIME.CONTEXT`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.CONTEXT` (see §67.8)

**ContractId:** `CONTRACT.RUNTIME.MEMORY`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.MEMORY
- authoritySection: §38
- extendingSection: §53
- extensionType: adds_clauses
- extendedClauses: CLAUSE.CONTEXT.CONSTRAINT_PRIORITY, CLAUSE.CONTEXT.SOURCE_REQUIRED, CLAUSE.CONTEXT.ATTENDABILITY_REQUIRED, CLAUSE.CONTEXT.RECALL_EVIDENCE_ONLY
- nonOverriddenClauses: CLAUSE.MEMORY.SCOPES, CLAUSE.MEMORY.RETENTION_AUTHORITY, CLAUSE.MEMORY.SECRET_EXCLUSION


This section extends §38 (Privacy-Scoped Memory, Replay, and Recovery History). §38 remains the authority on memory scopes, retention, and deletion. This section adds the retrieval and context-assembly contract that §38 does not specify, and does not redefine memory scopes.

### 53.1 Product requirement

A long-horizon Android session must not degrade because earlier decisions fell out of the working context. The runtime must be able to reconstruct why a decision was made after thousands of intervening actions, and must not re-derive a decision that was already locked.

### 53.2 Memory record classes

Every memory write must be classified as exactly one of:

| Class | Contents | Written from |
|---|---|---|
| DECISION | A locked choice and its evidence | Approved decision nodes and validated outcomes |
| CONSTRAINT | A rule the runtime must not violate later | User instruction, policy, or contract |
| FACT | An observed property of the project or environment | Validated tool output |
| FAILURE | A failed approach and its symptom signature | Evidence-backed failure records |
| ARTIFACT | A produced file, build, or report reference | Artifact provenance records |

A raw model statement is never a memory write, and no unvalidated model output becomes authoritative memory. Validated events, approved decisions, and user confirmations produce memory records, consistent with §37 (Event, Evidence, and Completion Authority). A model-generated summary is admitted as a memory record only when it carries validated provenance — a provenance record marked validated together with at least one validated source event — and a summary whose provenance is unvalidated or whose validated source-event set is empty is refused at admission. The admission check is the one `AGENTS.md` §1.1 requires ("model-generated summaries MUST NOT become authoritative memory without validated provenance"); it permits the validated summary and refuses the raw statement, and it is never satisfied by the model's own assertion that it is validated. Structural code artifacts and AST repair templates are indexed using normalized structural hashes produced by `SemanticCodeFingerprintEngine` (technical architecture §47.4) to eliminate no-op edits and preserve cross-session repair lineage.

### 53.3 Context assembly contract

Before any model call, the runtime must assemble a context package that declares included paths, excluded paths, summaries, token estimates, redactions, selection scores, and the reason for selecting each mode. All seven are carried by canonical fields of `nirman-schemas.md` §1.16 — `includedPaths`, `excludedPaths`, `summaries`, `tokenEstimates`, `redactions`, `selectionScores`, and `selectionReasons` respectively — and an untraceable context package is a defect (§80.2).

> **Schema projection:** `ContextPackage` is defined in `nirman-schemas.md` §1.16. Owner: BS §53.3.

`requiredItems` MUST NOT be evicted. `EXACT` items MUST NOT be replaced by summaries when required for mutation or line-level reasoning. Active constraints and locked decisions must never be dropped for capacity reasons. If they cannot fit, the runtime must reduce supporting or historical context, not constraint content, and must record the reduction in `omittedForCapacity`. `attentionProfileRef`, `placementPlan`, `attendabilityMap`, and `recallProbes` are defined in §53.11; `placementPlan` records where every item was physically placed in the transmitted request, and `attendabilityMap` records whether each item is expected to be reliably attendable there.

### 53.4 Context sufficiency and coverage gate

Before dispatching a `ContextPackage` to the `ModelGateway`, the runtime executes a deterministic two-stage preflight gate:

```text
CONTEXT_ASSEMBLE
→ COVERAGE_CHECK
→ INTEGRITY_CHECK
→ MODEL
```

1. **COVERAGE_CHECK**: The `RetrievalCompletenessChecker` validates that all direct dependencies, mutated file targets, active interface definitions, and required validation assertions on the `EvidenceFrontier` are present at the required fidelity level.
2. **INTEGRITY_CHECK**: The `ContextIntegrityVerifier` validates that `contextRevision`, `goalRevision`, `projectRevision`, `planRevision`, and `evidenceRevision` match current authoritative ledger state.

`COVERAGE_CHECK` evaluates the seven confidence dimensions of TA §59.4, including `attentionReliability`: every `requiredItems` entry and every mutation-target `EXACT` item must be `EXPECTED_RELIABLE` in the `attendabilityMap`, or be covered by a passing recall probe in the same package (§53.11). Presence in the package is necessary; attendability is what the gate certifies.

If required dependency, interface, or evidence coverage is insufficient:

```text
MODEL invocation prohibited
→ expand retrieval OR re-ground
```

The model invocation is strictly prohibited. The runtime automatically expands retrieval over the Repository Semantic Graph or triggers `RegroundingService` to resolve missing context. If coverage is sufficient but attendability is not, the runtime re-projects the affected items into the DENSE block, narrows the step so the DENSE block fits the reliable recall span, or selects a provider model whose profile satisfies the step, in that order; only when none applies does it re-ground or escalate. None of these responses is a usage control: they change what is sent and how it is verified, never whether valid work may proceed.

**Model-initiated expansion.** The gate above is the pre-dispatch gate, and it is not the model's only means of obtaining context. A model that discovers mid-turn that its package is insufficient MAY emit a retrieval-expansion request naming canonical anchors; the runtime resolves it through the same retrievers and the same `DependencyExpander` used by the automatic expansion path, appends the result as a revision-bound round, and subjects that round to this same two-stage gate. A model-initiated expansion is a proposal to retrieve, never an authority: it cannot introduce a constraint, a locked decision, an approval, or a completion claim, cannot bypass redaction, and cannot relax this gate. An anchor a retriever cannot ground is reported as an explicit unresolved result rather than answered with a substitute. This path adds no component and no authority; its implementation is TA §59.14.

### 53.5 Cognitive Working Set

The runtime partitions session context into an authoritative `WorkingSet`:

> **Schema projection:** `WorkingSet` is defined in `nirman-schemas.md` §1.17. Owner: BS §53.5.

`requiredContext` contains locked decisions, active constraints, target-platform invariants, and mandatory evidence contracts. **Required context can never be evicted.** When total context exceeds the provider's context capacity, the `WorkingSetPlanner` evicts or compacts `historicalContext` and `supportingContext` in accordance with `ContextCachePolicy`, never `requiredContext`. Every working set carries a `workingSetId`, which is the identity that `ContextPackage.workingSetId` (`nirman-schemas.md` §1.16) references; the remaining partitions are `activeContext`, `excludedContext`, `semanticAnchors`, `temporalAnchors`, and `evidenceAnchors`.

### 53.6 Evidence Frontier

The runtime maintains an explicit `EvidenceFrontier` tracking the empirical state of every project claim:
- `VERIFIED`: Confirmed by passing runtime observation, test execution, or emulator assertion.
- `STALE`: Previously verified but invalidated by an upstream file mutation, dependency edit, or schema shift.
- `UNRESOLVED`: Claimed or required by the active plan but lacking empirical observation.
- `CONTRADICTED`: Runtime observation directly conflicts with expected state or requirement.
- `PREDICTED`: Model or heuristic projection not yet validated by the execution engine.
- `REQUIRED_VALIDATION`: A mandatory gate item that must be executed and observed before task completion.

Context retrieval prioritizes unresolved, contradicted, and required validation items over settled background facts, directing model attention to empirical gaps.

### 53.7 Context Integrity Hard Gate

A `ContextPackage` is cryptographically and revision-bound to the exact execution state under which it was generated. It carries `contextRevision`, `goalRevision`, `projectRevision`, `planRevision`, `evidenceRevision`, and an `integrityHash`.

A `ContextPackage` becomes immediately invalid if any referenced revision changes prior to model invocation or during action proposal evaluation:
- If `projectRevision` advances (e.g. concurrent mutation or user edit), the context package is stale.
- If `goalRevision` or `planRevision` updates (e.g. user directive or plan recompilation), the context package is stale.
- If `evidenceRevision` advances (e.g. test completion or emulator event), the context package is stale.

Context integrity is an authoritative **hard execution gate**. No consequential action (file write, build invocation, device interaction, or transaction commit) may be authorized or executed against an invalid or stale `ContextPackage`. When an integrity violation is detected, the runtime rejects the action, halts execution, and invokes `RegroundingService`.

### 53.8 Re-grounding requirement

At every long-horizon checkpoint the runtime must re-ground the working context by re-reading the original goal, the active constraints, the locked decisions, and the current evidence state. Re-grounding must be an explicit recorded step, not an implicit prompt behavior, and must occur before plan recompilation.

At every execution-epoch rollover the runtime rehydrates the same authoritative goal, graph, plan, constraint, evidence, lease, and pending-message state from the sealed prior epoch. Rollover MUST be replay-equivalent and MUST NOT re-execute completed durable effects.

### 53.9 Cross-project isolation

Project memory must never be read across project boundaries. Runtime-improvement memory may cross projects only in anonymized form with no file paths, identifiers, source content, or credentials.

### 53.10 Acceptance criteria

The memory and context contract is satisfied only when a session can be interrupted, resumed after a runtime restart, and continue without re-asking a settled question; when a locked decision is never contradicted by a later action; when every memory record cites its source evidence; when a context package can be reproduced from the event ledger for any historical model call; when a constraint placed under the provider's measured reliable recall span is recalled verbatim by the model or, when it is not, the failure is detected before any consequential action and answered by re-projection, step narrowing, or provider selection; and when a proposal whose anchors or premises disagree with its originating package is rejected as `PREMISE_MISMATCH` before any transaction opens.

### 53.11 Attention reliability, placement, and recall verification

Nirman does not implement attention. The provider's model does, and models with hybrid sparse, linear, recurrent, or sliding-window attention recall distant literal content unevenly by position, window fill, and distractor density. Presence of an item in a `ContextPackage` therefore does not establish that the model can attend to it. This subsection makes attendability measured, placed against, gated, and verified independently of the model's recall.

**Attention reliability profile.** Every provider model carries an `AttentionReliabilityProfile`, exposed through `ProviderProfile.attentionCapabilities` and defined canonically in TA §19.2:

> **Schema projection:** `AttentionReliabilityProfile` is defined in `nirman-schemas.md` §1.18. Owner: BS §53.11.

`declaredContextTokens` is the provider's physical context capacity and keeps its existing role: `ContextCapacityPlanner` fits the package to it. `reliableLiteralSpanTokens` is the largest window fill at which literal-recall probes pass at or above the configured threshold; it bounds the DENSE block, never the whole package, and is not a budget. A profile is `UNPROFILED` until a probe has run; an `UNPROFILED` model receives conservative placement and consequential steps against it require an in-package probe to pass. A `DECLARED` value is provider metadata, not evidence, and is replaced by the first `PROBED` result.

**Placement.** `ContextAssembler` serializes every `ContextPackage` in this order, and `placementPlan` records the resulting block boundaries and item positions:

1. Cache-stable prefix: system and role text, policy text, and tool catalogue. The prefix is never the only copy of any active constraint or locked decision.
2. SPARSE breadth block: repository semantic graph neighborhoods, historical summaries, causal memory, distant consumers, prior failures.
3. DENSE precision block, physically adjacent to the instruction: active constraints and locked decisions restated verbatim with their identifiers, `EXACT` mutation targets, `STRUCTURAL` interfaces, current diagnostics, current evidence, and active task state.
4. State digest: goal, current step, constraint identifiers, acceptance criteria, and the four revision identifiers, as the final block before the instruction.
5. The instruction.

Constraint identifiers appear in the prefix and in the DENSE block; the DENSE copy is authoritative for the request. The `cacheBreakpointPolicy` of §74 places the cache breakpoint before the DENSE block, and a cache hit never moves DENSE content into the prefix. `attendabilityMap` marks each item `EXPECTED_RELIABLE`, `EXPECTED_DEGRADED`, or `UNKNOWN` from its planned position, the window fill, and the profile's `positionalRecall`.

**Recall probes.** `RecallProbeService` embeds deterministic probes whose expected answers are known only to the runtime and verified by exact match: constraint restatement by identifier and wording, anchored-symbol and signature echo, anchor-hash and line-anchor echo, multi-needle recall, post-compaction re-projection of the constraint ledger, and tool-result recall. Probe results are evidence records referenced from `evidenceIds`. Probe cadence is bound to structural events only: provider profile save (the ADR-208 connection test), checkpoint creation, phase boundaries, every compaction, and any `PREMISE_MISMATCH`; it is never bound to token, request, or pass counts.

**Learning.** Every `PREMISE_MISMATCH` returned by the mutation broker (§43.2) and every failed probe updates `positionalRecall` with `source: LEARNED`, so the profile improves without additional model calls. Reliability evidence derives only from probes and premise mismatches; a model's statement about what it remembers is inadmissible.

**Compaction.** Compaction output is never the carrier of active constraints, locked decisions, acceptance criteria, or revision identity. After every compaction the runtime re-projects them from `ConstraintRegistry` and the ledger into the DENSE block and verifies the re-projection with a recall probe before the next consequential step.

**Authority boundary.** Attention reliability is telemetry and a context-quality input with no execution-authority semantics (§72). It may change placement, step size, and provider or model selection; it may never pause, throttle, degrade, terminate, or fail valid work, and it is never a completion signal.

## 54. Swarm Coordination and Concurrent Change Management

**ContractId:** `CONTRACT.RUNTIME.RESERVATION`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.RESERVATION` (see §67.8)

**ContractId:** `CONTRACT.RUNTIME.WORKSPACE`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.WORKSPACE
- authoritySection: §22
- extendingSection: §54
- extensionType: adds_clauses
- extendedClauses: CLAUSE.RESERVATION.GRANT_AUTHORITY, CLAUSE.RESERVATION.STALE_INVALIDATION
- nonOverriddenClauses: CLAUSE.WORKSPACE.SINGLE_WRITER


This section extends §22 and §23 (Advanced Autonomous Development and Swarm Execution) and §52 (Core Agent Execution Kernel). Those sections remain the authority on worker lifecycle, delegation, and workspace leases. This section adds semantic conflict prevention, which lease ownership alone does not provide.

### 54.1 The gap addressed

Workspace leases prevent two workers from writing the same file. They do not prevent two workers from making semantically incompatible changes in different files — for example one worker renaming a data model field while another writes code against the old field name.

### 54.2 Semantic reservations

Multi-reservation acquisition MUST be atomic or follow one deterministic total ordering over reservation keys. The runtime MUST maintain a wait-for relation for blocked acquisitions. A cycle is a deadlock finding and MUST invoke `DeadlockDetector`; deterministic victim selection releases the selected reservation set and routes the victim through RecoveryAuthority. Workers MUST NOT resolve reservation cycles by peer negotiation.

A worker must reserve the semantic surfaces it intends to change before mutating them:

> **Schema projection:** `SemanticReservation` is defined in `nirman-schemas.md` §1.19. Owner: BS §54.2.

A `modify` or `delete` reservation conflicts with any other reservation on the same surface. A `read_stable` reservation means the holder has generated code that depends on the surface remaining unchanged.

> **Schema projection:** `SharedSurfaceChangeRequest` is defined in `nirman-schemas.md` §1.77. Owner: BS §54.2.

The shared Android surfaces are single-writer (ADR-225): the version catalog (`libs.versions.toml`), `settings.gradle.kts`, every module build file, `AndroidManifest.xml`, the navigation graph, the dependency-injection graph, the theme, the string resources, and the ProGuard/R8 rules. No swarm worker holds a `modify` reservation on them; a worker that needs a dependency, permission, component, destination, binding, theme token, string, or keep rule files a typed `SharedSurfaceChangeRequest` and continues with its own workspace on the assumption that the request is applied. The reconciliation worker (§26.4, §29.5) is the single writer: it applies requests semantically — a dependency is merged into the catalog by coordinate, a permission by name, a destination by route — never by textual merge, applies them in dependency order, rejects a request that contradicts an applied one with a reason the requesting worker receives, and records every application in the `ConstructionTransaction` that integrates the slice. A slice whose requests were rejected is re-validated against the integrated surfaces before its evidence counts.

### 54.3 Stale-contract invalidation

When a surface changes, every `read_stable` reservation on that surface must be invalidated. Each holder must be notified, its affected work marked unvalidated, and its output revalidated before it may be promoted. Silent acceptance of work built against an invalidated contract is prohibited.

### 54.4 Peer coordination without peer authority

Workers may exchange knowledge artifacts, publish reservations, and request handoffs. Workers must never grant permissions to each other, approve each other's evidence, mark each other's work complete, or override an authority decision. All authority remains with the deterministic runtime, consistent with §33 and §52.

### 54.5 Serialized commit barrier

Parallel proposals must be reconciled through a serialized commit barrier. At the barrier the runtime must verify that every reservation held by the proposing worker is still valid, that no dependent surface changed since generation, and that validation evidence postdates the last relevant surface change. A proposal failing any check is rejected and returned for revalidation, not merged.

### 54.6 Acceptance criteria

Coordination is satisfied only when a fixture with two workers changing interdependent Android code produces either a correct merged result or an explicit rejection with a stale-contract reason, and never a build that compiled per-worker but fails after merge.

## 55. User/Edit Reconciliation

**ContractId:** `CONTRACT.RUNTIME.RECONCILIATION`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.RECONCILIATION` (see §67.8)


No existing section covers concurrent human editing. This section is new and does not overlap §22, §23, or §52, which address worker-to-worker coordination only.

### 55.1 Product requirement

The user may edit project files in Nirman's editor or in an external tool while an autonomous run is active. The runtime must never silently overwrite a user edit, and must never treat a user edit as its own output.

### 55.2 External change detection

The runtime must watch the project tree and classify every observed change as:

| Origin | Meaning | Required behavior |
|---|---|---|
| RUNTIME | Written by an authorized mutation | Continue |
| USER | Written by the user | Reconcile before further mutation of that surface |
| EXTERNAL | Written by another process or tool | Reconcile and record provenance as unknown |
| GENERATED | Produced by a build or toolchain step | Ignore for reconciliation, exclude from context |

Origin classification must come from mutation records and file fingerprints, not from timestamps alone.

### 55.3 Reconciliation behavior

On a USER or EXTERNAL change to a surface the runtime holds a reservation on, the runtime must pause mutation of that surface, re-read the changed file, invalidate affected validation evidence, re-derive whether the active plan is still correct, and either continue with the user's version as the new baseline or surface a decision node when the change contradicts a locked decision.

### 55.4 Prohibited behaviors

The runtime must not revert a user edit to reapply its own version, must not include a user edit in its own completion evidence without revalidation, and must not report a requirement complete on the basis of validation that predates a user edit to the same surface.

### 55.5 Acceptance criteria

Reconciliation is satisfied only when a fixture in which the user edits a Kotlin file mid-run results in the user's content preserved, affected validation re-run, and the final report attributing the change to the user rather than to the runtime.

## 56. Stateful End-to-End Verification

**ContractId:** `CONTRACT.RUNTIME.E2E`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.E2E` (see §67.8)

**ContractId:** `CONTRACT.RUNTIME.EVIDENCE`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.EVIDENCE
- authoritySection: §37
- extendingSection: §56
- extensionType: adds_clauses
- extendedClauses: CLAUSE.E2E.DETERMINISM, CLAUSE.E2E.SEED_PROVENANCE
- nonOverriddenClauses: CLAUSE.EVIDENCE.CLAIM_SEPARATION, CLAUSE.EVIDENCE.FRESHNESS


This section extends §29 (End-to-End Android Generation Contract) and technical architecture §35 (Complete Android Capability Fixture Contract). Those sections require end-to-end validation; this section specifies stateful scenarios, which single-screen validation cannot cover.

### 56.1 The gap addressed

Launching an app and screenshotting the first screen does not prove the app works. A real Android application has authenticated states, persisted data, navigation depth, process death, and configuration changes. Verification must exercise those states.

### 56.2 Scenario contract

> **Schema projection:** `E2EScenario` is defined in `nirman-schemas.md` §1.20. Owner: BS §56.2.

`steps` MUST execute against the installed/launchable Android application on the declared device. An interaction step is an action performed against the running application, not a source-code inspection or model prediction.

`interactionMethod` MUST identify the mechanism used to drive the application, such as Espresso, Compose UI Test, an out-of-process UI-tree driver, accessibility/input injection, or another approved Android device adapter.

`observedState` MUST identify the runtime state observed after the action. An action without an observed postcondition is not behavioral evidence.

A scenario must be deterministic. Non-deterministic scenarios must be marked and must not be used as completion evidence.

Every scenario run begins from the session's `GoldenSnapshot` followed by a fresh install and the scenario's `seedData` (technical architecture §10.3; ADR-225); a run that begins from any other device state is not deterministic evidence.

Scenarios are produced by the runtime, not awaited from a human. After the first successful install, the runtime explores the application into a `ScreenGraph` and `ScenarioSynthesizer` derives an `E2EScenario` for every acceptance criterion and every required class of §56.3 (technical architecture §62.1; ADR-225). A requirement with no executed scenario is not validated: it MUST appear in `uncoveredRequirementIds`, MUST be reported to the planner, and MUST NOT be counted toward completion. Every `steps` entry and every assertion MUST name a `ScreenModel` element identity or observable property (technical architecture §74.2); a step that names screen coordinates only is not a scenario step.

### 56.3 Required scenario classes

| Class | Must verify |
|---|---|
| Cold start | First launch with no data behaves correctly |
| Authenticated flow | Login state reached and persisted across restart |
| Data persistence | Written data survives process death |
| Navigation depth | Deep navigation and back-stack correctness |
| Configuration change | Rotation and theme change preserve state |
| Permission flow | Grant and deny paths both handled |
| Offline behavior | Network-absent path produces defined behavior |
| Process death | System-initiated death and restore |
| Scheduled behavior | Alarms fire at the seeded time; notifications are delivered and observed |

Cold start scenarios verify first launch without data and evaluate Time to Initial Display (TTID) and Time to Full Display (TTFD) via `StartupRegressionTracker` (technical architecture §62.1.2) to detect launch latency regressions. Configuration change, navigation depth, and process death scenarios verify that heap memory growth and Activity destruction do not leak retained instances, monitored by `MemoryLeakDetector` (technical architecture §62.1.3).

### 56.4 Data seeding

Seed data must be created through the application's own data layer or an explicit test fixture, never by asserting state the app never produced. Seed provenance must be recorded so evidence cannot be confused with production behavior. The scenario clock is seeded state too: `SeedDataProvisioner` establishes the clock basis through `seedClock` and records it with seed provenance (technical architecture §62.5), so time-bearing evidence binds to a declared instant rather than the wall clock. After scenario teardown and GoldenSnapshot verification, `TestDataLeakageDetector` (technical architecture §62.5.1) verifies private storage isolation in `/data/data/<package>/` to guarantee synthetic seed data, mock entities, and temporary credentials never survive into persistent storage.

### 56.5 Evidence requirements

Each scenario run MUST produce:
- step execution results;
- action identity and interaction method;
- observed pre-state and post-state where applicable;
- assertion results;
- screenshots at asserted steps;
- UI-hierarchy or equivalent runtime-state evidence where supported;
- Logcat for the run window;
- persisted-state verification where applicable;
- emulator identity;
- installed artifact identity;
- source revision;
- application-state fingerprint;
- clock basis for time-bearing evidence: the seed instant plus advance offsets.

A scenario without executable interaction results and assertion results is not behavioral evidence.

### 56.6 Requirement Coverage Service

> **Schema projection:** `RequirementCoverageReport` is defined in `nirman-schemas.md` §2.100. Owner: BS §56.6.

> **Schema projection:** `ProofSynthesis` is defined in `nirman-schemas.md` §2.105. Owner: BS §56.6.

The runtime provides a deterministic service that maps requirements to scenarios and evidence, computing unproven gaps and synthesizing proof before completion.

**Responsibilities:**

- Maintain a `RequirementToScenario` mapping per `AndroidConstructionContract`
- After ScreenGraph exploration, compute `coveredRequirementIds` and `uncoveredRequirementIds`
- Triggers clarification requests when requirements have zero scenario coverage
- Shows requirement-by-requirement completion status in evidence
- Produces `ProofSynthesis` output: what is proven/unproven/blocked and why

On-demand identification and risk prioritization of coverage gaps across requirements, state-space transitions, and AST source code is provided by `CoverageGapLocator` (TA §53.5.3), while untested control flow graph decision points are identified by `UntestedBranchDetector` (TA §53.5.4). Unresponsive or inert interactive controls during exploration are identified by `DeadControlDetector` (TA §62.1.1), while visual pathologies such as unrendered or blank viewports are caught by `BlankScreenDetector` (TA §73.5.2) before preview promotion.

### 56.7 Testing-strength requirements

Every completion-relevant E2EScenario MUST be evaluated across five dimensions:

1. behavioral correctness — required actions produce the required observed states;
2. state-transition coverage — required states and transitions are exercised;
3. resilience correctness — declared faults are injected and recovery is observed;
4. regression safety — repaired behavior and previously passing behavior are re-executed;
5. negative proof — invalid, stale, contradictory, missing, or mismatched evidence MUST prevent completion.

A passing happy-path scenario alone MUST NOT establish completion when the requirement has applicable state-transition, failure, persistence, permission, lifecycle, or recovery dimensions.

A repaired failure MUST retain the original failing scenario identity and execute that same scenario again from its deterministic starting state before the repair can be considered validated.

For applicable requirements, the runtime MUST derive and execute invariant or metamorphic checks, including persistence-after-restart, rotation/state preservation, offline/online convergence, idempotent repeated actions, and repair-without-regression. A metamorphic relation passes only when both the source execution and transformed execution produce the declared invariant.

Stateful verification is satisfied only when every functional requirement maps to at least one deterministic scenario, and when a requirement cannot be marked complete while its scenario is missing, skipped, or non-deterministic.

A model claim, source inspection, successful compilation, static screenshot, or predicted UI state MUST NOT satisfy a behavioral acceptance condition when that condition is executable on the Android runtime.

### 56.8 Per-stack UI validation framework binding

Each technology composition the resolver may select MUST declare its UI validation binding: Android Views → Espresso; Jetpack Compose → Compose UI Test; native Android mixed View/Compose surfaces → both applicable bindings (ADR-257). The binding is part of `AndroidTechnologyPlan` and MUST be resolved when the technology is resolved, not at test time. A composition with no declared binding MUST report `CAP.ANDROID.E2E_VERIFY` as `UNAVAILABLE` for that composition rather than silently downgrading to screenshot comparison. Test execution MUST route through `AndroidDeviceAdapter` per CLAUSE.PREVIEW_SYNC.ADAPTER_BOUND; the technology adapter MUST NOT execute it. Results enter the evidence chain as an `Observation`; a passing test is evidence, never an independent completion decision. A test MUST NOT be weakened, skipped, or deleted to reach a passing state.

## 57. Advanced Verification Architecture

**ContractId:** `CONTRACT.RUNTIME.VERIFICATION`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.VERIFICATION` (see §67.8)

**ContractId:** `CONTRACT.RUNTIME.EVIDENCE`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.EVIDENCE
- authoritySection: §37
- extendingSection: §57
- extensionType: adds_clauses
- extendedClauses: CLAUSE.VERIFY.IN_LOOP, CLAUSE.VERIFY.ASSERTION_ORDER, CLAUSE.VERIFY.NON_VACUITY
- nonOverriddenClauses: CLAUSE.EVIDENCE.CLAIM_SEPARATION, CLAUSE.EVIDENCE.FRESHNESS


This section extends §47 (Integrated Android Workflow and Quality Intelligence) and §52.10 (ValidationPlanner). Those remain the authority on validation selection. This section adds verification methods that execution-based testing alone does not provide.

### 57.1 Static analysis inside the loop

Static analysis must run inside the generation loop, not as a terminal gate. After each structured mutation the runtime must run compiler diagnostics, lint, and null-safety and type checks on the affected surface before proceeding to the next mutation. A mutation that introduces a new diagnostic must be repaired or reverted before dependent work continues.

### 57.2 Incremental compilation gate

The runtime must compile incrementally at mutation granularity rather than only at task completion. A worker must not accumulate multiple unverified mutations when incremental compilation is available for the affected module.

### 57.3 Test-before-code

For any requirement with observable behavior, the runtime must define the assertion before generating the implementation. The assertion must be recorded, must fail before implementation, and must pass after. An assertion authored after a passing implementation must be marked as `post_hoc` and carries lower evidence weight.

### 57.4 Verification method matrix

Performance measurement is owned by technical architecture §69.7 and screenshot comparison enters through the technical architecture §10.4 pipeline; the matrix records the methods, not the owners.

| Method | Applies to | Evidence produced |
|---|---|---|
| Compiler diagnostics | Every mutation | Diagnostic set |
| Lint and static rules | Every mutation | Rule violations |
| Unit assertions | Logic and data transformation | Assertion results |
| Instrumentation scenarios | UI and stateful behavior | Scenario results per §56 |
| Screenshot comparison | Visual requirements | Image diff with threshold |
| Mutation probing | Critical logic | Whether assertions detect injected faults |
| Property probing | Input-domain logic | Counterexamples or pass |
| Performance measurement | Non-functional requirements | Measured metrics |

### 57.5 Assertion quality requirement

Assertions that cannot fail are not evidence. For critical logic the runtime must confirm that the assertion set detects at least one injected fault. An assertion set that passes against a deliberately broken implementation must be rejected as vacuous.

Static assertion quality and vacuity analysis is performed by `AssertionStrengthAnalyzer` (TA §53.5.6), while non-deterministic timing and concurrency hazards are detected by `FlakyTestSignatureDetector` (TA §53.5.7). In-project test double contract fidelity is verified by `MockAndStubBoundaryAnalyzer` (TA §53.5.9), and redundant or subsumed tests are detected by `RedundantTestDetector` (TA §53.5.11).

### 57.6 Acceptance criteria

Advanced verification is satisfied only when no mutation advances with an unresolved new diagnostic, when behavioral requirements have assertions authored before implementation, when critical-logic assertion sets are proven non-vacuous, and when the verification gate enforces mandatory negative proof and differential regression:

- Old passing scenarios rerun after repair;
- Evidence from another revision/artifact/device is rejected;
- Vacuous assertions are rejected;
- Flaky outcomes become FLAKY, never PASS.

### 57.7 Property probing inside the loop

For requirements whose assertions carry input domains, the runtime must exercise the domain with seeded bounded generation. Any input that violates an asserted property is a counterexample: it is recorded with the failing input and the seed, and it is a defect, not noise. A property probe passes only when generation within the declared bound and seed yields no counterexample. The bound and seed are part of the verification record, so a passing probe replays exactly (technical architecture §62.4).

### 57.8 Code coverage measurement rules

Code coverage for generated Android applications is measured using Kover (`kotlinx-kover`) integrated into the canonical Android Gradle toolchain lock (technical architecture §73.18). Coverage measurement follows these rules:
1. *Line and branch coverage:* The test execution engine records statement, line, and branch coverage per Gradle module and source set, bound strictly to the `projectRevision` of the executed tests.
2. *Informational default:* Code coverage is by default an informational verification metric; low coverage does not unilaterally fail a build unless the active `AndroidConstructionContract` or project policy defines an explicit coverage floor.
3. *Critic citation:* The Critic Worker and Test and QA Worker cite measured coverage percentages when assessing verification thoroughness, or explicitly report unassessed modules if test execution skips coverage collection.
4. *Non-vacuity precedence:* Measured code coverage never substitutes for assertion quality or metamorphic non-vacuity (§57.5); high line coverage with hollow or tautological assertions remains a test-strength failure.

## 58. Adversarial Security and Supply-Chain Verification

**ContractId:** `CONTRACT.RUNTIME.SUPPLY_CHAIN`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.SUPPLY_CHAIN` (see §67.8)


This section extends §10 (Security and Trust Model) and §36 (Execution Isolation and Sandbox Boundaries). Those remain the authority on host isolation and permissions. This section adds verification of the generated application and its dependencies.

### 58.1 Two distinct security surfaces

| Surface | Threat | Authority |
|---|---|---|
| Host runtime | Nirman itself executing untrusted model output | §11, §36 |
| Generated application | The produced Android app being insecure | This section |
| Dependency supply chain | Malicious or vulnerable third-party packages | This section |

The existing sections protect the host. They do not verify that the generated app is secure. Both are required.

### 58.2 Generated-application security checks

Before packaging, the runtime must verify the generated application for hardcoded secrets and API keys, insecure network configuration including cleartext traffic, exported components without permission guards, insecure data storage of sensitive values, unsafe WebView configuration, unguarded intent handling, over-broad permission requests, debuggable release configuration, and missing certificate handling for pinned endpoints.

The `AndroidSecurityIntelligenceService` aggregate (TA §70.1; TA §70.3) implements these checks through three coordinated components: `AppSecurityScanner` performs the enumerated checks above and applies deterministic exploit-pattern matching against known Android attack patterns; `SecurityRiskScorer` aggregates findings by severity into a structured risk score bound to the artifact revision; and `SecurityAuditGenerator` produces a security audit report artifact covering all finding dispositions, risk score, SBOM completeness, and artifact provenance before promotion. Every finding must reach `FindingDispositionStore` as blocking or accepted-with-reason (§58.5); a finding must never be silently dropped. `ProvenanceRecorder` remains the provenance gate inside `ArtifactAuthority`'s promotion.

### 58.2b Pre-generation Threat Sketch

Before generating code for security-sensitive project archetypes (e.g. applications handling credentials, payments, health data, cryptography, external network APIs, or exported Android components), the `Security Worker` MUST synthesize a structured `AndroidThreatSketch`.

The `AndroidThreatSketch` models:
1. *Attack surfaces & entry points:* Exported Activities, BroadcastReceivers with intent-filters, custom URI schemes, deep link parameters, dynamic content providers, and network endpoints.
2. *Trust boundaries:* Transitions between untrusted input (network payloads, intent extras, QR codes) and sensitive sinks (Keystore, Room database, system APIs).
3. *Abuse cases:* Replay attacks, token theft, intent spoofing, SQL injection, path traversal, and malicious deep link navigation.
4. *Negative verification scenarios:* Directly derives negative E2E scenarios (`NegativeE2EScenario`) executed during emulator validation to verify that hostile inputs are rejected.

### 58.3 Dependency verification

Every declared dependency must be resolved to an exact version with an integrity hash. The runtime must reject a dependency that cannot be resolved reproducibly, that resolves to a different artifact than previously recorded, or whose name closely resembles a known package in a way consistent with substitution attacks. `DependencyIntelligenceService` (TA §53.8.1) is the typed query coordination facade that provides kernel workers and IPC command handlers with unified access to dependency verification status, substitution detection results, SBOM completeness, and finding dispositions.

### 58.4 Artifact provenance and SBOM

Every produced APK artifact, or AAB artifact when the active PackagingProfile requires `APK_AND_AAB`, must have a software bill of materials recording every dependency with version and integrity hash, the toolchain versions used, the source revision, the signing identity class, and the checksum of the produced artifact. An artifact without a complete SBOM must not be promoted as a deliverable.

### 58.5 Findings are blocking or declared

A security finding must either block packaging or be explicitly recorded as an accepted risk with a reason. A finding must never be silently dropped, and the final report must list all findings and their dispositions.

### 58.6 Acceptance criteria

Supply-chain verification is satisfied only when a fixture containing a deliberately hardcoded secret and an unpinned dependency is blocked before packaging, and when every promoted artifact has a reproducible SBOM.

## 59. Android Emulator Scenario Coordination

**ContractId:** `CONTRACT.RUNTIME.DEVICE_MATRIX`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.DEVICE_MATRIX` (see §67.8)

**ContractId:** `CONTRACT.RUNTIME.E2E`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.E2E
- authoritySection: §56
- extendingSection: §59
- extensionType: adds_verification
- extendedClauses: CLAUSE.DEVICE.PRIMARY_REQUIRED
- nonOverriddenClauses: CLAUSE.E2E.DETERMINISM, CLAUSE.E2E.SEED_PROVENANCE


This section extends §9 (Local Execution and Environment Management) and the §51.1 Android toolchain row. Those remain the authority on toolchain and device health. This section adds scenario execution across an emulator profile matrix.

### 59.1 Product requirement

An Android application that works on one emulator profile is not fully verified. Behavior can vary by API level, screen size, density, form factor, ABI, orientation, permissions, and emulator configuration. Verification must state which emulator profiles were covered and which were not.

### 59.2 Device matrix declaration

> **Schema projection:** `DeviceMatrixEntry` is defined in `nirman-schemas.md` §1.21. Owner: BS §59.2.

The primary emulator profile must be available for a run to proceed. Unavailable secondary emulator profiles produce a declared coverage gap, not a silent pass. Entries classify as `available`, `unavailable`, or `user_required`: `user_required` means runnable only after a user-side action the runtime cannot take itself.

### 59.3 Scenario distribution

Scenarios from §56 must be distributed across the matrix. The runtime must record, per scenario and per emulator profile, whether the scenario ran, passed, failed, or was skipped with a reason. A pass on the primary emulator profile with skips elsewhere must be reported as partial coverage.

### 59.4 Divergence handling

When the same scenario passes on one emulator profile and fails on another, the runtime must treat the divergence as a defect, not as emulator noise, and must record the divergence with both emulator profiles before attempting repair.

### 59.5 Capability status integration

Multi-emulator-profile coverage must be reported through the capability status vocabulary of §5.6. A capability verified only on the primary emulator profile is `SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS`, not `SUPPORTED`.

### 59.6 Acceptance criteria

Multi-emulator-profile coordination is satisfied only when the final report states per-emulator-profile scenario outcomes, when emulator-profile unavailability produces a declared gap rather than an implicit pass, and when an emulator-profile-specific failure is recorded as a defect.

## 60. External Event Trigger Gateway

**ContractId:** `CONTRACT.RUNTIME.TRIGGER`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.TRIGGER` (see §67.8)


This section extends §27 (Product Requirements for Goal-Based and Persistent Autonomy) and its §27.5 scheduling material. Scheduling covers time-based initiation; this section covers externally originated initiation.

### 60.1 Product requirement

A long-running project may need work initiated by an external event rather than by a user sitting at the application. Any such path must be authenticated, bounded, and auditable, and must never widen the permission surface.

### 60.2 Trigger contract

> **Schema projection:** `ExternalTrigger` is defined in `nirman-schemas.md` §1.22. Owner: BS §60.2.

### 60.3 Authority constraints

An external trigger may only request work. It may never grant permissions, raise the permission ceiling, approve a decision node, bypass a policy gate, or promote an artifact. A trigger whose requested goal exceeds its permission ceiling must be rejected and recorded.

### 60.4 Default posture

External network-originated triggers must be disabled by default. Enabling one must be an explicit user action recorded in the decision trace with the authentication method and permission ceiling stated.

### 60.5 Auditability

Every trigger firing must record the source, authentication result, requested goal, admission decision, and resulting task identifier. A trigger that fires without an audit record is a defect.

### 60.6 Acceptance criteria

The trigger gateway is satisfied only when a disabled trigger cannot start work, when an over-scoped trigger request is rejected with a recorded reason, and when every admitted trigger produces a task traceable to its originating event.

## 61. Runtime Directives and Live Operational Control

**ContractId:** `CONTRACT.RUNTIME.DIRECTIVE`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.DIRECTIVE` (see §67.8)


This section extends §26 and §27 (implementation-level and goal-based autonomy requirements) and §52.12 (cancellation and pause/resume). Those remain the authority on lifecycle transitions. This section adds mid-run steering without restart.

### 61.1 Product requirement

During a long-horizon run the user must be able to change direction without discarding validated work. Restarting a multi-hour Android build to correct one instruction is unacceptable.

### 61.2 Directive contract

> **Schema projection:** `RuntimeDirective` is defined in `nirman-schemas.md` §1.23. Owner: BS §61.2.

### 61.3 Application semantics

A directive takes effect at the next kernel decision point, not mid-mutation. The runtime must acknowledge the directive, record it as an active constraint per §53.2, re-ground context per §53.8, and recompile the plan when the directive invalidates it.

### 61.4 Directive precedence

A user directive outranks a model plan and a learned preference. A user directive may not override a policy gate, a permission ceiling, an evidence requirement, or a safety boundary. A directive requesting prohibited behavior must be rejected with a stated reason.

### 61.5 Work preservation

Applying a directive must preserve validated work that the directive does not invalidate. The runtime must state which completed work remains valid, which becomes unvalidated, and which is abandoned.

### 61.6 Acceptance criteria

Runtime directives are satisfied only when a directive issued mid-run changes subsequent behavior without a restart, when it appears as an active constraint in later context packages, and when the run reports exactly which prior work survived.

## 62. Regression Localization

**ContractId:** `CONTRACT.RUNTIME.LOCALIZATION`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.LOCALIZATION` (see §67.8)


This section extends §52.10 (mutation and regression intelligence) and §47 (quality intelligence). Those predict which validation to run. This section specifies identifying the cause after a regression is observed.

### 62.1 Product requirement

When something that previously passed now fails, the runtime must identify the causing change rather than regenerate broadly. Broad regeneration destroys validated work and hides the defect.

### 62.2 Localization inputs

> **Schema projection:** `RegressionCase` is defined in `nirman-schemas.md` §1.24. Owner: BS §62.2.

### 62.3 Localization order

The runtime must attempt localization in increasing cost order: first the impact graph to find mutations touching the failing surface, then historical correlation with known failure signatures, then revision bisection using the recorded checkpoint sequence. Bisection must reuse existing checkpoints rather than rebuilding from scratch when checkpoints are available.

### 62.4 Repair constraint and reproduce-first gate

Repair must target the identified cause. When localization fails to identify a cause, the runtime must record an unlocalized regression and escalate to the planner rather than rewriting unrelated code. Rewriting code outside the identified cause surface is prohibited without a recorded reason.

For user-reported defects ingested via `BugReportReproConverter` (technical architecture §44.3.3) or chat feedback, the runtime MUST enforce a **reproduce-first gate**:
1. The bug report is converted into an executable candidate `ReproScenario` (extending `E2EScenario`, technical architecture §62.1).
2. The runtime must execute the `ReproScenario` on the current project revision and verify that it deterministically FAILS (`REPRO_CONFIRMED`). A repair transaction is forbidden from opening if the reproduction scenario passes on the unpatched codebase.
3. The repair patch is applied via `ConstructionTransaction`.
4. The runtime executes the `ReproScenario` and verifies it now PASSES, while all previously green test scenarios continue to pass without regression.

### 62.5 Failure signature learning

Each localized regression must produce a failure signature linking the symptom, the cause class, and the successful repair, written to memory as a FAILURE record per §53.2 so later occurrences are localized faster.

### 62.6 Acceptance criteria

Regression localization is satisfied only when an injected regression in a fixture is localized to the causing mutation, when repair is confined to the identified cause, and when an unlocalized regression escalates instead of triggering broad regeneration.

## 63. Agent Runtime Debugger

**ContractId:** `CONTRACT.RUNTIME.DEBUGGER`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.DEBUGGER` (see §67.8)


This section extends §49 (Private Internal Reasoning and Visible Structured Reasoning Stream) and §52.11 (trajectory replay). Those cover user-facing streaming and replay. This section adds operator-grade inspection of a live run.

### 63.1 Product requirement

When an autonomous run behaves wrongly, the user must be able to inspect why without reading private chain-of-thought and without stopping the run.

### 63.2 Inspectable state

The debugger must expose, for any live or completed run: the kernel state machine position, the active plan and its revision, the active constraints and locked decisions, the current context package manifest, the pending and completed tool calls with results, held reservations and leases, the evidence ledger for the current task, the recovery ladder position, and the resource reservations in effect.

### 63.3 Privacy boundary

The debugger exposes structured runtime state, tool inputs and outputs, and decision records. It must not expose private model reasoning tokens. This preserves the §49 boundary while making the runtime diagnosable.

### 63.4 Inspection operations

| Operation | Effect |
|---|---|
| Snapshot | Capture full inspectable state at a point in time |
| Step boundary pause | Pause at the next kernel decision point |
| Surface trace | Show every mutation and validation touching one surface |
| Decision trace | Show why a plan step was selected, with cited evidence |
| Evidence gap query | List requirements lacking evidence and the missing kind |

### 63.5 Read-only default

Debugger operations must be read-only except for explicit pause and resume. Inspection must never mutate project files, alter evidence, or change authority decisions.

### 63.6 Acceptance criteria

The debugger is satisfied only when a live run can be snapshotted and paused at a decision boundary, when the reason for a specific mutation can be traced to a cited requirement and decision, and when inspection produces no project mutation.

## 64. Historical Resource Profiling

**ContractId:** `CONTRACT.RUNTIME.PROFILING`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.PROFILING` (see §67.8)


This section extends §52.12 backpressure and resource reservation. That section reserves scarce capacity. This section supplies the historical measurements that make reservation and estimation accurate.

### 64.1 Product requirement

The runtime must predict from measured history rather than guess. Gradle builds, emulator boots, instrumentation runs, and provider calls have measurable resource execution profiles that determine whether a plan is feasible on the current host.

### 64.2 Profile record

> **Schema projection:** `ResourceProfile` is defined in `nirman-schemas.md` §1.25. Owner: BS §64.2.

Profiles are keyed by project and host fingerprint because the same operation costs differently on different projects and machines.

### 64.3 Planning use

Before committing to a plan the runtime must derive the plan's `ResourceExecutionProfile` (TA §69.3) — expected CPU, memory, disk, emulator slots, concurrency, build pressure, and observed duration, with confidence and sample counts — from profiles and compare it against available host capacity and any user-declared time bound. The profile describes physical execution demand only; it carries no token, request, or monetary field (§72). When the estimate exceeds capacity the runtime must reduce scope, sequence work differently, or surface the constraint. It must not begin work it can predict will exhaust the host.

### 64.4 Honest estimation

Estimates must be labeled as estimates with sample counts. An operation class with fewer than a defined minimum of samples must be reported as unprofiled rather than given a fabricated estimate.

### 64.5 Degradation detection

A sustained increase in an operation's duration or failure rate relative to its profile must raise a host or project health signal, since it commonly indicates disk pressure, a corrupted cache, or a degraded emulator.

### 64.6 Acceptance criteria

Resource profiling is satisfied only when repeated fixture runs produce stable profiles, when an over-capacity plan is reduced or declared before execution, and when unprofiled operations are reported as unprofiled rather than estimated.

## 65. Speculative Candidate Branching

**ContractId:** `CONTRACT.RUNTIME.SPECULATION`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.SPECULATION` (see §67.8)


This section extends §29 and §30 self-improvement and candidate-promotion material, and §52.11 simulation. Those cover promoting a validated candidate. This section specifies producing competing candidates safely.

### 65.1 Product requirement

For high-uncertainty work the runtime may attempt more than one approach and keep the one that validates best. This must never double-write the workspace or produce ambiguous evidence.

### 65.2 Candidate branch contract

> **Schema projection:** `CandidateBranch` is defined in `nirman-schemas.md` §1.26. Owner: BS §65.2.

Every candidate must run in an isolated workspace with its own revision lineage. Candidates must never share a working tree.

### 65.3 Admission conditions

Speculative branching is permitted only when the task has a declared uncertainty, when host capacity per §64 allows the additional cost, and when the candidates are comparable by an objective validation metric. Otherwise the runtime must execute a single approach.

### 65.4 Selection rules

Selection must be decided by validation evidence, not by model preference. Candidates must be compared on identical validation plans. When candidates tie or all fail, the runtime must record the outcome and escalate rather than selecting arbitrarily.

### 65.5 Discard hygiene

Losing candidates must be discarded from the deliverable path while their evidence and failure signatures are retained in memory per §53.2. A losing candidate's code must never appear in the promoted artifact, and a losing candidate's validation must never be cited as completion evidence.

### 65.6 Acceptance criteria

Speculative branching is satisfied only when parallel candidates leave the primary workspace untouched, when the winner is selected by identical validation evidence, and when discarded candidates contribute learning without contributing code.


## 66. Agent Reasoning, Capability Selection, and Delegation Contract

**ContractId:** `CONTRACT.RUNTIME.REASONING`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.REASONING` (see BS §67.8)

**ContractId:** `CONTRACT.RUNTIME.AUTHORITY`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.AUTHORITY
- authoritySection: §33
- extendingSection: §66
- extensionType: adds_clauses
- extendedClauses: CLAUSE.REASONING.ARTIFACT_ONLY, CLAUSE.REASONING.NO_AUTHORITY, CLAUSE.REASONING.AGENT_INVOCATION, CLAUSE.REASONING.CHILD_CAPABILITY_CEILING, CLAUSE.REASONING.CHILD_RESOURCE_CEILING, CLAUSE.REASONING.HYPOTHESIS_EVIDENCE, CLAUSE.REASONING.MODE_WITHIN_POLICY
- nonOverriddenClauses: CLAUSE.AUTHORITY.MODEL_PROPOSES, CLAUSE.AUTHORITY.NO_SELF_ELEVATION

This section extends §33 (authority) and §52 (Core Agent Execution Kernel and Autonomous Loop Contract). §33 remains the authority on who decides. §52 remains the authority on the execution loop. This section adds the reasoning cycle that drives that loop, the rule that every autonomous capability is agent-invocable, and the constraints that bound recursive delegation. It defines no second execution loop.

### 66.1 The gap addressed

The runtime has an execution loop, skills, workers, swarms, and evidence authorities. What it lacks is a contract for how the agent decides what to do next: how a goal becomes hypotheses, how hypotheses become a selected strategy, how a strategy becomes a capability invocation, and how the observed result revises the plan.

Without that contract, capability invocation defaults to whatever the user interface exposes, and the agent becomes a text generator wired to buttons rather than an autonomous engineer.

### 66.2 Private reasoning boundary

Private reasoning may be used for understanding, constraint identification, hypothesis generation, strategy comparison, risk prediction, diagnosis, and self-critique. Verbatim private reasoning is never persisted, never exposed, never replayed, and never cited as evidence or authority. This preserves the boundary established in §49 and extends it with what the runtime does retain.

What the runtime retains is a structured reasoning artifact:

> **Schema projection:** `ReasoningArtifact` is defined in `nirman-schemas.md` §1.27. Owner: BS §66.2.

`selectionBasis` must cite evidence, constraints, or prior failure signatures. It must not contain reasoning prose offered as its own justification. An artifact whose `selectionBasis` cites nothing is not admissible.

### 66.3 The reasoning cycle

The cycle is a state machine driven by, and subordinate to, the kernel loop of §52:

```text
OBSERVE      -> read current state, evidence, and constraints
UNDERSTAND   -> re-ground against goal, constraints, locked decisions (§53.8)
HYPOTHESIZE  -> generate candidate explanations or approaches
STRATEGIZE   -> generate and compare alternatives
SELECT       -> choose a strategy and emit a ReasoningArtifact
AUTHORIZE    -> submit the proposed action to the deterministic authorities
EXECUTE      -> invoke the granted capability
OBSERVE      -> collect results and evidence
REFLECT      -> compare expected against actual, classify the outcome
UPDATE       -> revise hypotheses, memory, and plan
DECIDE       -> continue | repair | replan | delegate | branch | terminate
```

`AUTHORIZE` is not a formality. The cycle cannot transition from `SELECT` to `EXECUTE` without an authority grant, and a denied action returns to `STRATEGIZE` with the denial recorded as a constraint.

### 66.4 Termination states

A cycle terminates in exactly one of:

| State | Meaning |
|---|---|
| COMPLETED | The objective is satisfied with evidence of an applicable kind |
| BLOCKED | A prerequisite is unavailable and no strategy can proceed |
| WAITING | Progress requires a user decision or an external dependency |
| RECOVERED | The original strategy failed and a later strategy succeeded |
| SAFELY_FAILED | No strategy succeeded; state is consistent and the failure is recorded |
| ESCALATED | The runtime cannot decide and requires a human decision node |

`SAFELY_FAILED` is a legitimate terminal state and must never be reported as completion. A cycle that stops without recording one of these states is a defect.

### 66.5 Reflection record

Every executed action produces a reflection record before the next cycle begins:

> **Schema projection:** `ReflectionRecord` is defined in `nirman-schemas.md` §1.28. Owner: BS §66.5.

`UNKNOWN` must be recorded when the result cannot be determined from evidence. Recording `SUCCESS` without an evidence reference is prohibited by §37.

### 66.6 Hypothesis lifecycle

Failure handling is hypothesis-driven rather than retry-driven:

```text
CREATED -> TESTED -> SUPPORTED
                  -> REJECTED
                  -> SUPERSEDED
```

> **Schema projection:** `Hypothesis` is defined in `nirman-schemas.md` §1.29. Owner: BS §66.6.

A rejected hypothesis must be recorded with its refuting evidence, not discarded. Rejection is a durable structured record and feeds the failure signatures of §62.5. The runtime must not retest a rejected hypothesis on the same evidence, and must not attempt an untargeted repair while an untested discriminating test remains available.

### 66.7 Agent-invocable capabilities

Every autonomous capability is invocable by the agent through the capability layer. The user interface may request goals, issue directives per §61, and observe the reasoning stream, but it is not the owner or trigger of any capability.

> **Schema projection:** `CapabilityInvocation` is defined in `nirman-schemas.md` §1.30. Owner: BS §66.7.

The set of capabilities is discoverable at runtime rather than hardcoded into the agent. The agent may query available capabilities for an objective and receive those the current environment and policy permit, so a newly installed skill or tool becomes usable without changing the agent.

Discovery reports capability availability using the environment capability vocabulary of §79.4 — `AVAILABLE | REPAIRABLE | USER_REQUIRED | UNAVAILABLE` — which is the value set `CapabilityDescriptor.availability` (nirman-schemas.md §2.61) carries. §5.6's capability status values describe implementation maturity, not availability, and a descriptor never reports one in place of the other. Discovery grants nothing: an invocation still passes through the policy engine, and a capability reported as available may still be denied.

### 66.8 Recursive delegation ceilings

An agent may instantiate a child agent. Delegation never widens authority:

> **Schema projection:** `DelegationGrant` is defined in `nirman-schemas.md` §1.31. Owner: BS §66.8.

Two invariants bind every grant:

```text
ChildCapabilityCeiling     ⊆  ParentCapabilityCeiling
ChildResourceRequirements  ⊆  ParentAdmissibleResourceCapacity
```

These are restrictions on delegation, not grants of permission. A child may hold strictly less than its parent and never more, and the aggregate outstanding child resource reservations may never exceed the parent's admissible resource capacity. `resourceRequirements` are physical (CPU, memory, disk, processes, emulator slots, workspace I/O, concurrency) and are evaluated by runtime resource integrity (§72); `executionTimeout` is a liveness bound for a hung child, not an AI-usage or goal-duration budget. A delegation request violating either invariant is denied and recorded.

Depth and fan-out are bounded. A grant exceeding `maxDepth`, exceeding the configured child limit, or requesting a workspace outside the parent's scope is denied.

### 66.9 Swarm evolution

A swarm is a live execution graph the agent may revise, not a fixed job queue. On observing that a worker is blocked, has finished, or has produced a conflicting result, the agent may propose spawning a Diagnostic Worker, cancelling obsolete work, adding a dependency edge, rerouting a task, or adjusting a resource reservation.

Every such revision is a proposal subject to the same authority path as any other action, and every reservation change respects the reservation contract of §54 and the backpressure controls of §52.12. Cross-worker review may inform reconciliation but never substitutes for evidence: one worker's approval of another's output is not evidence, per §54.4.

### 66.10 Execution strategy selection

The agent selects the execution strategy for a goal, within policy. These are kernel-internal strategies inside the one Autonomous-build mode (§23.3; ADR-226), not user-visible modes:

| Strategy | Applies when |
|---|---|
| INTERACTIVE | The user is present and iterating |
| BACKGROUND | Work proceeds without attention but is bounded |
| LONG_HORIZON | Work spans sessions and requires durable continuation |
| DEEP_EXECUTION | Many iterations with repeated validation are required |
| SWARM | Independent parallel workstreams are decomposable |
| UNATTENDED | No user is present; decisions are recorded and independent work continues (§69.11) |
| RECOVERY | The runtime is repairing a failed or interrupted state |
| VERIFICATION | Only validation and evidence collection remain |

Strategy selection is a proposal. It never raises a permission ceiling, never suppresses an evidence requirement, and never converts a decision node into an assumption. Under `UNATTENDED` a required decision is never guessed: it is recorded as a `ClarificationRecord` or a `USER_REQUIRED` decision on the requirement it governs, and every requirement that does not depend on it continues (§29.4, §69.11; ADR-226) — the strategy never produces a waiting goal.

### 66.11 Acceptance criteria

The reasoning contract is satisfied only when a goal produces a recorded reasoning artifact with a cited selection basis before any mutation; when no verbatim private reasoning is persisted; when every executed action produces a reflection record; when a rejected hypothesis is retained with refuting evidence and not retested on the same evidence; when a capability invocation denied by policy returns to strategy selection with the denial recorded; when a delegation violating either ceiling invariant is denied; when a swarm revision passes the same authority path as any other action; and when every cycle terminates in exactly one declared termination state.

## 67. Runtime Safety, Consistency, and Documentation Coverage Contract

**ContractId:** `CONTRACT.RUNTIME.INVARIANTS`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.INVARIANTS` (see §67.8)

**ContractId:** `CONTRACT.RUNTIME.AUTHORITY`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.AUTHORITY
- authoritySection: §33
- extendingSection: §67
- extensionType: adds_verification
- extendedClauses: CLAUSE.INVARIANT.LEDGER_VERIFIABLE
- nonOverriddenClauses: CLAUSE.AUTHORITY.MODEL_PROPOSES, CLAUSE.AUTHORITY.NO_SELF_ELEVATION

**ContractId:** `CONTRACT.RUNTIME.EVIDENCE`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.EVIDENCE
- authoritySection: §37
- extendingSection: §67
- extensionType: adds_verification
- extendedClauses: none
- nonOverriddenClauses: CLAUSE.EVIDENCE.CLAIM_SEPARATION, CLAUSE.EVIDENCE.FRESHNESS


This section defines the invariants that must hold across every preceding section and the documentation coverage gate that governs this document set. It is the certification authority for this specification: every other section, including any added after it, is subject to the invariants of §67.1 and the coverage chain of §67.3.

This section is not the last section by position. Sections added after it extend the contracts it certifies and must register in §67.8, declare their clauses in §67.12, and resolve a complete chain in §67.15. Certification authority does not depend on document order.

### 67.1 Runtime invariants

The following invariants must hold at every point in every run. Any violation is a defect, not a degraded mode.

| Invariant | Statement |
|---|---|
| Authority | The model proposes; deterministic authorities decide mutation, permission, lifecycle, evidence, recovery, and promotion |
| Evidence | No requirement is complete without an evidence record of an applicable kind |
| Provenance | Every mutation is attributable to a worker, a task, and a requirement |
| Reservation | No mutation occurs on a surface without a valid reservation |
| Freshness | No completion evidence predates the last change to the surface it validates |
| Constraint | No active constraint or locked decision is contradicted by a later action |
| Isolation | No project memory crosses a project boundary in identifiable form |
| Honesty | Estimated, simulated, seeded, and unprofiled values are labeled as such |
| Recoverability | Every interrupted run resumes from durable state without re-asking settled questions |
| Ceiling | No component raises its own permission ceiling |

### 67.2 Invariant verification

Invariants must be verifiable from the event ledger, not asserted in prose. The runtime must provide an invariant check that replays a completed session's ledger and reports any violation with the violating event. A release whose certification fixture produces an invariant violation must not be promoted.

### 67.3 Documentation coverage contract

Every capability in this document set must have a complete traceability chain. The chain is:

Capability → Requirement → Build-spec contract → Architecture contract → Schema or state machine → Authority → Persistence → Failure and recovery → ADR → Milestone → Acceptance test → Evidence

### 67.4 Coverage edge definitions

| Edge | Satisfied when |
|---|---|
| Capability → Requirement | The capability is stated as a numbered requirement, not implied |
| Requirement → Build-spec contract | A section of this document defines the required behavior |
| → Architecture contract | The technical architecture defines the component that implements it |
| → Schema or state machine | A typed record or explicit state machine exists, including the adapter operation contracts (`AndroidTechnologyAdapter`, `AndroidDeviceAdapter`, `AndroidBuildAdapter`) and the deterministic preview-mode resolver (`PreviewModeResolverInput`, `PreviewModeResolverOutput`) where preview sync depends on them |
| → Authority | The deciding authority is named |
| → Persistence | What is stored, where, and its retention is stated |
| → Failure and recovery | The failure modes and recovery behavior are stated |
| → ADR | A decision record states what was locked and why |
| → Milestone | A development milestone sequences the implementation |
| → Acceptance test | A named test or fixture proves the behavior |
| → Evidence | The test produces a durable evidence artifact |

### 67.5 Defect rule

Any missing edge in the chain is a documentation defect. A missing edge must be recorded and resolved; it must not be interpreted as out of scope, deferred by omission, or resolved by asserting that the capability is obvious. A capability with a missing edge may not be reported as `SUPPORTED` under §5.6.

### 67.6 Documentation certification

This document set is certified only when every capability in the §5.6 coverage matrix resolves to a complete twelve-edge chain, when no section defines a contract that contradicts another section, when every referenced schema exists in the technical architecture, when every ADR referenced by a section exists in the decision log, and when every milestone referenced by a section exists in the development plan.

### 67.7 Contract authority rules

Precedence is not resolved by reading. Every normative contract in this document set has exactly one registered authoritative definition, identified by a stable `ContractId`. All other sections that speak to that contract are extensions and must declare themselves as such. This section states the rules; the `ContractId` values those rules govern are registered in the §67.8 Contract Authority Registry.

Each extension must declare:

> **Schema projection:** `ExtensionDeclaration` is defined in `nirman-schemas.md` §1.32. Owner: BS §67.7.

The following rules are binding and are verified mechanically, not by inspection:

| Rule | Statement |
|---|---|
| Single authority | A `ContractId` has exactly one authoritative section. Two sections claiming authority over the same `ContractId` is a certification failure. |
| Declared extension | A section addressing a registered contract without declaring `contractId` and `authoritySection` is a certification failure. |
| Acyclicity | Authority and extension relationships must form a directed acyclic graph. Any cycle is a certification failure. |
| No silent override | An extension may add clauses, schemas, components, and verification. It may not redefine an authoritative clause. |
| Versioned supersession | An authoritative clause may change only by creating a new versioned contract that supersedes the previous one through a recorded ADR. The superseded contract is retained and marked `DEPRECATED`. |
| Contradiction | Any extension clause whose value conflicts with the corresponding authoritative clause is a certification failure, regardless of which section is read first. |
| Consumption is not extension | A section that merely consumes an artifact defined by another contract is a consumer, not an extension, and declares no authority relationship. Only a section that adds normative clauses to a contract is an extension. Consumer references form no edge in the authority graph. |

The resulting shape is one authority per contract with N declared extensions, never a pairwise relationship between sections:

```text
ContractId
    |
    +-- AUTHORITATIVE SECTION (exactly one)
          |
          +-- Extension (declared)
          +-- Extension (declared)
          +-- Extension (declared)
```

Where ambiguity exists, certification fails and the document set is corrected. Ambiguity is never resolved by interpretation at implementation time.


### 67.8 Contract Authority Registry

The following `ContractId` values are the registered normative contracts of this document set — the Contract Authority Registry. Each row names the single authoritative section, the declared extensions, the implementing architecture section, the locking ADR, and the implementing milestone. The ADR cell names the primary structural lock; the complete lock set of a contract is the union of the `Locks:` fields of every ADR that names the contract — machine-readable in `nirman-adrs.md` and the authoritative lock edge for §67.15. This table is the resolution source for the §67.7 Contract authority rules and the addressing source for §67.3.

| ContractId | Authority | Extensions | Architecture | ADR | Milestone | Class |
|---|---|---|---|---|---|---|
| CONTRACT.RUNTIME.SCOPE | BS §5 | BS §69 | TA §47 | ADR-180 | M11 | FOUNDATIONAL |
| CONTRACT.RUNTIME.AUTHORITY | BS §33 | BS §37, BS §52, BS §66, BS §67 | TA §21, TA §27, TA §46 | ADR-066, ADR-216, ADR-253, ADR-254, ADR-255, ADR-256 | M65 | FOUNDATIONAL |
| CONTRACT.RUNTIME.EVIDENCE | BS §37 | BS §47, BS §56, BS §57, BS §67 | TA §23 | ADR-071, ADR-254, ADR-256 | M65 | FOUNDATIONAL |
| CONTRACT.RUNTIME.MEMORY | BS §38 | BS §53 | TA §31, TA §59 | ADR-140, ADR-155, ADR-255 | M81 | CROSS_CUTTING |
| CONTRACT.RUNTIME.CONTEXT | BS §53 | — | TA §19, TA §59 | ADR-141, ADR-214, ADR-215, ADR-216, ADR-219 | M81 | CROSS_CUTTING |
| CONTRACT.RUNTIME.WORKSPACE | BS §22 | BS §54 | TA §8 | ADR-068 | M69 | FOUNDATIONAL |
| CONTRACT.RUNTIME.RESERVATION | BS §54 | — | TA §60 | ADR-142, ADR-143 | M82 | CROSS_CUTTING |
| CONTRACT.RUNTIME.RECONCILIATION | BS §55 | — | TA §61 | ADR-144 | M83 | CROSS_CUTTING |
| CONTRACT.RUNTIME.E2E | BS §56 | BS §59 | TA §62 | ADR-146, ADR-253 | M84 | CROSS_CUTTING |
| CONTRACT.RUNTIME.VERIFICATION | BS §57 | BS §47 | TA §64 | ADR-148 | M85 | CROSS_CUTTING |
| CONTRACT.RUNTIME.LOCALIZATION | BS §62 | — | TA §63 | ADR-147 | M86 | CROSS_CUTTING |
| CONTRACT.RUNTIME.SUPPLY_CHAIN | BS §58 | — | TA §70 | ADR-149 | M87 | CROSS_CUTTING |
| CONTRACT.RUNTIME.DEVICE_MATRIX | BS §59 | — | TA §65 | ADR-150 | M88 | CROSS_CUTTING |
| CONTRACT.RUNTIME.DIRECTIVE | BS §61 | — | TA §66 | ADR-145 | M89 | CROSS_CUTTING |
| CONTRACT.RUNTIME.DEBUGGER | BS §63 | — | TA §67 | ADR-152 | M89 | INTERNAL |
| CONTRACT.RUNTIME.PROFILING | BS §64 | — | TA §69 | ADR-153 | M90 | INTERNAL |
| CONTRACT.RUNTIME.TRIGGER | BS §60 | — | TA §68 | ADR-151 | M91 | CROSS_CUTTING |
| CONTRACT.RUNTIME.SPECULATION | BS §65 | — | TA §88 | ADR-156 | M92 | INTERNAL |
| CONTRACT.RUNTIME.SKILL | BS §23 | BS §52 | TA §19 | ADR-154 | M66 | CROSS_CUTTING |
| CONTRACT.RUNTIME.PROMPT_CONTRACT | BS §69 | — | TA §73 | ADR-231 | M96 | CROSS_CUTTING |
| CONTRACT.RUNTIME.REASONING | BS §66 | BS §68 | TA §71 | ADR-167, ADR-168, ADR-169, ADR-170, ADR-171, ADR-218, ADR-262 | M94 | CROSS_CUTTING |
| CONTRACT.RUNTIME.DELIBERATION | BS §68 | — | TA §72 | ADR-172, ADR-173, ADR-174, ADR-175, ADR-176, ADR-177, ADR-178, ADR-179, ADR-184, ADR-218 | M95 | CROSS_CUTTING |
| CONTRACT.RUNTIME.INVARIANTS | BS §67 | BS §80 | TA §23 | ADR-157, ADR-262 | M93 | FOUNDATIONAL |
| CONTRACT.RUNTIME.AGENT_BUILDABILITY | BS §80 | — | N/A (INTERNAL predicate) | ADR-231, ADR-234, ADR-243, ADR-248, ADR-249, ADR-250, ADR-253, ADR-255 | M93 | INTERNAL |
| CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | BS §70 | — | TA §74 | ADR-194 | M107 | CROSS_CUTTING |
| CONTRACT.RUNTIME.PREVIEW_SYNC | BS §71 | — | TA §75 | ADR-195 | M108 | CROSS_CUTTING |
| CONTRACT.RUNTIME.RESOURCE_INTEGRITY | BS §72 | — | TA §77 | ADR-218 | M111 | CROSS_CUTTING |
| CONTRACT.RUNTIME.AGENT_TRUST | BS §73 | — | TA §78 | ADR-198 | M112 | CROSS_CUTTING |
| CONTRACT.RUNTIME.CONTEXT_GOVERNANCE | BS §74 | — | TA §79 | ADR-199, ADR-219, ADR-254, ADR-256 | M113 | CROSS_CUTTING |
| CONTRACT.RUNTIME.CONTENT_INTELLIGENCE | BS §81 | — | TA §85 | ADR-211 | M120 | CROSS_CUTTING |
| CONTRACT.RUNTIME.CONVERSATION_CONTEXT | BS §82 | — | TA §86 | ADR-212, ADR-253, ADR-255 | M121 | CROSS_CUTTING |
| CONTRACT.RUNTIME.CHANGE_INTELLIGENCE | BS §83 | — | TA §87 | ADR-213 | M122 | CROSS_CUTTING |
| CONTRACT.RUNTIME.ANDROID_INTEGRITY | BS §75 | — | TA §80 | ADR-200 | M114 | CROSS_CUTTING |
| CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE | BS §76 | — | TA §81 | ADR-201 | M115 | CROSS_CUTTING |
| CONTRACT.RUNTIME.BACKGROUND_CONTINUITY | BS §77 | — | TA §82 | ADR-202, ADR-256 | M116 | CROSS_CUTTING |
| CONTRACT.RUNTIME.APK_EXPORT | BS §78 | — | TA §83 | ADR-203 | M117 | CROSS_CUTTING |
| CONTRACT.RUNTIME.PLATFORM_CAPABILITY | BS §79 | BS §37, BS §52 | TA §84 | ADR-206 | M118 | CROSS_CUTTING |

Contract classes are defined as: `FOUNDATIONAL` — required by the runtime regardless of product capability; `CROSS_CUTTING` — serves multiple product capabilities; `INTERNAL` — serves runtime operation rather than a user-facing capability; `DEPRECATED` — superseded by a versioned successor and retained for provenance.

Section references in this table are document-qualified exactly as in §67.15: `BS §n` addresses this build specification and `TA §n` addresses the technical architecture. The authority and extension columns are BS-scoped; the architecture column is TA-scoped. An unqualified reference is not resolvable and is a certification failure.

No `ContractId` may be introduced without a row in this table. A section declaring a `ContractId` absent from this table is a certification failure.

### 67.9 Bidirectional traceability

Certification must traverse the traceability chain in both directions. Forward traversal proves that every registered capability has a complete declared contract and certification traceability chain; it does not prove runtime implementation, which only the capability's test and evidence identifiers can establish (§67.6, §5.6). Reverse traversal proves that nothing is specified without a reason.

Forward direction, per §67.3:

```text
Capability -> Requirement -> Build spec -> Architecture -> Schema -> Authority
          -> Persistence -> Failure/recovery -> ADR -> Milestone -> Test -> Evidence
```

Reverse direction:

```text
Evidence -> Test -> Milestone -> ADR -> ContractId -> Capability or declared class
```

A forward break is a capability whose declared chain is incomplete. A reverse break is architectural dead code at specification level: a contract with schemas, components, decisions, milestones, and tests that no product capability requires. Both are documentation defects and both fail certification.

### 67.10 Orphan contract rule

Every registered contract must be reachable from at least one capability in the §5.6 coverage matrix, or be explicitly classified as `FOUNDATIONAL`, `CROSS_CUTTING`, `INTERNAL`, or `DEPRECATED` in §67.8.

A contract that is neither capability-reachable nor explicitly classified is an orphan contract and fails certification. Classification is a declaration that the contract serves the runtime rather than a user-facing capability; it is not a means of exempting an unused contract from scrutiny. A `DEPRECATED` contract must name its superseding contract and the ADR that recorded the transition.

### 67.11 Contract graph verification

M93 must verify the contract graph programmatically rather than by inspection. The verifier must load the §67.8 registry, resolve every declared `contractId` and `authoritySection`, and report each of the following as a distinct, individually addressable defect:

| Check | Failure condition |
|---|---|
| Duplicate authority | Two sections claim authority over one `ContractId` |
| Unregistered contract | A section declares a `ContractId` absent from §67.8 |
| Undeclared extension | A section addresses a registered contract without an ExtensionDeclaration |
| Authority cycle | The authority/extension graph contains a cycle |
| Clause contradiction | An extension clause conflicts with its authority's clause |
| Unversioned override | An extension redefines an authoritative clause with no superseding contract and ADR |
| Dangling reference | A referenced section, schema, ADR, or milestone does not exist |
| Forward break | A capability lacks any of the twelve chain edges |
| Reverse break | Evidence, test, milestone, or ADR resolves to no capability or class |
| Orphan contract | A contract is neither capability-reachable nor classified |
| Canonical identity | A cross-document reference resolves to the wrong semantic object (INVARIANT.DOCUMENTATION.CANONICAL_IDENTITY) |
| Section ownership | The deliberation section (§68) has other than exactly one authoritative owner (`CONTRACT.RUNTIME.DELIBERATION`) or other than exactly one declared extension (of `CONTRACT.RUNTIME.REASONING`) |

The verifier must emit defects with the contract identifier, the sections involved, and the specific violated rule. Certification passes only when the verifier reports zero defects across all twelve contract-graph checks in both traversal directions and across its document-structure checks; document-structure checks are additional to, and never counted among, the twelve contract-graph checks.

The document-structure checks are these four defect classes. Each is individually addressable in the verifier output exactly like the twelve above, and a defect in any of them fails certification:

The schema-parity relation named in the semantic-documentation row is this: the technical architecture's `CanonicalSchemaRegistry` (technical architecture §36.1; the list itself is held at SCHEMAS §3.1) is the single list of registered schema identities, and every fenced field-list schema has exactly one block, in `nirman-schemas.md`, whose owner line names the owning section of this document or of the technical architecture (ADR-220). A registered schema MUST have identical field-name sets in every occurrence; since the block is the only occurrence, the relation is enforced as follows: every `Schema.field` reference in a canonical document names a field the block carries, every field count stated in the body text of a canonical document matches the block, and a projection line stands at every former fence site and agrees with the block's owner line. Where a merged block carries a field that only the technical architecture's copy carried, the field line says so (`(technical architecture §x addition; build spec §67.11)`) and a count stated by this document excludes it. A schema named in the registry with no field block, a block that drops or renames a field a canonical document still cites by name, or a schema fence outside `nirman-schemas.md`, is a semantic-documentation or structure defect.

| Additional check | Failure condition |
|---|---|
| Structure | Section numbering is non-contiguous, a registry table is empty or malformed, a §80.2 row misquotes its source sentence, ADR numbering has gaps, a fenced field block sits outside the physical group region that owns its section number, a registered canonical-schema identity has neither a field block nor an entry in the §3.1 prose-defined identity list, or an edge cell disagrees between §67.8 and §67.15 |
| NO_AI_USAGE_AUTHORITY | The corpus MUST NOT introduce an authoritative Nirman-owned AI token, request, monetary, reasoning, pass, or autonomous-duration budget, nor any semantic alias of these (including but not limited to: AI quota, inference cost, model credit, reasoning credit, prompt cost, completion token, embedding cost, throughput token, context credit, token pool, request budget, cost cap, model allowance, reasoning allowance, pass allowance, duration allowance, autonomous budget, execution credit, token limit as execution control, or any field whose semantics are AI-usage-quantity-with-authority). Usage fields are telemetry only and carry no execution-authority semantics. Physical resource, provider technical-capacity, concurrency, liveness, and policy constraints remain permitted. |
| Semantic documentation | schema field block, lifecycle set, single-committer statement, ContractId binding of an architecture section, schema-parity relation, banned execution-control token, homonym rule, or forbidden preview-pipeline path (technical architecture §73.14: a §76.1 command kind in an `adb.`, `gradle.`, `metro.`, `expo.`, or `emulator.` namespace, or a concrete execution operation on the `AndroidTechnologyAdapter`) declared in the verifier is violated; or a `BS §n`, `TA §n`, or `SCHEMAS §n` pointer in a canonical document names a section that the target document does not contain; skill instruction bodies (§79.7) carry the excluded host stack or a physical-device path |
| Command payload coverage | An implementation-facing command payload under `crates/` lacks a policy-mandatory field of its canonical schema; reported as unevaluated, never as passed, when the source is absent |

The verifier also accepts `--dump-registries`, which prints the parsed §5.7, §67.8, §67.12, §67.15, and milestone-mapping registries without changing the exit code; this is the only sanctioned way to inspect what the verifier believes the registries say.

The verifier's terminal status line MUST be one of exactly three values, and readers and agents MUST interpret them as follows:

| Terminal status | Meaning |
|---|---|
| `CERTIFICATION: FAIL` | At least one defect; exit code 1. Nothing is certified. |
| `CERTIFICATION: DOCUMENTATION_CERTIFIED_WITH_RUNTIME_SOURCE_SKIPS` | Zero defects, but at least one check could not be evaluated because its required input (implementation source under `crates/`) is absent from the working tree; exit code 0. This establishes `DOCUMENTATION_CERTIFIED` scope only. Implementation-facing field coverage is unevaluated, and the run is not `RUNTIME_CERTIFIED`. The verifier MUST list every unevaluated subject individually above this line. |
| `CERTIFICATION: DOCUMENTATION_CERTIFIED` | Zero defects and zero unevaluated checks; exit code 0. Establishes `DOCUMENTATION_CERTIFIED` scope, including implementation-facing field coverage against the present source. It is still not `RUNTIME_CERTIFIED` (§3 certification scope). |

Exit code 0 means zero defects; it does not by itself mean every check was evaluated. An agent MUST NOT report a run as complete documentation certification when the terminal status carries the `_WITH_RUNTIME_SOURCE_SKIPS` suffix, and MUST NOT describe either passing status as runtime certification.



**Negative mutation fixture:** The verifier must detect and report as a defect any corpus passage that introduces an authoritative Nirman-owned AI token, request, monetary, reasoning, pass, or autonomous-duration budget as an execution control, including any semantic alias listed in the NO_AI_USAGE_AUTHORITY check (AI quota, inference cost, model credit, reasoning credit, prompt cost, completion token, embedding cost, throughput token, context credit, token pool, request budget, cost cap, model allowance, reasoning allowance, pass allowance, duration allowance, autonomous budget, execution credit, or any field whose semantics are AI-usage-quantity-with-authority). The verifier must specifically reject fields whose names avoid the canonical vocabulary (e.g., "inference_quota", "model_credit", "reasoning_allowance", "prompt_budget") by checking that no field in any canonical schema, parameter table, or contract has execution-authority semantics while measuring AI-usage-quantity. Usage telemetry fields are explicitly excluded from this rule.
### 67.12 Clause Registry

Contradiction cannot be detected by reading prose. Every authoritative clause that an extension may touch is registered here with a stable `ClauseId`, a normative value, and a seal state. This table is the comparison source for the contradiction and override checks of §67.11.

| ClauseId | Contract | Authority | Normative value | Sealed |
|---|---|---|---|---|
| CLAUSE.MEMORY.SCOPES | CONTRACT.RUNTIME.MEMORY | §38 | session, project, runtime_improvement, credential | SEALED |
| CLAUSE.MEMORY.RETENTION_AUTHORITY | CONTRACT.RUNTIME.MEMORY | §38 | retention and deletion are user-controlled per entry | SEALED |
| CLAUSE.MEMORY.SECRET_EXCLUSION | CONTRACT.RUNTIME.MEMORY | §38 | credentials, signing keys, raw secrets never enter semantic memory | SEALED |
| CLAUSE.CONTEXT.CONSTRAINT_PRIORITY | CONTRACT.RUNTIME.CONTEXT | §53 | active constraints and locked decisions are never evicted for capacity | SEALED |
| CLAUSE.CONTEXT.SOURCE_REQUIRED | CONTRACT.RUNTIME.CONTEXT | §53 | a memory record requires a non-empty source event set | SEALED |
| CLAUSE.CONTEXT.ATTENDABILITY_REQUIRED | CONTRACT.RUNTIME.CONTEXT | §53 | consequential model invocation requires required items and mutation-target EXACT items to be placed within the provider model's measured reliable recall span or probe-verified in the same package | SEALED |
| CLAUSE.CONTEXT.RECALL_EVIDENCE_ONLY | CONTRACT.RUNTIME.CONTEXT | §53 | attention reliability derives only from deterministic probe and premise-mismatch evidence, never from model self-report, and carries no execution-authority semantics | SEALED |
| CLAUSE.WORKSPACE.SINGLE_WRITER | CONTRACT.RUNTIME.WORKSPACE | §22 | one worker holds write ownership of a workspace path at a time | SEALED |
| CLAUSE.RESERVATION.GRANT_AUTHORITY | CONTRACT.RUNTIME.RESERVATION | §54 | only the deterministic runtime grants, revokes, or invalidates a reservation | SEALED |
| CLAUSE.RESERVATION.STALE_INVALIDATION | CONTRACT.RUNTIME.RESERVATION | §54 | a surface change invalidates every read_stable reservation on it | SEALED |
| CLAUSE.RECONCILE.USER_PRECEDENCE | CONTRACT.RUNTIME.RECONCILIATION | §55 | runtime output never overwrites user-authored content | SEALED |
| CLAUSE.RECONCILE.ORIGIN_SOURCE | CONTRACT.RUNTIME.RECONCILIATION | §55 | origin is determined by mutation fingerprint, not timestamp | SEALED |
| CLAUSE.E2E.DETERMINISM | CONTRACT.RUNTIME.E2E | §56 | non-deterministic scenarios are excluded from completion evidence | SEALED |
| CLAUSE.E2E.SEED_PROVENANCE | CONTRACT.RUNTIME.E2E | §56 | seeded state is labeled and never presented as application behavior | SEALED |
| CLAUSE.VERIFY.IN_LOOP | CONTRACT.RUNTIME.VERIFICATION | §57 | a mutation with a new unresolved diagnostic does not advance | SEALED |
| CLAUSE.VERIFY.ASSERTION_ORDER | CONTRACT.RUNTIME.VERIFICATION | §57 | behavioral assertions precede implementation or are marked post_hoc | SEALED |
| CLAUSE.VERIFY.NON_VACUITY | CONTRACT.RUNTIME.VERIFICATION | §57 | critical-logic assertion sets must fail against an injected fault | SEALED |
| CLAUSE.EVIDENCE.CLAIM_SEPARATION | CONTRACT.RUNTIME.EVIDENCE | §37 | a model claim is never completion evidence | SEALED |
| CLAUSE.EVIDENCE.FRESHNESS | CONTRACT.RUNTIME.EVIDENCE | §37 | evidence predating the last change to its surface is invalid | SEALED |
| CLAUSE.LOCALIZE.CAUSE_SCOPE | CONTRACT.RUNTIME.LOCALIZATION | §62 | repair is confined to the identified cause surface | SEALED |
| CLAUSE.SUPPLY.BLOCK_ON_FINDING | CONTRACT.RUNTIME.SUPPLY_CHAIN | §58 | a finding is blocking or accepted with a recorded reason | SEALED |
| CLAUSE.SUPPLY.SBOM_REQUIRED | CONTRACT.RUNTIME.SUPPLY_CHAIN | §58 | an artifact without a complete SBOM is not promotable | SEALED |
| CLAUSE.DEVICE.PRIMARY_REQUIRED | CONTRACT.RUNTIME.DEVICE_MATRIX | §59 | unavailable secondary devices produce declared gaps, never implicit passes | SEALED |
| CLAUSE.DIRECTIVE.BOUNDED_AUTHORITY | CONTRACT.RUNTIME.DIRECTIVE | §61 | a directive may not raise a permission ceiling or bypass an evidence requirement | SEALED |
| CLAUSE.DIRECTIVE.BOUNDARY_APPLICATION | CONTRACT.RUNTIME.DIRECTIVE | §61 | a directive applies at a kernel decision point, never mid-mutation | SEALED |
| CLAUSE.DEBUG.READ_ONLY | CONTRACT.RUNTIME.DEBUGGER | §63 | inspection performs no project mutation and no evidence change | SEALED |
| CLAUSE.DEBUG.REASONING_BOUNDARY | CONTRACT.RUNTIME.DEBUGGER | §63 | private reasoning tokens are never exposed | SEALED |
| CLAUSE.PROFILE.HONEST_ESTIMATE | CONTRACT.RUNTIME.PROFILING | §64 | an operation below minimum sample count reports unprofiled, not an estimate | SEALED |
| CLAUSE.TRIGGER.DEFAULT_DISABLED | CONTRACT.RUNTIME.TRIGGER | §60 | external network triggers are disabled by default | SEALED |
| CLAUSE.TRIGGER.CEILING_CAP | CONTRACT.RUNTIME.TRIGGER | §60 | effective ceiling is the minimum of trigger and policy ceilings | SEALED |
| CLAUSE.SPECULATE.EVIDENCE_SELECTION | CONTRACT.RUNTIME.SPECULATION | §65 | candidate selection is decided by identical validation evidence | SEALED |
| CLAUSE.SPECULATE.DISCARD_HYGIENE | CONTRACT.RUNTIME.SPECULATION | §65 | discarded candidate code never enters a promoted artifact | SEALED |
| CLAUSE.SKILL.NO_PERMISSION_GRANT | CONTRACT.RUNTIME.SKILL | §23 | loading a skill never grants a permission | SEALED |
| CLAUSE.SKILL.SESSION_PINNING | CONTRACT.RUNTIME.SKILL | §23 | a bound skill version is pinned for the session's duration | SEALED |
| CLAUSE.SCOPE.ANDROID_ONLY_TARGET | CONTRACT.RUNTIME.SCOPE | §5 | Project.targetPlatforms must equal exactly ["android"] at every revision | SEALED |
| CLAUSE.SCOPE.NO_NON_ANDROID_DELIVERABLE | CONTRACT.RUNTIME.SCOPE | §5 | no resolver path, worker, or capability may produce a non-Android deployable | SEALED |
| CLAUSE.AUTHORITY.MODEL_PROPOSES | CONTRACT.RUNTIME.AUTHORITY | §33 | the model proposes; deterministic authorities decide | SEALED |
| CLAUSE.AUTHORITY.NO_SELF_ELEVATION | CONTRACT.RUNTIME.AUTHORITY | §33 | no component raises its own permission ceiling | SEALED |
| CLAUSE.REASONING.ARTIFACT_ONLY | CONTRACT.RUNTIME.REASONING | §66 | verbatim private reasoning is never persisted; only structured artifacts are retained | SEALED |
| CLAUSE.REASONING.NO_AUTHORITY | CONTRACT.RUNTIME.REASONING | §66 | reasoning proposes and never decides mutation, permission, evidence, or promotion | SEALED |
| CLAUSE.REASONING.AGENT_INVOCATION | CONTRACT.RUNTIME.REASONING | §66 | every autonomous capability is agent-invocable and the interface owns none | SEALED |
| CLAUSE.REASONING.CHILD_CAPABILITY_CEILING | CONTRACT.RUNTIME.REASONING | §66 | a child capability ceiling is a subset of its parent ceiling | SEALED |
| CLAUSE.REASONING.CHILD_RESOURCE_CEILING | CONTRACT.RUNTIME.REASONING | §66 | child resource requirements never exceed the parent's currently admissible resource capacity | SEALED |
| CLAUSE.REASONING.HYPOTHESIS_EVIDENCE | CONTRACT.RUNTIME.REASONING | §66 | a rejected hypothesis is retained with its refuting evidence | SEALED |
| CLAUSE.REASONING.MODE_WITHIN_POLICY | CONTRACT.RUNTIME.REASONING | §66 | execution strategy is agent-selected and never raises a permission ceiling | SEALED |
| CLAUSE.PROMPT_CONTRACT.NO_TEMPLATE_CATALOG | CONTRACT.RUNTIME.PROMPT_CONTRACT | §69 | no app archetype, framework, or template is presented as a required user-facing choice; the resolver infers the Android implementation from evidence | SEALED |
| CLAUSE.PROMPT_CONTRACT.NO_FAKE_EXECUTION | CONTRACT.RUNTIME.PROMPT_CONTRACT | §69 | prompt and UI layers never label PREDICTED, SIMULATED, REQUESTED, STALE, or INVALIDATED states as VERIFIED, OBSERVED, running, passed, completed, or verified | SEALED |
| CLAUSE.PROMPT_CONTRACT.VERIFIED_ONLY_COMPLETION | CONTRACT.RUNTIME.PROMPT_CONTRACT | §69 | only an independent validator or a supervised observation may produce completion evidence; model statements, predictions, and simulations are proposals | SEALED |
| CLAUSE.DELIBERATE.RUNTIME_GRANTS_EFFORT | CONTRACT.RUNTIME.DELIBERATION | §68 | the agent requests reasoning effort; only the runtime grants it, from task requirements, uncertainty, risk, provider capability, policy, and available execution capacity, and AI usage is not an authorization budget | SEALED |
| CLAUSE.DELIBERATE.SUFFICIENCY_NOT_CONFIDENCE | CONTRACT.RUNTIME.DELIBERATION | §68 | stated model confidence is never sufficient grounds to proceed | SEALED |
| CLAUSE.DELIBERATE.EVIDENCE_PRODUCING | CONTRACT.RUNTIME.DELIBERATION | §68 | an observation-free pass is an evidence-acquisition trigger that forces evidence acquisition or an approach change, never a termination condition or a fixed pass ceiling | SEALED |
| CLAUSE.DELIBERATE.CRITIC_NO_MUTATION | CONTRACT.RUNTIME.DELIBERATION | §68 | the adversarial critic produces findings and never mutates the project | SEALED |
| CLAUSE.DELIBERATE.ESCALATION_NOT_AUTHORITY | CONTRACT.RUNTIME.DELIBERATION | §68 | model escalation never widens the permission ceiling | SEALED |
| CLAUSE.DELIBERATE.CONTINUATION_DURABLE | CONTRACT.RUNTIME.DELIBERATION | §68 | compaction preserves active hypotheses and rejected strategies | SEALED |
| CLAUSE.DELIBERATE.DIMINISHING_RETURN | CONTRACT.RUNTIME.DELIBERATION | §68 | no-progress deliberation changes approach rather than reasoning further | SEALED |
| CLAUSE.DELIBERATE.CAUSAL_ESCALATION | CONTRACT.RUNTIME.DELIBERATION | §68 | an effort escalation must record the observed condition that triggered it | SEALED |
| CLAUSE.DELIBERATE.NO_MUTATION_IN_PASS | CONTRACT.RUNTIME.DELIBERATION | §68 | no project mutation occurs between deliberation entry and the AUTHORIZE grant | SEALED |
| CLAUSE.INVARIANT.LEDGER_VERIFIABLE | CONTRACT.RUNTIME.INVARIANTS | §67 | invariants are verified from the event ledger, not asserted in prose | SEALED |
| CLAUSE.INTEGRATION.REFERENCE_NOT_REDEFINITION | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | §70 | the boundary envelope references specialized contracts and does not redefine them | SEALED |
| CLAUSE.INTEGRATION.AUTHORITY_EXPLICIT | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | §70 | every applicable boundary names its deterministic authority references | SEALED |
| CLAUSE.INTEGRATION.NO_FABRICATED_EVIDENCE | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | §70 | a boundary cannot treat predicted, simulated, requested, stale, or invalidated output as verified evidence | SEALED |
| CLAUSE.INTEGRATION.APPLICABILITY_EXPLICIT | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | §70 | an inapplicable chain stage requires an explicit applicability value and reason | SEALED |
| CLAUSE.INTEGRATION.INVALIDATION_LINKED | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | §70 | downstream evidence and effects link to the identities that can invalidate them | SEALED |
| CLAUSE.PREVIEW_SYNC.SINGLE_REDUCER | CONTRACT.RUNTIME.PREVIEW_SYNC | §71 | one canonical reducer applies preview synchronization events | SEALED |
| CLAUSE.PREVIEW_SYNC.ORDERED_REPLAY | CONTRACT.RUNTIME.PREVIEW_SYNC | §71 | duplicate and out-of-order events cannot overwrite a newer projection | SEALED |
| CLAUSE.PREVIEW_SYNC.EVIDENCE_BOUND | CONTRACT.RUNTIME.PREVIEW_SYNC | §71 | displayed completed stages require current evidence bound to the projection | SEALED |
| CLAUSE.PREVIEW_SYNC.NO_LOCAL_ADVANCE | CONTRACT.RUNTIME.PREVIEW_SYNC | §71 | a disconnected UI cannot advance preview truth or evidence locally | SEALED |
| CLAUSE.PREVIEW_SYNC.IDENTITY_MATCH | CONTRACT.RUNTIME.PREVIEW_SYNC | §71 | an event may update only a compatible preview identity and revision | SEALED |
| CLAUSE.PREVIEW_SYNC.ADAPTER_BOUND | CONTRACT.RUNTIME.PREVIEW_SYNC | §71 | every preview operation that performs build, install, launch, observation, screenshot, UI hierarchy, Logcat, validation, or failure-classification work has exactly one execution surface: `AndroidBuildAdapter` for build and artifact operations or `AndroidDeviceAdapter` for device and runtime operations; the `AndroidTechnologyAdapter` resolves those authorities and MUST NOT execute their concrete operations itself; every emitted `PreviewSyncEvent` and corresponding `PreviewSyncEvidenceRecord` MUST carry the `adapterId`, `adapterVersion`, `technologyPlanHash`, and the resolved `buildAdapterIdentity` or `deviceAdapterIdentity` | SEALED |
| CLAUSE.PREVIEW_SYNC.MODE_RESOLVER | CONTRACT.RUNTIME.PREVIEW_SYNC | §71 | the `PreviewRevision.previewMode` is selected only by the deterministic resolver defined in technical architecture §73.11; a model, worker, UI, or prompt MUST NOT select the preview mode directly | SEALED |
| CLAUSE.RESOURCE.NO_AI_USAGE_AUTHORITY | CONTRACT.RUNTIME.RESOURCE_INTEGRITY | §72 | AI usage telemetry never authorizes, denies, throttles, degrades, terminates, pauses, or completes work | SEALED |
| CLAUSE.RESOURCE.ADAPT_BEFORE_BLOCK | CONTRACT.RUNTIME.RESOURCE_INTEGRITY | §72 | physical pressure is answered by queueing, concurrency reduction, scheduling, checkpointing, serialization, reclamation, and recovery before any blocking outcome, and blocking never becomes completion | SEALED |
| CLAUSE.TRUST.SCAN_BEFORE_EXECUTION | CONTRACT.RUNTIME.AGENT_TRUST | §73 | untrusted skill, MCP, plugin, or instruction content cannot execute before trust assessment and policy admission | SEALED |
| CLAUSE.TRUST.REVOCATION_WINS | CONTRACT.RUNTIME.AGENT_TRUST | §73 | revocation or policy denial invalidates future invocation even when a prior scan passed | SEALED |
| CLAUSE.CONTEXT.POLICY_VISIBLE | CONTRACT.RUNTIME.CONTEXT_GOVERNANCE | §74 | compaction, cache use, exclusion, redaction, and telemetry policy are recorded and visible to runtime governance | SEALED |
| CLAUSE.CONTEXT.CONSTRAINT_PRESERVED | CONTRACT.RUNTIME.CONTEXT_GOVERNANCE | §74 | active constraints, locked decisions, evidence lineage, and required source context are never evicted for capacity | SEALED |
| CLAUSE.INTEGRITY.APPLICABILITY_EXPLICIT | CONTRACT.RUNTIME.ANDROID_INTEGRITY | §75 | unsupported or unconfigured integrity signals are recorded as not applicable or unavailable, never as passes | SEALED |
| CLAUSE.INTEGRITY.RUNTIME_SIGNALS_SEPARATE | CONTRACT.RUNTIME.ANDROID_INTEGRITY | §75 | ANR, battery, Doze, Play Integrity, and device signals remain separate observations with independent evidence | SEALED |
| CLAUSE.FCP.AUTHORIZED_COMMANDS | CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE | §76 | every UI command is authenticated, project-scoped, capability-checked, and admitted by the control plane before execution | SEALED |
| CLAUSE.FCP.TYPED_FAILURES | CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE | §76 | a failed UI command returns a typed error with correlation, retryability, diagnostic reference, and authority decision without exposing secrets | SEALED |
| CLAUSE.FCP.REPLAY_CONTINUITY | CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE | §76 | subscription replay uses a durable sequence and snapshot cutover; gaps freeze advancement until continuity is restored | SEALED |
| CLAUSE.FCP.PROJECTION_SEPARATION | CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE | §76 | UI optimistic input and pending-command state cannot mutate authoritative domain, evidence, preview, or policy projection | SEALED |
| CLAUSE.CONTINUITY.NO_UI_DEPENDENCY | CONTRACT.RUNTIME.BACKGROUND_CONTINUITY | §77 | eligible autonomous work does not require an open or connected UI and may continue from durable state | SEALED |
| CLAUSE.CONTINUITY.RECOVER_OR_STOP | CONTRACT.RUNTIME.BACKGROUND_CONTINUITY | §77 | interruption recovery either resumes from a durable checkpoint, reconciles an unknown outcome, requests an explicitly required user decision, or stops safely | SEALED |
| CLAUSE.CONTINUITY.TRUTHFUL_STATE | CONTRACT.RUNTIME.BACKGROUND_CONTINUITY | §77 | a suspended, offline, lost, or unreconciled condition cannot be projected as active progress, verified evidence, or completion | SEALED |
| CLAUSE.EXPORT.PROFILE_BOUND | CONTRACT.RUNTIME.APK_EXPORT | §78 | deployment delivery exports only a verified artifact allowed by the declared PackagingProfile and destination policy; source access remains a separate operation | SEALED |
| CLAUSE.EXPORT.HASH_AND_IDENTITY | CONTRACT.RUNTIME.APK_EXPORT | §78 | local APK delivery records source and destination identity, byte count, hashes, signing binding, validation and promotion decisions, and post-copy verification | SEALED |
| CLAUSE.EXPORT.SOURCE_NOT_DELIVERY | CONTRACT.RUNTIME.APK_EXPORT | §78 | workspace, ZIP, and Git access never satisfies deployment-artifact delivery or Android completion by itself | SEALED |
| CLAUSE.PLATFORM.HOST_TARGET_SEPARATION | CONTRACT.RUNTIME.PLATFORM_CAPABILITY | §79 | host environment, target platform, validation platform, and certification status are distinct state values and are never collapsed into one build, validation, or completion result | SEALED |
| CLAUSE.PLATFORM.NO_RUNTIME_INFERENCE | CONTRACT.RUNTIME.PLATFORM_CAPABILITY | §79 | host-platform compilation or cross-compilation never establishes native target-runtime capability, runtime validation, or certification | SEALED |
| CLAUSE.PLATFORM.DETERMINISTIC_CLASSIFICATION | CONTRACT.RUNTIME.PLATFORM_CAPABILITY | §79 | platform capability state (AVAILABLE, REPAIRABLE, USER_REQUIRED, UNAVAILABLE) is classified by the deterministic EnvironmentCapabilityPlanner from observed preflight; a model, worker, or skill never sets or raises it | SEALED |
| CLAUSE.PLATFORM.EVIDENCE_ENV_BINDING | CONTRACT.RUNTIME.PLATFORM_CAPABILITY | §79 | platform runtime evidence is valid only when bound to the matching EnvironmentCapabilityRecord fingerprint, target platform, and source revision; a mismatch invalidates it | SEALED |
| CLAUSE.PLATFORM.VALIDATION_ENV_RESERVATION | CONTRACT.RUNTIME.PLATFORM_CAPABILITY | §79 | native target-validation tasks execute only after reserving a matching ValidationEnvironment under a durable lease; without the lease there is no validation or certification claim | SEALED |
| CLAUSE.PLATFORM.NO_SUBSTITUTE_TARGET | CONTRACT.RUNTIME.PLATFORM_CAPABILITY | §79 | containers, VMs, WSL, simulated, or remote environments never substitute for the declared target platform's native runtime validation, and are never generated product targets | SEALED |
| CLAUSE.BUILDABILITY.NO_AGENT_HALLUCINATION | CONTRACT.RUNTIME.AGENT_BUILDABILITY | §80 | every schema, procedure, default value, decision criteria, prompt template, test fixture, and implementation sequence MUST be explicitly defined; an agent MUST NEVER have to invent, guess, or infer any of these | SEALED |
| CLAUSE.BUILDABILITY.COMPLETE_PROCEDURES | CONTRACT.RUNTIME.AGENT_BUILDABILITY | §80 | every process described as "the runtime handles it" or "the system should" MUST have a concrete step-by-step procedure defined in §80 | SEALED |
| CLAUSE.BUILDABILITY.EXPLICIT_DEFAULTS | CONTRACT.RUNTIME.AGENT_BUILDABILITY | §80 | every "configurable" parameter MUST have a default value defined in §80.3 | SEALED |
| CLAUSE.BUILDABILITY.DETERMINISTIC_DECISIONS | CONTRACT.RUNTIME.AGENT_BUILDABILITY | §80 | when the runtime has multiple options, it MUST choose using the explicit decision criteria defined in §80.4 | SEALED |
| CLAUSE.CONTENT.REVISION_BOUND | CONTRACT.RUNTIME.CONTENT_INTELLIGENCE | §81 | every content mutation produces a ContentRevision bound to project revision, requirement, source evidence, and ConstructionTransaction | SEALED |
| CLAUSE.CONTENT.SAME_GATES_AS_SOURCE | CONTRACT.RUNTIME.CONTENT_INTELLIGENCE | §81 | content changes pass the same checkpoint, diff, validation, evidence, freshness, invalidation, rollback, and completion systems as source mutations | SEALED |
| CLAUSE.CONTENT.CONSISTENCY_VALIDATED | CONTRACT.RUNTIME.CONTENT_INTELLIGENCE | §81 | content validation covers terminology consistency, locale completeness, accessibility suitability, formatting, placeholder preservation, interpolation correctness, and consistency with the current UI structure | SEALED |
| CLAUSE.CONVERSATION.DURABLE_AGGREGATE | CONTRACT.RUNTIME.CONVERSATION_CONTEXT | §82 | a Conversation survives UI restart, supervisor restart, context compaction, provider changes, and task handoff as a durable product object | SEALED |
| CLAUSE.CONVERSATION.REVISION_CONSISTENT_CONTINUE | CONTRACT.RUNTIME.CONVERSATION_CONTEXT | §82 | Continue resolves expectedProjectRevision against Project.currentRevision into CONTINUE, RECONCILE/REBASE, or USER_REQUIRED; conflicting intervening changes halt autonomous execution and no rebase advances expectedProjectRevision before its ConversationRebaseRecord is durably committed | SEALED |
| CLAUSE.CONVERSATION.NO_TRANSCRIPT_RECONSTRUCTION | CONTRACT.RUNTIME.CONVERSATION_CONTEXT | §82 | a continuation never reconstructs state solely by replaying the chat transcript or issuing another free-form prompt; compaction preserves requirements, locked decisions, active goal, project revision, task lineage, attachment references, unresolved failures, and evidence lineage | SEALED |
| CLAUSE.CHANGE.EXACTLY_ONE_REPORT | CONTRACT.RUNTIME.CHANGE_INTELLIGENCE | §83 | every committed ConstructionTransaction exposes exactly one durable ChangeReportRecord with its ChangeImpactReport; the obligation becomes durable with the commit and holds across crashes | SEALED |
| CLAUSE.CHANGE.DERIVED_NOT_FABRICATED | CONTRACT.RUNTIME.CHANGE_INTELLIGENCE | §83 | every ChangeImpactReport field is derived from an authoritative source; the projector never fabricates missing values and reports INCOMPLETE or UNRESOLVED instead | SEALED |
| CLAUSE.CHANGE.PROJECTOR_ISOLATION | CONTRACT.RUNTIME.CHANGE_INTELLIGENCE | §83 | projector failure never fails or rolls back the committed parent ConstructionTransaction, and the presentation client never infers mutation facts from model prose | SEALED |

A `SEALED` clause may not be restated with a different value by any extension. An extension referencing a sealed `ClauseId` must list it under `nonOverriddenClauses` in its ExtensionDeclaration, which asserts that the extension adopts the authoritative value unchanged.

Changing a sealed clause requires a new versioned contract, a recorded ADR, and reclassification of the superseded contract as `DEPRECATED` per §67.7. An extension that lists a sealed clause under `extendedClauses` rather than `nonOverriddenClauses` is an unversioned override and fails certification.

### 67.13 ExtensionDeclaration format

An extending section must carry a declaration block in this exact form so it can be parsed without interpretation:

```text
**ContractId:** `<contract being extended>`
**ExtensionDeclaration:**
- authorityContractId: <ContractId whose authority governs>
- authoritySection: §<n>
- extendingSection: §<n>
- extensionType: adds_clauses | adds_schema | adds_component | adds_verification
- extendedClauses: <new ClauseIds introduced by this extension, or none>
- nonOverriddenClauses: <sealed ClauseIds adopted unchanged>
```

A section that declares a `ContractId` for a contract it does not author must carry this block. A `ContractId` with no declaration block, a declaration whose `authoritySection` disagrees with §67.8, or a declaration listing a sealed clause under `extendedClauses` is a certification failure.

Sections that author their own contract declare `**Registry role:** authoritative definition of \u0060<ContractId>\u0060` instead and require no ExtensionDeclaration. The ContractId must be stated explicitly; the bare form is ambiguous in sections that both author one contract and extend another, and is a certification failure.

### 67.14 Contract reachability

A contract is capability-reachable when a registered capability in §5.7 lists it under required contracts, directly or transitively through the extension graph of §67.8.

| Class | Reachability requirement |
|---|---|
| CROSS_CUTTING | Must be capability-reachable from at least one registered capability |
| FOUNDATIONAL | Need not be capability-reachable; must be required by at least two other registered contracts |
| INTERNAL | Need not be capability-reachable; must be referenced by at least one registered capability or one other contract's architecture section |
| DEPRECATED | Must name a superseding ContractId and the ADR that recorded the transition |

Classification is a declaration of the contract's role, not an exemption from reachability. A contract whose class requirement above is unmet is an orphan contract and fails certification regardless of how it is classified.


### 67.15 Twelve-edge resolution table

§67.3 defines the chain. This table makes every edge individually addressable so forward traversal is resolved by lookup rather than by reading. Each row is one registered contract; each column is one edge. A cell carrying `N/A (INTERNAL predicate)` is an explicit deterministic value, not a blank: it records that an INTERNAL-class predicate contract is enforced corpus-wide and owns no section, schema, or persistence artifact of that edge's class; the §67.8 registry cells use the same value for the same edges. The ADR cell names the primary/structural lock only; the complete lock set is each ADR's own `Locks:` field, which is machine-readable and is the authoritative edge. Cell agreement with §67.8 follows two rules: the milestone cell is an equality — the milestones document names one canonical owning milestone per contract, and it is the milestone in the contract's §67.8 row — while the ADR and architecture cells use containment: a §67.8 cell may carry declared extensions beyond the §67.15 edge, and every §67.15 value must appear in §67.8. A Failure/recovery cell MAY resolve to a subsection titled "Architecture tests" where the subsystem's failure/recovery contract is its architecture-test section; this is the declared convention for those contracts.

| ContractId | Capability | Requirement | Build spec | Architecture | Schema | Authority | Persistence | Failure/recovery | ADR | Milestone | Test | Evidence |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| CONTRACT.RUNTIME.SCOPE | CAP.ANDROID.GENERATE | BS §5 | BS §5 | TA §47 | TA §47.1 | BS §5 | TA §47.2 | TA §47.3 | ADR-180 | M11 | TEST-GEN-001 | EV-GEN-001 |
| CONTRACT.RUNTIME.PROMPT_CONTRACT | CAP.ANDROID.GENERATE | BS §27 | BS §69 | TA §73 | TA §73.1 | BS §69 | TA §73.4 | TA §73.7 | ADR-231 | M96 | TEST-GEN-001 | EV-GEN-001 |
| CONTRACT.RUNTIME.AUTHORITY | CAP.ANDROID.GENERATE | BS §33 | BS §33 | TA §21 | TA §27.1 | BS §33 | TA §23.1 | TA §28 | ADR-066, ADR-253, ADR-254, ADR-255, ADR-256 | M65 | TEST-GEN-001 | EV-GEN-001 |
| CONTRACT.RUNTIME.EVIDENCE | CAP.ANDROID.GENERATE | BS §37 | BS §37 | TA §23 | TA §23.3 | BS §37 | TA §23.3 | TA §28 | ADR-071, ADR-254, ADR-256 | M65 | TEST-GEN-001 | EV-GEN-001 |
| CONTRACT.RUNTIME.MEMORY | CAP.ANDROID.LONG_HORIZON | BS §38 | BS §38 | TA §59 | TA §59.2 | BS §38 | TA §59.5 | TA §59.6 | ADR-140, ADR-255 | M81 | TEST-MEM-001 | EV-MEM-001 |
| CONTRACT.RUNTIME.CONTEXT | CAP.ANDROID.LONG_HORIZON | BS §53 | BS §53 | TA §59 | TA §59.3 | BS §53 | TA §59.5 | TA §59.6 | ADR-141, ADR-219 | M81 | TEST-MEM-001 | EV-MEM-001 |
| CONTRACT.RUNTIME.WORKSPACE | CAP.ANDROID.PARALLEL | BS §22 | BS §22 | TA §8 | TA §8.1 | BS §22 | TA §8.2 | TA §8.3 | ADR-068 | M69 | TEST-RES-001 | EV-RES-001 |
| CONTRACT.RUNTIME.RESERVATION | CAP.ANDROID.PARALLEL | BS §54 | BS §54 | TA §60 | TA §60.2 | BS §54 | TA §60.4 | TA §60.6 | ADR-143 | M82 | TEST-RES-001 | EV-RES-001 |
| CONTRACT.RUNTIME.RECONCILIATION | CAP.ANDROID.USER_COEDIT | BS §55 | BS §55 | TA §61 | TA §61.2 | BS §55 | TA §61.5 | TA §61.6 | ADR-144 | M83 | TEST-RCN-001 | EV-RCN-001 |
| CONTRACT.RUNTIME.E2E | CAP.ANDROID.E2E_VERIFY | BS §56 | BS §56 | TA §62 | TA §62.2 | BS §56 | TA §62.6 | TA §62.9 | ADR-146, ADR-253 | M84 | TEST-E2E-001 | EV-E2E-001 |
| CONTRACT.RUNTIME.VERIFICATION | CAP.ANDROID.QUALITY_GATE | BS §57 | BS §57 | TA §64 | TA §64.5 | BS §57 | TA §64.5 | TA §64.6 | ADR-148 | M85 | TEST-VER-001 | EV-VER-001 |
| CONTRACT.RUNTIME.LOCALIZATION | CAP.ANDROID.REGRESSION_REPAIR | BS §62 | BS §62 | TA §63 | TA §63.4 | BS §62 | TA §63.4 | TA §63.5 | ADR-147 | M86 | TEST-LOC-001 | EV-LOC-001 |
| CONTRACT.RUNTIME.SUPPLY_CHAIN | CAP.ANDROID.SECURE_RELEASE | BS §58 | BS §58 | TA §70 | TA §70.4 | BS §58 | TA §70.4 | TA §70.6 | ADR-149 | M87 | TEST-SEC-001 | EV-SEC-001 |
| CONTRACT.RUNTIME.DEVICE_MATRIX | CAP.ANDROID.DEVICE_COVERAGE | BS §59 | BS §59 | TA §65 | TA §65.4 | BS §59 | TA §65.4 | TA §65.6 | ADR-150 | M88 | TEST-DEV-001 | EV-DEV-001 |
| CONTRACT.RUNTIME.DIRECTIVE | CAP.ANDROID.LIVE_STEER | BS §61 | BS §61 | TA §66 | TA §66.4 | BS §61 | TA §66.4 | TA §66.6 | ADR-145 | M89 | TEST-DIR-001 | EV-DIR-001 |
| CONTRACT.RUNTIME.DEBUGGER | CAP.ANDROID.LIVE_STEER | BS §63 | BS §63 | TA §67 | TA §67.2 | BS §63 | TA §67.5 | TA §67.6 | ADR-152 | M89 | TEST-DIR-001 | EV-DIR-001 |
| CONTRACT.RUNTIME.PROFILING | CAP.ANDROID.LIVE_STEER | BS §64 | BS §64 | TA §69 | TA §69.3 | BS §64 | TA §69.2 | TA §69.6 | ADR-153 | M90 | TEST-DIR-001 | EV-DIR-001 |
| CONTRACT.RUNTIME.TRIGGER | CAP.ANDROID.AUTOMATED_START | BS §60 | BS §60 | TA §68 | TA §68.4 | BS §60 | TA §68.4 | TA §68.6 | ADR-151 | M91 | TEST-TRG-001 | EV-TRG-001 |
| CONTRACT.RUNTIME.SPECULATION | CAP.ANDROID.QUALITY_GATE | BS §65 | BS §65 | TA §88 | TA §88.2 | BS §65 | TA §88.4 | TA §88.5 | ADR-156 | M92 | TEST-VER-001 | EV-VER-001 |
| CONTRACT.RUNTIME.SKILL | CAP.ANDROID.SKILL_WORKFLOW | BS §23 | BS §23 | TA §19 | TA §19.1 | BS §23 | TA §19.1 | TA §19.1 | ADR-154 | M66 | TEST-SKL-001 | EV-SKL-001 |
| CONTRACT.RUNTIME.REASONING | CAP.ANDROID.AUTONOMOUS_REASONING | BS §66 | BS §66 | TA §71 | TA §71.3 | BS §66 | TA §71.7 | TA §71.9 | ADR-167, ADR-168, ADR-169, ADR-170, ADR-171, ADR-218, ADR-262 | M94 | TEST-RSN-001 | EV-RSN-001 |
| CONTRACT.RUNTIME.DELIBERATION | CAP.ANDROID.DEEP_PROBLEM_SOLVING | BS §68 | BS §68 | TA §72 | TA §72.3 | BS §68 | TA §72.9 | TA §72.10 | ADR-172, ADR-173, ADR-174, ADR-175, ADR-176, ADR-177, ADR-178, ADR-179, ADR-184, ADR-218 | M95 | TEST-DEL-001 | EV-DEL-001 |
| CONTRACT.RUNTIME.INVARIANTS | CAP.ANDROID.CERTIFIED_RELEASE | BS §67 | BS §67 | TA §23 | TA §23.3 | BS §67 | TA §23.3 | BS §67.2 | ADR-157, ADR-262 | M93 | TEST-INV-001 | EV-INV-001 |
| CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | CAP.ANDROID.GENERATE | BS §70 | BS §70 | TA §74 | TA §74.1 | BS §70 | TA §74.2 | TA §74.3 | ADR-194 | M107 | TEST-GEN-001 | EV-GEN-001 |
| CONTRACT.RUNTIME.PREVIEW_SYNC | CAP.ANDROID.LIVE_PREVIEW | BS §71 | BS §71 | TA §75 | TA §75.1 | BS §71 | TA §75.2 | TA §75.3 | ADR-195 | M108 | TEST-PSYNC-001 | EV-PSYNC-001 |
| CONTRACT.RUNTIME.RESOURCE_INTEGRITY | CAP.ANDROID.RESOURCE_AWARE_AUTONOMY | BS §72 | BS §72 | TA §77 | TA §77.1 | BS §72 | TA §77.2 | TA §77.3 | ADR-218 | M111 | TEST-RESOURCE-001 | EV-RESOURCE-001 |
| CONTRACT.RUNTIME.AGENT_TRUST | CAP.ANDROID.TRUSTED_EXTENSIONS | BS §73 | BS §73 | TA §78 | TA §78.1 | BS §73 | TA §78.2 | TA §78.3 | ADR-198 | M112 | TEST-TRUST-001 | EV-TRUST-001 |
| CONTRACT.RUNTIME.CONTEXT_GOVERNANCE | CAP.ANDROID.CONTEXT_GOVERNANCE | BS §74 | BS §74 | TA §79 | TA §79.1 | BS §74 | TA §79.2 | TA §79.3 | ADR-199, ADR-219, ADR-254, ADR-256 | M113 | TEST-CONTEXT-001 | EV-CONTEXT-001 |
| CONTRACT.RUNTIME.ANDROID_INTEGRITY | CAP.ANDROID.RUNTIME_INTEGRITY | BS §75 | BS §75 | TA §80 | TA §80.1 | BS §75 | TA §80.2 | TA §80.3 | ADR-200 | M114 | TEST-INTEGRITY-001 | EV-INTEGRITY-001 |
| CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE | CAP.ANDROID.FRONTEND_CONTROL_PLANE | BS §76 | BS §76 | TA §81 | TA §81.1 | BS §76 | TA §81.2 | TA §81.3 | ADR-201 | M115 | TEST-FCP-001 | EV-FCP-001 |
| CONTRACT.RUNTIME.BACKGROUND_CONTINUITY | CAP.ANDROID.BACKGROUND_CONTINUITY | BS §77 | BS §77 | TA §82 | TA §82.1 | BS §77 | TA §82.2 | TA §82.3 | ADR-202, ADR-256 | M116 | TEST-BG-001 | EV-BG-001 |
| CONTRACT.RUNTIME.APK_EXPORT | CAP.ANDROID.APK_DELIVERY | BS §78 | BS §78 | TA §83 | TA §83.1 | BS §78 | TA §83.2 | TA §83.3 | ADR-203 | M117 | TEST-APK-001 | EV-APK-001 |
| CONTRACT.RUNTIME.PLATFORM_CAPABILITY | CAP.PLATFORM.CAPABILITY_TRUTH | BS §79 | BS §79 | TA §84 | TA §84.1 | BS §79 | TA §84.2 | TA §84.4 | ADR-206 | M118 | TEST-PLAT-001 | EV-PLAT-001 |
| CONTRACT.RUNTIME.AGENT_BUILDABILITY | CAP.ANDROID.CERTIFIED_RELEASE | BS §80 | BS §80 | N/A (INTERNAL predicate) | N/A (INTERNAL predicate) | BS §80 | N/A (INTERNAL predicate) | BS §80 | ADR-231, ADR-234, ADR-243, ADR-248, ADR-249, ADR-250, ADR-253, ADR-255 | M93 | TEST-INV-001 | EV-INV-001 |
| CONTRACT.RUNTIME.CONTENT_INTELLIGENCE | CAP.ANDROID.CONTENT_INTELLIGENCE | BS §81 | BS §81 | TA §85 | TA §85.1 | BS §81 | TA §85.3 | TA §85.4 | ADR-211 | M120 | TEST-CONTENT-001 | EV-CONTENT-001 |
| CONTRACT.RUNTIME.CONVERSATION_CONTEXT | CAP.ANDROID.CONVERSATION_CONTEXT | BS §82 | BS §82 | TA §86 | TA §86.1 | BS §82 | TA §86.2 | TA §86.3 | ADR-212, ADR-253, ADR-255 | M121 | TEST-CONV-001 | EV-CONV-001 |
| CONTRACT.RUNTIME.CHANGE_INTELLIGENCE | CAP.ANDROID.CHANGE_INTELLIGENCE | BS §83 | BS §83 | TA §87 | TA §87.1 | BS §83 | TA §87.5 | TA §87.6 | ADR-213 | M122 | TEST-CHANGE-001 | EV-CHANGE-001 |

Every section reference in this table is document-qualified. A reference is written `BS §n` or `BS §n.m` to address this build specification, and `TA §n` or `TA §n.m` to address the technical architecture. The document namespace is part of the reference identity: an unqualified `§n.m` is not resolvable, because the same number exists in both documents with different content.

The authoritative target domain of each edge is fixed:

| Edge | Target domain |
|---|---|
| Capability | `CAP.*` in §5.7 |
| Requirement | BS |
| Build spec | BS |
| Architecture | TA |
| Schema | TA |
| Authority | BS |
| Persistence | TA |
| Failure/recovery | TA, or BS when the recovery contract is normative rather than implemented |
| ADR | decision log |
| Milestone | development plan |
| Test | test id defined in §5.7 and the development plan |
| Evidence | evidence id defined in §5.7 and the development plan |

A reference resolving in a document other than its edge's target domain is a dangling reference even when the target exists in some other document. Existence is not identity.

A row with an empty cell is a forward break. A referenced section, subsection, ADR, milestone, capability, test id, or evidence id that does not exist is a dangling reference. Both fail certification per §67.11.


## 68. Deep Deliberation and Adaptive Reasoning Contract

**ContractId:** `CONTRACT.RUNTIME.DELIBERATION`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.DELIBERATION` (see §67.8)

**ContractId:** `CONTRACT.RUNTIME.REASONING`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.REASONING
- authoritySection: §66
- extendingSection: §68
- extensionType: adds_clauses
- extendedClauses: CLAUSE.DELIBERATE.RUNTIME_GRANTS_EFFORT, CLAUSE.DELIBERATE.SUFFICIENCY_NOT_CONFIDENCE, CLAUSE.DELIBERATE.EVIDENCE_PRODUCING, CLAUSE.DELIBERATE.CRITIC_NO_MUTATION, CLAUSE.DELIBERATE.ESCALATION_NOT_AUTHORITY, CLAUSE.DELIBERATE.CONTINUATION_DURABLE, CLAUSE.DELIBERATE.DIMINISHING_RETURN, CLAUSE.DELIBERATE.CAUSAL_ESCALATION, CLAUSE.DELIBERATE.NO_MUTATION_IN_PASS
- nonOverriddenClauses: CLAUSE.REASONING.ARTIFACT_ONLY, CLAUSE.REASONING.NO_AUTHORITY, CLAUSE.REASONING.AGENT_INVOCATION, CLAUSE.REASONING.MODE_WITHIN_POLICY, CLAUSE.REASONING.CHILD_CAPABILITY_CEILING, CLAUSE.REASONING.CHILD_RESOURCE_CEILING, CLAUSE.REASONING.HYPOTHESIS_EVIDENCE

This section extends §66 (the reasoning cycle) and §52 (the kernel loop). §66 remains the authority on what the reasoning cycle is and on the private-reasoning boundary. §52 remains the authority on the loop and on progress evaluation. This section adds how much reasoning the runtime performs before selecting an action. It defines no third loop and no new authority.

### 68.1 The gap addressed

§66 establishes that the agent reasons, and §52.3 establishes that the kernel evaluates progress. Neither specifies the decision that separates a competent engineer from a fast one: recognising that current understanding is insufficient and spending more effort before acting.

Without that contract, a single model response becomes the unit of intelligence. The agent produces a plausible strategy, executes it, and discovers the problem was misdiagnosed — repeatedly, because nothing required it to test a competing explanation first. Difficult Android defects are lost this way: a blank screen has four plausible causes, and guessing costs more than discriminating.

This section makes deliberation effort an explicit, runtime-granted, progress-governed, evidence-producing runtime activity. It carries no AI-usage budget: tokens, provider requests, monetary cost, reasoning tokens, pass counts, and elapsed duration are telemetry and never decide whether deliberation continues.

### 68.2 Deliberation boundary

Deliberation is bounded by the same boundary §66.2 establishes. Additional reasoning passes may be performed; verbatim private reasoning from those passes is never persisted, exposed, replayed, or cited. What the runtime retains per deliberation is a structured record:

> **Schema projection:** `DeliberationRecord` is defined in `nirman-schemas.md` §1.33. Owner: BS §68.2.

A record whose `passCount` exceeds one must contain one `continuationReasons` entry for each additional pass. Continuation without a stated reason is not admissible. Each continuation reason must identify the condition that justified another pass. This prevents unbounded thinking presented as diligence.

The runtime must never fabricate provider-reported reasoning usage. If the provider does not expose reasoning-token usage, the record must state `estimated` or `unavailable` in `accountingStatus`. Estimates are telemetry only and cannot satisfy a sufficiency or certification requirement. `reasoningUsage`, `resourceUsage`, `passCount`, and `toollessPassCount` are observational: no component may read them to authorize, deny, throttle, pause, or terminate a pass. `evidenceAcquisitionTriggers` records each observation-free pass that raised an `EvidenceAcquisitionTrigger` and what the following pass did about it.

This schema is the single canonical `DeliberationRecord` representation; the technical architecture (TA §72.3) implements this exact field set and must not invent alternative representations of any field.

### 68.3 The deliberation decision

At the `HYPOTHESIZE` and `STRATEGIZE` states of the §66.3 cycle, the runtime must decide whether current understanding is sufficient to proceed. The decision produces exactly one of:

| Decision | Meaning |
|---|---|
| PROCEED | Understanding is sufficient; continue to SELECT |
| DELIBERATE_MORE | Another reasoning pass is warranted |
| GATHER_EVIDENCE | A tool observation would resolve more than further reasoning |
| DELEGATE | A specialist worker is better suited to this question |
| BRANCH | Competing strategies are comparable and should be tried per §65 |
| ESCALATE | The question requires a human decision |

Inputs to the decision are goal and requirement uncertainty, hypothesis confidence spread, strategy disagreement, assessed risk, failure history for the surface, available validation evidence, architectural impact, change-surface size, current evidence state, execution progress, available execution capacity, provider capability, and task criticality. AI usage is not an input.

### 68.4 Deliberation continuity

Deliberation has no artificial token, request, monetary, pass-count, or wall-clock completion budget.

The runtime continues deliberation while additional reasoning can materially improve the task state.

Continuation MUST be governed by state change rather than expenditure.

A continuation is justified when at least one of:
- uncertainty remains materially unresolved;
- competing hypotheses remain unresolved;
- required evidence is missing;
- a discriminating observation is available;
- a strategy requires further analysis;
- new evidence invalidated the current interpretation;
- architectural impact remains unresolved.

Repeated reasoning without state progress MUST trigger evidence acquisition, hypothesis change, strategy change, delegation, or escalation.

This is a progress/liveness rule, not a usage budget.

### 68.5 The runtime grants the effort level

The agent may request an effort level. It may never grant its own. The deterministic runtime selects the granted level from the task requirements, uncertainty, assessed risk, provider capability, policy, and available execution capacity (physical resource integrity, §72), and records the decision. AI usage — tokens, requests, monetary cost, reasoning tokens — is telemetry and is never an input to the grant; there is no remaining-budget input and no authorization budget.

A request exceeding what policy or capacity permits is downgraded to the highest permitted level and recorded, never denied silently and never satisfied beyond the ceiling. This is the §33 authority principle applied to reasoning effort: the model proposes how hard to think; the runtime decides.

Every grant above the task's baseline level must record the observed condition that triggered it. An escalation whose `grantDecisionReason` cites no observed condition is not an adaptive escalation and must be rejected: effort level differing before and after is not evidence that the runtime recognised anything. This makes escalation causally auditable rather than merely observable.

Native provider reasoning and runtime deliberation are separate resources.

Provider-native reasoning increases computation within one model request. Runtime deliberation increases the number of progress-governed reasoning/evidence iterations across requests. Either may be used independently or together. Provider capability is an available capability, not an intelligence ceiling.

The runtime must never treat a provider's native reasoning effort as proof that runtime deliberation occurred.

### 68.6 Reasoning effort levels

| Level | Applies when | Bound |
|---|---|---|
| NORMAL | Routine change on a familiar surface | Single pass, no escalation |
| EXTENDED | Uncertainty remains after the first pass | Additional passes while progress continues, with evidence acquisition on every observation-free signal |
| DEEP | Competing hypotheses persist, or the change is high-risk | Hypothesis competition and adversarial critique required |
| EXHAUSTIVE | High-risk architectural or destructive change unresolved at DEEP | Candidate branching or escalation required at termination |

Escalation must be justified by a recorded condition, not by preference. De-escalation is permitted when uncertainty resolves. Effort level never alters permissions, evidence requirements, or authority.

The levels are behavioral contracts, not model-name aliases:

```text
NORMAL
    one reasoning pass.

EXTENDED
    additional passes are permitted while uncertainty remains and progress
    continues; an observation-free pass raises EvidenceAcquisitionTrigger.

DEEP
    competing hypotheses, discriminating tests, refutation attempts, and
    adversarial critique are mandatory.

EXHAUSTIVE
    DEEP behavior plus candidate branching or specialist escalation when
    unresolved high-risk uncertainty remains at termination.
```

Selecting a higher level does not require a different model. Selecting a stronger model does not automatically increase the effort level.

### 68.7 Sufficiency is not confidence

A stated model confidence value is never sufficient grounds to proceed. Sufficiency is a conjunction:

```text
sufficient = required evidence present
           AND uncertainty below threshold for the risk class
           AND strategy stable across the last pass
           AND validation plan defined
           AND no untested discriminating test available
```

For a high-risk architectural change the required evidence set must include architectural impact, dependency impact, affected-symbol analysis, a regression plan, and a validation plan. Reporting high confidence while any required element is absent is a defect, not a judgement call.

### 68.8 Deliberation passes produce evidence, not only prose

Deliberation is interleaved with observation rather than separated from it. A pass may read code, search symbols, inspect the impact graph, run a diagnostic, query the environment, or execute a discriminating test, then reason over what it observed.

A pass that acquires no new observation raises an `EvidenceAcquisitionTrigger`: the next pass MUST acquire evidence, change hypothesis or strategy, delegate, branch, or escalate rather than reason again over the same observation set, and the trigger and its resolution are recorded in `evidenceAcquisitionTriggers`. The trigger is a signal to obtain evidence, never a termination condition; no fixed observation-free pass ceiling exists, and no component may hardcode one. Anti-thrash protection comes from `DiminishingReturnDetector`, `RepeatedFailureDetector`, and `StrategyChangeRequired` (§68.13), not from a pass count. Evidence acquisition during deliberation is read-only or explicitly non-mutating: deliberation must not mutate project source, and a diagnostic that would mutate requires the ordinary authorization path of §66.7.

### 68.9 Hypothesis competition

At DEEP and above, hypotheses are evaluated in competition rather than sequentially. For a defect with multiple plausible causes the runtime must enumerate candidates, define a discriminating test per candidate, rank candidates by the cost and decisiveness of their test, execute the most decisive affordable test, and reject candidates the evidence refutes.

Untargeted repair while an untested discriminating test remains available is prohibited by §66.6. This section adds that at DEEP the runtime must attempt to *refute* rather than merely to confirm: a pass that only seeks support for the leading hypothesis has not competed it.

### 68.10 Adversarial strategy critique

At DEEP and above, a selected candidate strategy must pass an adversarial critique before authorization. The critique asks what would make the strategy wrong, searches for a counterexample, and produces either a rejection finding or a set of evidence requests.

The critic produces findings and evidence requests only. It has no mutation capability, no authority to approve, and no capability to mark work complete. Critique is mandatory for architectural decisions, destructive migrations, security-relevant changes, concurrency changes, state-machine changes, authentication changes, data migrations, and release packaging. As formalized in the `StrategyCritic` Pre-Implementation Counterfactual Fault Audit (technical architecture §72.7), the critique must explicitly evaluate five operational hazards before strategy authorization: (1) schema regression, (2) lifecycle mismatch, (3) concurrency race hazards, (4) offline-first divergence, and (5) dependency breaking changes. The presence of any unmitigated operational hazard blocks strategy authorization and forces causal strategy revision.

### 68.11 Model escalation without authority escalation

Deliberation may escalate the model, not the permissions. Routing considers problem complexity, required reasoning effort, context capacity, tool-call capability, vision requirement, coding capability, historical failure rate for the surface, provider health, latency, measured attention reliability, and privacy policy — extending the model routing of §23.10 rather than replacing it. Price is not a routing input; AI usage is telemetry (§72).

A stronger or specialist model receives exactly the same permission ceiling, the same evidence requirements, and the same authority path as the model it replaced. Escalation changes who is asked, never what is allowed.

### 68.12 Deliberation continuation

A provider request is not the unit of deliberation. A `DeliberationSession` spans multiple model requests, tool observations, and context reconstructions, and must survive context compaction, provider failover, and runtime restart.

Continuation state comprises the deliberation revision, the reasoning objective, active hypotheses with their states, evidence acquired so far, strategies already rejected with reasons, the current effort level, current evidence state, and execution progress. Compaction must preserve this state, per the constraint-priority rule of §53.3: a compaction that discards active hypotheses or rejected-strategy records has reset the agent's thinking and is a defect.

### 68.13 Diminishing-return detection

Each pass must record measurable movement: uncertainty change, evidence added, hypotheses eliminated, and strategy stability. When movement falls below `diminishingReturnThreshold` across consecutive passes, the runtime must classify the deliberation `NO_PROGRESS` and stop reasoning in place.

`diminishingReturnThreshold` is configuration. No component may hardcode a pass count for `NO_PROGRESS`; the classification is a function of the configured threshold, the measured movement, and consecutive-pass semantics. A runtime whose behavior does not change with the configured value has not implemented detection.

On `NO_PROGRESS` the runtime must acquire evidence, escalate the model, branch candidates, delegate, or escalate to a human decision. Continuing to reason without one of those changes is prohibited. `RepeatedFailureDetector` classifies a strategy retried against unchanged evidence, uncertainty, and constraints as `StrategyChangeRequired`; the runtime must then change strategy, acquire evidence, delegate, branch, or escalate. These detectors, not a pass count or usage figure, are the only anti-thrash mechanisms. This connects to the stall detection of §29.4 and the progress evaluation of §52.3, which remain the authorities on task-level stall; this section governs stall within a single deliberation.

### 68.14 Termination

Every deliberation terminates in exactly one recorded outcome: `SUFFICIENT`, `NO_PROGRESS`, `ESCALATED`, or `ABANDONED`. No outcome exists for AI-usage exhaustion: tokens, requests, monetary cost, reasoning tokens, pass counts, and elapsed autonomous-goal duration are never termination conditions. Deliberation ends by checkpointing its session and returning control to the kernel.

`NO_PROGRESS` must never be reported as sufficiency, and must never silently permit execution of the leading strategy as though it had been validated. Terminating without sufficiency yields a cycle termination state of `WAITING`, `SAFELY_FAILED`, or `ESCALATED` per §66.4.

### 68.15 Skill reasoning requirements

A skill declares the deliberation it requires, so effort is a property of the work rather than a guess:

> **Schema projection:** `SkillDeliberationProfile` is defined in `nirman-schemas.md` §1.34. Owner: BS §68.15.

A skill for a data-layer migration may require DEEP effort with schema analysis, migration compatibility, data-loss analysis, a rollback plan, and a test strategy as required evidence. The runtime must honour a declared minimum effort level, and must refuse to execute a skill whose required evidence kinds are unavailable in the current environment rather than proceeding with less.

### 68.16 Acceptance criteria

The deliberation contract is satisfied only when an agent request for a higher effort level is granted, downgraded, or denied by the runtime and never self-granted; when each additional pass records a reason for continuation; when an observation-free pass raises an evidence-acquisition trigger and the following pass acquires evidence or changes approach rather than reasoning again over the same observations; when no deliberation is terminated, paused, throttled, or downgraded because of token, request, monetary, reasoning-token, pass-count, or elapsed-duration usage while progress remains possible; when a high-risk change cannot proceed on stated confidence while a required evidence element is missing; when competing hypotheses are refuted by discriminating tests rather than confirmed by preference; when an adversarial critique produces findings without mutating the project; when no project mutation occurs anywhere between deliberation entry and the authorization grant; when every escalation records the observed condition that caused it; when a stronger model inherits the identical permission ceiling; when a deliberation session survives context compaction with its hypotheses and rejected strategies intact; when diminishing returns force a change of approach rather than further reasoning; and when a deliberation that ends without sufficiency never presents its leading strategy as validated.

## 69. Intent-Driven Android Synthesis and Truthful Live Preview Contract

**ContractId:** `CONTRACT.RUNTIME.PROMPT_CONTRACT`  
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.PROMPT_CONTRACT` (see BS §67.8)

**ContractId:** `CONTRACT.RUNTIME.SCOPE`  
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.SCOPE
- authoritySection: §5
- extendingSection: §69
- extensionType: adds_clauses
- extendedClauses: CLAUSE.PROMPT_CONTRACT.NO_TEMPLATE_CATALOG, CLAUSE.PROMPT_CONTRACT.NO_FAKE_EXECUTION, CLAUSE.PROMPT_CONTRACT.VERIFIED_ONLY_COMPLETION
- nonOverriddenClauses: CLAUSE.SCOPE.ANDROID_ONLY_TARGET, CLAUSE.SCOPE.NO_NON_ANDROID_DELIVERABLE

**Contract scope:** This section extends the existing Android scope, end-to-end verification, reasoning, and evidence contracts. It does not introduce another generated target or a user-facing template system.

### 69.1 No-template product invariant

Nirman MUST begin every new Android application session from the user’s intent, product concept, natural-language requirements, optional screenshots, supplied assets, device requirements, privacy constraints, and requested integrations. The user MUST NOT be required to choose an app archetype, framework, technology, starter template, or project template.

The technology resolver MUST infer and compose the Android implementation from evidence. It may select native Android, Kotlin/Compose, Java/Views, mixed Kotlin/Java, or a native Android project with NDK/CMake modules when required (ADR-257). These are implementation strategies, not user-facing choices or templates.

Internal bootstraps, dependency starters, component libraries, generated resource scaffolds, and build profiles MAY be used to make construction reliable. They MUST remain implementation details, MUST be selected by the runtime, and MUST NOT constrain the user’s app concept or be presented as the source of the product design.

A session is non-compliant if a worker asks the user to select a framework or template merely because the resolver has not completed its analysis. The correct behavior is to continue intent interpretation, request only product-requirement ambiguity, or choose and record a technology plan autonomously.

### 69.2 IntentSynthesisPromptContract

All system, coordinator, worker, skill, and deliberation prompts that can influence Android construction MUST conform to an `IntentSynthesisPromptContract`. The prompt contract MUST require the model to:

1. Extract user goals, user-visible behavior, screens, navigation, data, integrations, device capabilities, accessibility, branding, privacy, and release requirements.
2. Separate user facts from model inferences, assumptions, alternatives, and unresolved uncertainty.
3. Propose an Android technology plan without asking the user to choose a framework or template.
4. Treat any internal bootstrap as replaceable implementation machinery rather than a product limitation.
5. Produce schema-validated proposals for requirements, architecture, mutations, tools, tests, preview actions, recovery, and evidence.
6. Identify the smallest safe next action and the evidence required to evaluate it.
7. Never claim that predicted, simulated, proposed, or model-generated work was executed or verified.
8. Never authorize a tool, permission, mutation, process, preview, or artifact promotion through prompt text.

Worker prompts MUST receive the current contract version, project revision, checkpoint, relevant evidence, assigned scope, allowed capabilities, and unresolved questions. They MUST NOT replace the contract with a template-specific assumption or silently change the generated target.

- `AndroidDomainVocabularyExpander` — The domain taxonomy service that expands colloquial user UI/UX descriptions into canonical Android Jetpack components and design tokens.
- `DisjointIntentGraph` — The typed multi-intent graph separating construction, repair, and delivery branches.

**Domain vocabulary expansion.** Before requirement synthesis produces an architecture proposal, `AndroidDomainVocabularyExpander` translates informal, colloquial user descriptions into canonical Android Jetpack primitives, Material 3 design tokens, and framework APIs:

| User Expression | Expanded Canonical Android Jetpack Domain Component | Architectural Implementation Primitive |
|---|---|---|
| "bottom bar with tabs" | NavigationBar with NavigationBarItem | Material 3 `androidx.compose.material3.NavigationBar` |
| "top tabs / sub-views" | PrimaryTabRow with Tab | Material 3 `androidx.compose.material3.PrimaryTabRow` |
| "pull to refresh" | PullToRefreshBox | AndroidX Compose `PullToRefreshBox` with `rememberPullToRefreshState` |
| "save data offline" | Room Relational Database | AndroidX Room `@Database`, `@Entity`, `@Dao` with `StateFlow` queries |
| "key-value settings / toggles" | DataStore Preferences | AndroidX DataStore `preferencesDataStore` |
| "sync in background" | WorkManager background execution | AndroidX WorkManager task execution with network constraints |
| "infinite scrolling list" | LazyColumn with pagination | AndroidX Compose `LazyColumn` with state-backed scroll observation |
| "swipe to delete / archive" | SwipeToDismissBox | AndroidX Compose `SwipeToDismissBox` with dismiss direction |
| "floating action button" | FloatingActionButton | Material 3 `FloatingActionButton` anchored to Scaffold |
| "collapsible top header" | TopAppBar with scroll behavior | Material 3 `TopAppBarDefaults.pinnedScrollBehavior()` |

**Multi-intent detection and disjoint graph decomposition.** A prompt that combines multiple distinct goals MUST NOT be treated as a single unstructured task. The intent parser decomposes compound user instructions into a typed `DisjointIntentGraph`:
- `CONSTRUCTION_INTENT`: Adding new capabilities, data models, or user screens.
- `REPAIR_INTENT`: Fixing runtime crashes, regressions, or broken behavior.
- `DELIVERY_INTENT`: Compiling release packages, signing APKs, or generating AAB bundles.
When both a `REPAIR_INTENT` and a `DELIVERY_INTENT` exist in the same user request, the runtime imposes a hard serialization barrier: the repair intent MUST reach validated, committed evidence before delivery actions are admitted.

**Entity extraction pipeline.** Intent extraction structures application concepts into five closed entity classes:
1. `ScreenEntity`: Screen identifier, route name, navigation tier (top-level vs detail), UI layout archetype.
2. `DataEntity`: Entity name, primary key, properties, typed data fields, relationships (1:1, 1:N, N:M), persistence tier.
3. `ActionEntity`: User interaction trigger (click, swipe, input), state transition, expected observable post-condition.
4. `PermissionEntity`: Android runtime permission string, justification rationale, graceful denial fallback path.
5. `IntegrationEntity`: Remote REST endpoint, HTTP method, authentication mechanism, offline caching requirement.

**Intent confidence scoring.** Extracted user intent MUST carry an `intentConfidenceScore` $\in [0.0, 1.0]$ derived from syntactic clarity and domain coverage. A stated model confidence alone NEVER satisfies sufficiency (BS §68.7). If `intentConfidenceScore < 0.85` or prompt ambiguity $> 0.20$, autonomous code generation is prohibited; the runtime MUST enter the clarification gate of BS §69.11.

**Companion requirement expansion and persona inference.** Intent extraction is augmented by `ImplicitRequirementMiner` (TA §73.15.1), which injects required companion requirements (e.g. login implies logout and password reset; entity collection implies empty and loading states), and `PersonaInferenceEngine` (TA §73.15.4), which derives target user ergonomic constraints (touch target sizing, reachability, accessibility baselines). Canonical domain entity relationships and state transitions are informed offline by `AndroidDomainKnowledgeCatalog` (TA §73.15.5) without violating `CLAUSE.PROMPT_CONTRACT.NO_TEMPLATE_CATALOG`.

### 69.3 Construction and preview truth labels

Every plan item, command, file change, preview update, test result, and artifact claim MUST carry one of these execution truth labels:

| Label | Meaning | May satisfy completion evidence? |
|---|---|---:|
| `PREDICTED` | Model or runtime forecast; no action has occurred | No |
| `SIMULATED` | Dry-run result produced without mutation or execution | No |
| `REQUESTED` | An action has been authorized or queued but has not completed | No |
| `OBSERVED` | A supervised process, device, preview, or validator produced a result | Only when the evidence kind allows observation |
| `VERIFIED` | An independent validator confirmed the observed result against a requirement | Yes |
| `STALE` | Evidence belongs to an older revision, checkpoint, emulator state, or environment | No |
| `INVALIDATED` | Previously valid evidence was invalidated by a relevant change | No |

The UI MUST never render `PREDICTED`, `SIMULATED`, or `REQUESTED` as a running application, passed test, completed task, or verified artifact.

### 69.4 Revision-bound PreviewRevision

> **Schema projection:** `PreviewRevision` is defined in `nirman-schemas.md` §1.35. Owner: BS §69.4.

Every preview panel state MUST be represented by a revision-bound `PreviewRevision` with exactly the fields of the `PreviewRevision` block named below (technical architecture §73.3 cites the same block; the technical architecture §36.4 preview-current predicate reads only these names).

A preview is current only when its active branch, project revision, promotion lineage, checkpoint, source fingerprint, contract version, technology plan, asset manifest, artifact fingerprint, emulator state fingerprint, application state fingerprint, and environment state fingerprint are compatible with the active session. "Newest revision" is never sufficient to establish authority. A preview with a mismatched or unknown identity MUST be labelled `STALE` and MUST NOT satisfy completion.

The runtime pipeline of technical architecture §73.4 projects onto the durable authority state (`previewAuthorityState`, `nirman-schemas.md` §1.35) as follows:

| Pipeline stage (technical architecture §73.4) | `previewAuthorityState` |
|---|---|
| `NOT_REQUESTED` | — (no preview request exists; no authority state) |
| `REQUEST_AUTHORIZED` | `REQUESTED` |
| `BUILDING`, `BUILD_OBSERVED` | `BUILDING` |
| `INSTALLING`, `INSTALL_OBSERVED` | `INSTALLING` |
| `LAUNCHING` | `LAUNCHING` |
| `RUNNING_OBSERVED`, `INTERACTION_OBSERVED`, `VALIDATING` | `OBSERVING` |
| `PROMOTED_CURRENT` | `CONNECTED` |
| `FAILED_CANDIDATE` | `BLOCKED` |
| `STALE` | `STALE` |
| `INVALIDATED` | `INVALIDATED` |
| `RECOVERING` | `LOST` |

### 69.4.1 Canonical Android Preview Runtime Contract

Every Android preview MUST resolve through exactly one canonical runtime chain, and every
stage of that chain is a mapping onto an existing canonical identity:

| Stage | Canonical identity |
|---|---|
| ConstructionRevision | `ProjectRevisionId` / the latest committed `ConstructionTransaction` |
| BuildArtifact | `ArtifactSet` / `ArtifactRecord` plus `AndroidBuildObservation` |
| BuildArtifactValidated | `ValidationResult` |
| InstallTransaction, InstallTransactionCommitted | install effects carried by `ExternalEffectRecord` plus device-transaction state (`DeviceTransaction.observationState` advancing to `INSTALLED`) |
| LaunchSession | the launch session identity `LaunchSession` (`nirman-schemas.md` §2.136) |
| LaunchTransactionCommitted | the launch effect's commit: the launch `ExternalEffectRecord` committed with `LaunchSession.committedAt` (`nirman-schemas.md` §2.136) written and `DeviceTransaction.observationState` (`nirman-schemas.md` §2.35) at `LAUNCHED` |
| AndroidApplicationProcess | `applicationProcessId` |
| RuntimeStateObservation | `AndroidRuntimeObservation` |
| FrameCapture | an `AndroidDeviceAdapter` operation |
| FrameStamp | `FrameStamp` (`nirman-schemas.md` §2.137) — volatile transport metadata, not durable evidence |
| RenderTransport, PreviewHost, PreviewProjection, EvidenceRecord | these identities remain canonical as already defined |

No stage may substitute simulated UI, source rendering, detached emulator windows,
synthetic screenshots, or model-generated state for the canonical live runtime.

The preview MUST remain REQUESTED, BUILDING, INSTALLING, or LAUNCHING until the
corresponding observed state exists. A successful build without a validated artifact,
a committed install transaction, and a committed launch transaction cannot advance
the preview beyond `INSTALLING`.

A frame is displayable only when all of the following identities match:
- projectRevisionId
- checkpointId
- artifactFingerprint
- emulatorSessionId
- deviceStateFingerprint
- applicationStateFingerprint
- previewRevisionId
- frameSequence

A mismatch produces STALE or INVALIDATED state and MUST NOT paint into the current
preview surface.

A frame without a corresponding runtime observation is non-authoritative and may
only be stored as diagnostic telemetry.

### 69.5 Live preview panel layout

The default preview surface MUST show the Android application beside its execution and evidence context. It MUST provide:

| Panel region | Required information |
|---|---|
| Application viewport | Actual frame stream from the Nirman-managed headless local Android emulator rendered inside the WinUI Preview surface; emulator identity; orientation; density; API level; runtime/session identity |
| Revision header | Project revision, checkpoint, PreviewRevision, source fingerprint, artifact ID, and truth label |
| Execution timeline | Contract stage, task, worker, skill, command, observation, and next action |
| Build/install strip | Build variant, build status, install status, package ID, launch status, and timestamps |
| Evidence drawer | Tests, screenshots, Logcat, UI-hierarchy, accessibility, performance, security, and artifact evidence linked to the revision |
| Recovery banner | Candidate failure, last-known-good revision, recovery strategy, and current recovery state |
| Preview controls | Start, stop, reload, reinstall, capture, device selection, compare revision, and open evidence |

The panel MUST distinguish the last-known-good preview from a broken or incomplete candidate. It MUST never silently replace a valid preview with a predicted screen or a failed candidate.

### 69.6 Evidence-based preview transitions

Every preview update MUST be admitted through the canonical `PreviewSyncEvent` and applied by one `PreviewProjectionReducer`; agents, workers, build services, device services, evidence producers, and the UI may emit or consume events but cannot mutate the preview projection directly.

A preview update follows this sequence:

The canonical Preview viewport MUST be an embedded projection of the running Android application, not a screenshot simulation, HTML recreation, source-code rendering, or detached emulator window.

The emulator rendering surface and its input channel MUST remain inside the Nirman Preview experience. A user must be able to see and interact with the generated Android application without opening a separate emulator window or connecting a physical phone.

```text
Intent/contract accepted
    → plan and mutation authorized
    → transaction checkpoint created
    → source revision committed
    → Android build observed
    → install observed
    → process launch observed
    → emulator rendering session established
    → embedded Preview viewport observed
    → user-like interaction channel established
    → runtime interaction observed
    → screenshot/Logcat/test evidence captured
    → revision validated
    → PreviewRevision promoted
```

A preview cannot become `LIVE` merely because an APK launched. Nirman MUST establish that the running application's rendering surface is being projected into the Nirman Preview viewport and that the declared interaction channel targets that running application instance.

Each transition MUST produce a durable event and evidence reference. A model statement such as “the app is now running” is not sufficient. `RUNNING` may be displayed only after a supervised launch or reload has been observed for the declared device and revision.

### 69.7 Step-by-step preview stages

Nirman SHOULD expose meaningful validated stages rather than streaming every token or unverified file prediction:

| Stage | Minimum proof before display as completed |
|---|---|
| Intent understood | Contract schema validation and extracted requirement record |
| Product shell | Source revision committed; build/install/launch observed |
| Branding | AssetManifest integrated; asset preview observed; asset checks passed |
| Navigation | Declared routes or destinations exercised on the device/emulator |
| Core behavior | Acceptance scenarios observed and required assertions pass |
| Data/integrations | Declared request/response schemas, local or authorized integration tests, operationality dimensions, and error states observed |
| Android capabilities | Relevant permission, device API, background, or service behavior observed |
| Quality revision | Independent visual, accessibility, security, performance, and regression results |
| Release candidate | APK exists, checksum and artifact inspection pass, launch evidence is linked; optional AAB is included only when the declared packaging profile requires it |

An incomplete stage MAY be shown as in progress, predicted, simulated, blocked, or recovering, but MUST NOT be shown as completed.

### 69.8 Last-known-good and stale-candidate behavior

Before a candidate preview is installed or promoted, Nirman MUST retain the last-known-good `PreviewRevision` and its checkpoint. If build, install, launch, runtime, visual, or validation evidence fails, the candidate MUST remain visible as failed or recovering while the last-known-good preview remains available.

Rollback or repair MUST invalidate only the affected candidate evidence and MUST preserve the known-good evidence. A new preview may be promoted only after it satisfies the revision identity checks and the declared preview evidence gate.

### 69.9 Acceptance criteria

1. A new Android session can be created from an intent and optional screenshots without exposing a template or framework picker.
2. Prompt and worker contract fixtures reject template-selection instructions and non-Android target proposals.
3. An internal bootstrap, if used, is not exposed as a user-facing app archetype or technology requirement.
4. Every preview state identifies project revision, checkpoint, source fingerprint, device, artifact, truth label, and evidence.
5. Predicted, simulated, requested, stale, and invalidated states cannot satisfy completion.
6. The live panel shows the actual observed Nirman-managed local Android emulator state beside the execution timeline and evidence.
7. A failed candidate cannot replace the last-known-good preview.
8. Closing or reconnecting the UI does not change preview truth or revision identity.
9. A user can compare preview revisions and open the evidence that caused a promotion, invalidation, recovery, or rollback.
10. The final APK release report proves that the promoted preview corresponds to the packaged source revision and current asset manifest.

### 69.10 Runtime-certification and hidden-human-dependency boundary

The documentation contract and its verifier certify documentation identity, authority, traceability, and selected semantic rules only. They MUST NOT be presented as proof that the WinUI 3 host, Rust control plane, Windows isolation, provider bridge, Android toolchain, Nirman-managed local Android emulator workflow, preview, recovery loop, or APK artifact is implemented.

Runtime certification is a separate evidence class. It MUST include schema and migration tests, reducer and illegal-state tests, transaction and lease tests, Windows process and IPC tests, provider fixtures, Android build and Nirman-managed local Android emulator fixtures, preview truth tests, APK inspection, failure injection, restart recovery, self-development rollback, and hidden-human-dependency fixtures.

A hidden-human dependency includes an unclassified terminal prompt, provider login, device unlock, package-manager confirmation, signing selection, missing environment variable, GUI-only installer, external-service acceptance, or suppressed approval notification. A dialog raised by the Nirman-managed local Android emulator or by the application running in it — runtime permission, crash, ANR, keyguard, setup wizard, intent chooser — is not a hidden-human dependency: the device adapter handles it under the session's `DeviceHygienePolicy` (technical architecture §73.12; ADR-225), and a dialog no rule matches is a classified failure, not a `USER_REQUIRED` decision. USER_REQUIRED MUST NOT be emitted merely because an autonomous recovery attempt failed. Before USER_REQUIRED, automaticPathsAttempted MUST be complete and the runtime MUST record why each applicable path was unavailable, unauthorized, unsafe, or unsuccessful. A task MUST complete through an explicitly authorized automatic action, create a durable `USER_REQUIRED` decision on the affected requirement while independent requirements continue (§29.4), or enter a truthful blocked state; it MUST NOT remain silently running.

### 69.11 Clarification gate and assumption recording

Ambiguity in a user instruction is resolved by one of exactly two outcomes: a clarifying question asked before generation begins, or a recorded assumption in the intent model. Silent resolution is prohibited — an ambiguity that is neither asked nor recorded is a defect.

Nirman MUST ask a clarifying question when the ambiguity affects any of:

| Category | Example |
|---|---|
| Primary user goal | What the application is fundamentally for |
| Critical navigation structure | Tabs, drawer, or discrete screens |
| The application's distinguishing behavior | What "streak" means for a habit tracker |
| Security, authentication, or personal data | Whether accounts or sensitive data are involved |

Nirman MUST NOT ask, and MUST default silently while recording the assumption, for:

| Category | Default |
|---|---|
| Secondary color shades | Derived from the resolved theme |
| Icon selection where function is clear | Standard Material icon for the role |
| Non-critical label phrasing | Conventional Android wording |
| Spacing within the established grid | The grid value |

Clarifying questions MUST be batched and asked once, before generation begins, with a maximum of four questions. Interrupting mid-run to ask what could have been asked at the start is a defect, because it converts an autonomous session into an attended one.

When more than four MUST-ask candidates exist, the dependent requirements each candidate governs MUST be determined from the recorded dependencies before ordering. The runtime MUST order candidates by the following key and ask the first four: (1) greater count of `dependentRequirementIds` first; (2) greater count of dependent requirements with mandatory status first, where mandatory status follows §42.1; (3) category rank — PRIMARY_GOAL first, then SECURITY_OR_PERSONAL_DATA, then DISTINGUISHING_BEHAVIOR, then NAVIGATION_STRUCTURE; (4) lexicographically smallest `clarificationId` first. The same candidate set and requirement state MUST always produce the same four. No model output participates in this ordering, which MUST be recomputable from the `ClarificationRecord` fields and the recorded requirement statuses.

Every ambiguity resolved by default MUST be written to the intent model's `assumptions` field with the alternative that was not chosen, so the user can see and revise it. Every ambiguity that is neither asked nor defaulted MUST be written to `unresolved ambiguities` and MUST NOT be treated as settled.

A clarifying question is a proposal, not an authority act. The model proposes the question; it does not thereby acquire the right to decide the answer, widen scope, or treat an unanswered question as permission (CLAUSE.AUTHORITY.MODEL_PROPOSES applies unchanged).

A domain term whose meaning materially changes the data model — "streak", "active user", "recent", "nearby", "archived" — is a primary-goal ambiguity, not a labeling detail, and belongs in the MUST-ask set.

> **Schema projection:** `ClarificationRecord` is defined in `nirman-schemas.md` §1.76. Owner: BS §69.11.

A question with nobody to answer it does not stall the goal (ADR-225). Every MUST-ask question is a `ClarificationRecord` that carries a `recordedDefault` at the moment it is asked — the conservative option for the security, authentication, and personal-data category (no accounts, no sensitive data, local storage), the conventional Android structure otherwise — and the `dependentRequirementIds` the answer governs. The runtime continues every requirement that does not depend on the answer immediately; when the session's answer-wait policy elapses without an answer, the runtime proceeds on the `recordedDefault`, marks the record `PROCEEDED_ON_DEFAULT`, sets the dependent requirements `ASSUMED` in the uncertainty registry (§52.13), and shows the assumption in the intent model exactly like a silent default. An answer that arrives later is a `refocus` runtime directive (§61) that replans the dependent requirements without a restart. Only a primary-goal ambiguity whose default would produce a different application — not a different variant of the same application — remains `USER_REQUIRED`, and that decision names the `ClarificationRecord` and the automatic paths that did not apply (`automaticPathsAttempted`).

- `PlanCompletenessValidator` — The deterministic validator that verifies construction plan completeness before worker code execution opens.

**Pre-execution plan completeness validation.** Before any worker process is dispatched to modify project source code, `PlanCompletenessValidator` enforces four non-negotiable structural invariants:
1. *Navigation completeness:* Every navigation action in the proposed `ScreenGraph` must resolve to an existing `@Composable` destination; orphan navigation calls are rejected.
2. *Storage schema completeness:* Every persistent property declared in a screen model or ViewModel must map to a concrete column in a Room `@Entity` or a typed key in DataStore.
3. *Permission completeness:* Every hardware API or protected Android service invoked in the plan must have a declared `<uses-permission>` in `AndroidManifest.xml` and an in-app runtime permission check.
4. *Scenario coverage completeness:* Every requirement in the `AndroidConstructionContract` must bind to at least one evaluable test scenario in `ScenarioRegistry`.
5. *Requirement conflict absence:* No unresolved semantic or architectural contradictions flagged by `RequirementConflictDetector` (TA §73.15.2) may remain in the contract.
6. *Requirement testability:* Every admitted requirement must have observable post-conditions on Android verified by `RequirementTestabilityScorer` (TA §73.15.3).

## 70. Integration Boundary Contract

**ContractId:** `CONTRACT.RUNTIME.INTEGRATION_BOUNDARY`
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.INTEGRATION_BOUNDARY` (see §67.8)

This cross-cutting contract applies to operations that cross an IPC, process, worker, workspace, persistence, provider, device, artifact, credential, signing, external-service, or documentation-verification boundary. It is a reference envelope, not a replacement for any specialized contract. It MUST reference the authoritative payload schema, lifecycle state, authority, transaction, evidence, validation, and downstream-effect contracts rather than redefining them.

> **Schema projection:** `IntegrationBoundaryContract` is defined in `nirman-schemas.md` §1.36. Owner: BS §70.

For an applicable boundary operation, the contract resolves this chain:

```text
SOURCE
  → CONTRACT
  → ADAPTER / BRIDGE
  → AUTHORITY
  → STATE
  → OPERATION
  → OBSERVATION
  → EVIDENCE
  → VALIDATION
  → DOWNSTREAM EFFECT
```

`SOURCE`, `CONTRACT`, `ADAPTER / BRIDGE`, `AUTHORITY`, `STATE`, and `OPERATION` are references to the participating entities and their authoritative contracts. `OBSERVATION` and `EVIDENCE` MUST preserve the execution-truth distinction between `PREDICTED`, `SIMULATED`, `REQUESTED`, `OBSERVED`, `VERIFIED`, `STALE`, and `INVALIDATED`. `VALIDATION` resolves to the applicable independent validator and policy. `DOWNSTREAM EFFECT` records the resulting local commit, emulator state, external effect, projection update, artifact transition, or documentation-certification result.

An inapplicable stage MUST be represented by `applicability: not_applicable` and a reason. A read-only in-process helper need not manufacture an external-effect record, but no boundary may use inapplicability to avoid a required permission, authority, evidence, compatibility, or invalidation link. A boundary envelope references `IntegrationOperationality`, `ExternalEffectRecord`, `PreviewRevision`, `OperationCapability`, `ProviderContextEnvelope`, `ArtifactSet`, `SigningIdentityBinding`, and `DocumentationCertificationReport` when those specialized contracts apply. It does not create a second lifecycle, transaction, evidence, preview, provider, skill, artifact, signing, or completion authority. A boundary whose destination is a supporting Android service integration is satisfied only when the referenced `IntegrationOperationality.aggregateState` meets the integration's declared `requiredOperationality` (§5.7.5; technical architecture §74.1); a boundary fixture that passes with `aggregateState` below `requiredOperationality` is vacuous and MUST be rejected. For external integrations crossing integration boundaries, boundary validation requires deterministic coverage of applicable fault modes via `ContractDoubleScenario` (technical architecture §74.1, SCHEMAS §2.132; ADR-258) before mock-assisted verification is accepted. Evidence produced from such doubles carries the `DOUBLE_BACKED` evidence label and cannot promote a real integration to `FUNCTIONAL`.

Every boundary operation MUST be idempotent or explicitly non-idempotent with a declared compensation/reconciliation rule. Unknown outcomes MUST remain durable and MUST be reconciled before retrying an external or device effect. Cancellation propagates through the operation’s descendants. Timeout, retry, failure, recovery, validation, and invalidation references are required for every applicable boundary. The UI, model, worker, adapter, bridge, and verifier may propose or report outcomes but cannot approve a boundary effect or promote its downstream state.

### 70.1 Acceptance criteria

A boundary fixture must prove that source and destination identity, schema and protocol version, adapter or bridge, authority, operation, transaction domain, correlation and idempotency, lifecycle policy, observation, evidence, validation, downstream effect, failure/recovery, compatibility, and invalidation references are all resolvable. It must reject an envelope that redefines a specialized authority, fabricates verified evidence, retries an unknown external outcome without reconciliation, omits a required applicability reason, or allows a stale source or contract version to produce a current downstream effect.

## 71. Preview Synchronization Protocol

**ContractId:** `CONTRACT.RUNTIME.PREVIEW_SYNC`
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.PREVIEW_SYNC` (see BS §67.8)

This contract defines how the user’s chat instruction and autonomous agent activity become a truthful live Android preview projection. It extends the existing intent, execution, evidence, preview, and integration-boundary contracts. It creates no second preview authority: `PreviewCoordinator` remains the sole service that creates, reloads, installs, invalidates, rolls back, or promotes a preview, and the deterministic runtime remains the sole lifecycle and evidence authority.

### 71.0 Adapter binding

### 71.0.1 Transport defaults, diagnostics, and guarantees

The following categories MUST remain distinct:

| Category | Meaning | Authority |
|---|---|---|
| Transport default | Initial operating value for a transport instance | `RenderTransport` |
| Diagnostic threshold | Value used to classify frame or stream degradation | `RenderPipelineWatchdog` |
| Fixture threshold | Acceptance value for one declared Windows hardware and emulator profile | Named milestone fixture |
| Runtime adaptation trigger | Condition that may select recovery, transport adaptation, or resource adaptation | Existing preview/resource authority |
| Product guarantee | General user-visible performance promise | Forbidden unless backed by named evidence and a declared hardware/profile scope |

The baseline `maxFrameRate`, ring depth, `DROP_OLDEST` policy, stale interval, and transport upgrade ceiling are transport configuration and diagnostic inputs. They are not universal product guarantees.

A fixture-specific performance result is valid only for the declared Windows hardware profile, emulator profile, system image, toolchain lock, transport version, policy version, and source revision. It MUST NOT be generalized to all supported Windows machines or Android projects.

Changing a transport default MUST NOT change preview identity, evidence, promotion, completion, or stale-event semantics.

`CONTRACT.RUNTIME.PREVIEW_SYNC` requires the selected `AndroidTechnologyPlan` to resolve through exactly one registered `AndroidTechnologyAdapter` (technical architecture §73.10). The `AndroidTechnologyAdapter` resolves execution authorities; it does not constitute an additional execution authority. Each concrete preview operation has exactly one execution surface: `AndroidBuildAdapter` for build and artifact operations, or `AndroidDeviceAdapter` for device and runtime operations. The technology adapter only exposes selection, composition, validation, planning, and failure-classification operations; it never executes concrete build, install, launch, observation, screenshot, UI hierarchy, Logcat, validation, or failure-classification work.

Every preview operation that performs build, install, launch, observation, screenshot, UI hierarchy, Logcat, validation, or failure-classification work MUST carry the `adapterId`, `adapterVersion`, `technologyPlanHash`, and the resolved `buildAdapterIdentity` or `deviceAdapterIdentity` on the emitted `PreviewSyncEvent` and on the corresponding `PreviewSyncEvidenceRecord`. Lifecycle, policy, evidence, preview, artifact, recovery, promotion, and completion decisions remain with the existing specialized authorities. The deterministic preview-mode resolver defined in technical architecture §73.11 is the sole normative selector for the `PreviewRevision.previewMode` field, including the `CONSERVATIVE_FULL_REINSTALL` refinement introduced in technical architecture §73.11; a model, worker, UI, or prompt MUST NOT select the preview mode directly. Preview performance is not preview truth; its canonical owner is this contract's §71.1, and the distinction between transport defaults, diagnostic thresholds, fixture thresholds, and product guarantees is owned by §71.0.1.

### 71.1 Canonical synchronization schemas

> **Schema projection:** `PreviewSyncEvent` is defined in `nirman-schemas.md` §1.37. Owner: BS §71.1.

The `PreviewSyncEvent` fields identify the actual embedded rendering and interaction projection. They do not constitute a new authority. PreviewCoordinator remains responsible for promotion and PreviewProjectionReducer remains the sole projection reducer.

> **Schema projection:** `PreviewProjection` is defined in `nirman-schemas.md` §1.38. Owner: BS §71.1.

> **Schema projection:** `PreviewProjectionReducer` is defined in `nirman-schemas.md` §1.39. Owner: BS §71.1.

> **Schema projection:** `PreviewSyncEvidenceRecord` is defined in `nirman-schemas.md` §1.40. Owner: BS §71.1.

#### Preview performance is not preview truth

Frame transport and presentation measurements are diagnostic observations. They do not independently establish preview truth. This is the canonical statement of the rule; no other section restates it normatively.

Frame-quality observations MAY describe:

- capture latency;
- transport latency;
- render latency;
- frame age;
- dropped-frame deltas;
- sequence gaps;
- frozen-frame detection;
- blank-surface detection;
- system-surface detection; and
- presentation-surface health.

These observations MUST NOT independently:

- promote a `PreviewRevision`;
- mark a runtime as observed;
- mark a preview as current;
- satisfy a behavioral acceptance condition;
- promote a capability;
- promote an artifact; and
- mark a task complete.

Preview truth is derived only from compatible, ordered `PreviewSyncEvent` records reduced by `PreviewProjectionReducer` and admitted by the existing preview, evidence, validation, promotion, and completion authorities.

A degraded frame path MAY continue displaying the last-known-good frame, but the display MUST carry an explicit `STALE` or degraded presentation status and MUST NOT be represented as a newly observed current frame.

A frame-quality measurement MAY trigger deterministic recovery, diagnostic classification, transport adaptation, or physical-resource adaptation. It MUST NOT bypass policy, evidence, identity, revision, or promotion gates (BS §72).

`PreviewSyncEvent` is the only event shape that can update the preview projection. A worker result, model message, terminal output, raw device callback, or UI action must first be normalized into this schema or remain informational. A live emulator frame is not an event: frames reach PreviewHost as volatile `FrameNotice` display messages (technical architecture §10.7) that are never appended to the durable event log or replayed, and the frame-transport events (`STREAM_RECONNECTED`, `STREAM_GAP`) are limited to frame-transport stream-state changes, with `OBSERVATION_CAPTURED` reserved for evidence capture. A frame MUST NOT be painted as live unless the reduced projection's `streamStatus` is `CONNECTED` and the frame's stamp binds the projection's candidate revision, device, and artifact. `PreviewProjectionReducer` is the only component that derives the panel’s preview state from durable events. `PreviewSyncEvidenceRecord` proves which event range and identity produced a displayed stage; it is not a substitute for the underlying device, process, visual, test, artifact, or promotion evidence.

`PreviewProjection` is evaluated as independent dimensions rather than a single success value: goal, execution, source, build, artifact, installation, runtime, device, interaction, validation, evidence, recovery, promotion, and display. For example, `buildState: SUCCEEDED`, `artifactState: APK_AVAILABLE`, `installationState: INSTALLED`, `runtimeState: RUNNING`, `validationState: IN_PROGRESS`, `evidenceState: PARTIAL`, and `promotionState: NOT_PROMOTED` may coexist. No dimension implies completion of another dimension.

The projection MUST retain causal provenance for displayed claims. A panel field that says an application is running or validated must be traceable through its `PreviewSyncEvent`, runtime observation, evidence record, validation result, and applicable promotion or completion decision. A panel screenshot is a display artifact, not proof that this provenance exists.

The `authorityClass` establishes the maximum truth level an event may advance. `DECLARATIVE` and `PLANNED` events can update intent, plan, or queued-operation fields only. `EXECUTION_OBSERVED` requires supervised process evidence. `RUNTIME_OBSERVED` requires matching Nirman-managed local Android emulator, package, process, and runtime-session observation. `EVIDENCE_BACKED` requires durable evidence references, `VALIDATED` requires an independent validator, and `CERTIFIED` requires the applicable certification authority. An event cannot advance a field beyond its authority class.

Every non-root event MUST identify its `causationId` and compatible identity lineage. A build, install, launch, interaction, observation, validation, or promotion event without a matching project revision, candidate, artifact, runtime session, device, and predecessor lineage is rejected or retained as non-authoritative history; it cannot update the current projection.

### 71.2 Event-to-preview field ownership

| Event type | Fields it may update | Required authority or evidence | Panel effect |
|---|---|---|---|
| `INTENT_ACCEPTED` | intent reference, lifecycle stage | contract admission | Shows intent received; no running preview |
| `CONTRACT_VALIDATED` | contract version, requirement references | schema/contract validator | Shows validated intent; no emulator state |
| `PLAN_RECORDED` | plan reference, technology-plan version | planner record | Shows planned work only |
| `CHECKPOINT_CREATED` | checkpoint and project revision | transaction authority | Establishes candidate baseline |
| `SOURCE_REVISION_COMMITTED` | source fingerprint, revision, branch | commit barrier and workspace authority | Marks previous preview stale when incompatible |
| `BUILD_REQUESTED` | operation reference, build status | operation capability | Shows queued/building state only |
| `BUILD_OBSERVED` | build status, artifact reference, toolchain identity | supervised process evidence | Allows build-observed stage |
| `ARTIFACT_OBSERVED` | artifact ID and fingerprint | artifact inspection evidence | Binds artifact to candidate |
| `INSTALL_REQUESTED` | device operation reference | device operation authority | Shows install requested only |
| `INSTALL_OBSERVED` | install status, emulator identity | emulator evidence | Allows installed stage |
| `LAUNCH_OBSERVED` | launch/runtime status | supervised device/process evidence | Allows `RUNNING_OBSERVED` |
| `INTERACTION_OBSERVED` | application state and interaction refs | device/test evidence | Allows interaction stage |
| `OBSERVATION_CAPTURED` | screenshot, Logcat, UI-hierarchy evidence refs | observation service | Adds evidence, not promotion by itself |
| `VALIDATION_OBSERVED` | validation status and result refs | independent validator | Allows validation stage |
| `RECOVERY_STARTED` | recovery state and last-known-good ref | RecoveryAuthority | Shows recovery without replacing known-good |
| `CANDIDATE_FAILED` | candidate failure and invalidation refs | failure/recovery authority | Keeps candidate failed; preserves known-good |
| `PREVIEW_INVALIDATED` | invalidation state and reason | invalidation authority | Marks dependent projection/evidence stale |
| `PREVIEW_PROMOTED` | active preview revision | `PreviewPromotionGate` | Replaces candidate only after all gates pass |
| `STREAM_GAP` | stream status, pending sequence range | event-store/replay authority | Freezes panel advancement and shows stale stream |
| `STREAM_RECONNECTED` | stream status and replay cursor | authenticated supervisor connection | Replays before resuming projection |

No event may update a field outside its ownership row. A promotion event cannot be emitted by a model, worker, UI, build process, or device callback; it is emitted only after the canonical promotion gate commits the decision.

### 71.3 Ordering, duplicate, stale, and reconnect rules

The reducer applies events by the durable per-project/task `eventSequence`. Reapplying an event with the same `eventId` and payload hash is idempotent and produces no second state transition. An event with a duplicate ID and a different payload is a protocol violation and is quarantined. An event whose sequence is greater than the next expected sequence is held in `pendingEventSequences`; the panel enters `GAP_BLOCKED` or `STALE_STREAM` and requests replay rather than applying the event out of order.

An event whose sequence is older than `lastAppliedEventSequence` is accepted only as a replay match. It cannot overwrite a newer projection. An event with a project revision, checkpoint, source fingerprint, artifact fingerprint, emulator state fingerprint, application state fingerprint, environment state fingerprint, contract version, or branch identity incompatible with the active candidate is marked `STALE` or `INVALIDATED` and cannot update current preview fields.

When the UI or event stream disconnects, the panel keeps the last durable projection, sets `PreviewProjectionReducer.streamStatus` (SCHEMAS §1.39) to `STALE_STREAM`, and cannot advance lifecycle, execution truth, evidence, or promotion locally. `streamStatus` is a reducer field and is not a `PreviewProjection` dimension (SCHEMAS §1.38), which carries `*State` dimensions only. On reconnect, the authenticated supervisor sends a snapshot and replays the missing event range. The reducer verifies the snapshot cursor, event continuity, and projection revision before returning to `CONNECTED`.

A late build, install, launch, screenshot, test, or worker event may contribute historical evidence to its matching candidate only. It cannot replace the active preview or last-known-good preview. Events received after cancellation, rollback, promotion, or worker fencing are historical or quarantined unless a new operation explicitly re-authorizes them under a new lineage.

Preview truth reconciliation compares the durable projection with the current supervised runtime observation. For a compatible project revision, artifact fingerprint, emulator identity, and runtime session, a current process/device observation can move runtime state from a previously persisted `RUNNING` claim to `STOPPED`, `CRASHED`, `DISCONNECTED`, or `UNKNOWN`; a persisted projection cannot override a contradictory current observation. If the identities do not match, the projection becomes `STALE` or `INVALIDATED` rather than combining the records. Recovery, rollback, source edits, toolchain changes, device changes, application-state changes, environment changes, contract changes, and policy changes invalidate affected projection and evidence dependencies through the existing evidence graph.

### 71.4 Runtime-certification evidence

Runtime certification must retain a `PreviewSyncEvidenceRecord` for every displayed completed stage and must prove the event sequence, reducer version, projection revision, preview revision, source revision, checkpoint, artifact fingerprint, emulator identity, state fingerprints, evidence references, and validation result. A panel screenshot alone is not runtime evidence of synchronization.

The runtime fixture must exercise a complete path:

```text
chat instruction
  → intent and contract events
  → authorized agent proposal
  → source mutation and checkpoint
  → build and artifact observations
  → install and launch observations
  → interaction and screenshot/Logcat/UI-hierarchy observations
  → validation
  → PreviewPromotionGate
  → durable PreviewSyncEvent sequence
  → PreviewProjectionReducer
  → panel projection
```

The fixture must also inject duplicate events, out-of-order events, missing event ranges, stale revisions, a failed candidate, UI disconnect, supervisor restart, stream replay, and a late device observation. The expected result is deterministic projection reconstruction, no false current state, preserved last-known-good preview, and complete evidence lineage.

### 71.5 Acceptance criteria

1. A chat instruction creates a durable task and intent record before agent execution begins.
2. Agent and worker events cannot update the preview panel except through `PreviewSyncEvent` and `PreviewProjectionReducer`.
3. Every displayed completed stage has a `PreviewSyncEvidenceRecord` with event range, projection revision, preview revision, emulator identity, artifact fingerprint, and evidence references.
4. A successful build without install and launch observation cannot display `RUNNING_OBSERVED`.
5. Duplicate events are idempotent; conflicting duplicate payloads are quarantined.
6. Out-of-order or missing events freeze advancement and initiate replay rather than being applied speculatively.
7. Stale or incompatible source, artifact, device, application, environment, branch, or contract identities cannot update the current preview.
8. UI disconnection, supervisor restart, and event-stream loss preserve durable truth and do not advance the panel locally.
9. A failed candidate cannot replace last-known-good, and a late candidate event cannot overwrite a newer projection.
10. Preview promotion remains exclusive to `PreviewCoordinator` through `PreviewPromotionGate`.
11. The complete chat-to-APK-to-device-to-evidence-to-panel fixture passes before the preview synchronization capability is reported as runtime-certified.
12. Event authority classes prevent declarative or planned messages from advancing execution, runtime, evidence, validation, or certification dimensions.
13. A contradictory current runtime observation reconciles a compatible persisted projection, while an incompatible observation becomes stale or invalidated instead of being merged.
14. The panel can answer why a displayed running or validated claim is current by exposing its event range, projection revision, preview revision, runtime session, emulator identity, artifact fingerprint, evidence references, validation references, and promotion or completion decision references.

## 72. Runtime Resource Integrity Authority

**ContractId:** `CONTRACT.RUNTIME.RESOURCE_INTEGRITY`
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.RESOURCE_INTEGRITY`

Runtime resource integrity is the deterministic adaptive runtime authority over the physical resources that autonomous Android work consumes: CPU, memory, disk and storage, process count and process health, emulator slots, workspace I/O, concurrency, network availability, and process liveness. It sits beside permission policy and below safety, privacy, signing, evidence, and completion authority, none of which it can override.

Five kinds of signal are distinguished and must never be conflated:

| Signal | Classification | Authority |
|---|---|---|
| AI usage — tokens, provider requests, monetary cost, reasoning tokens, reasoning passes, elapsed autonomous-goal duration | Telemetry only | None. Recorded, displayed, and attributed; never an execution control |
| Physical runtime resources — CPU, memory, disk, processes, emulator slots, workspace I/O, concurrency, network, liveness | Adaptive runtime authority | This contract |
| Provider context window | Technical capacity | `ContextCapacityPlanner` (TA §59) fits context to it; it is capacity, not cost |
| Policy — permissions, user decisions, safety and privacy boundaries | Permission authority | §33 and the policy engine |
| Evidence | Truth and completion authority | §37 |

AI usage telemetry MUST NOT authorize, deny, throttle, degrade, terminate, pause, or complete work. No component may hold a token, request-count, monetary, reasoning-token, reasoning-pass, or autonomous-goal-duration budget with execution-authority semantics, and no canonical record carries one. A user MAY declare an explicit policy stop condition (§27.10); it is evaluated by policy authority as a user decision, is never created by the runtime, is off by default, and does not make usage an execution authority.

The canonical `ResourceIntegrityRecord` contains `integrityRecordId`, `taskId`, `sessionId`, `policyVersion`, `resourceRequirements`, `admittedCapacity`, `observedPressure`, `providerContextCapacity`, `livenessState`, `pressureResponse`, `usageTelemetryRefs`, `recoveryRefs`, and `evidenceIds`. `resourceRequirements` declares the physical resources the work needs (CPU, memory, disk, processes, emulator slots, workspace I/O, concurrency, network); `admittedCapacity` records what the authority admitted against; `observedPressure` carries the measured physical pressure per dimension; `providerContextCapacity` records the selected provider's actual context window; `livenessState` is `LIVE | SLOW | HUNG | CONTAINED`; `pressureResponse` is `NONE | QUEUED | CONCURRENCY_REDUCED | RESCHEDULED | CHECKPOINTED | SERIALIZED | RECLAIMED | RECOVERED | BLOCKED_NO_SAFE_PATH`; `usageTelemetryRefs` reference `UsageRecord`s and are observational. No field carries an AI-usage ceiling, reservation, remaining budget, or exhaustion outcome.

Admission is physical: work is admitted when its `resourceRequirements` fit currently admissible capacity, and it waits, is rescheduled, or runs at reduced concurrency when they do not. Under physical pressure the authority MUST apply responses in this order before any blocking outcome: queueing → concurrency reduction → scheduling → checkpointing → work serialization → cache and resource reclamation → recovery. Physical exhaustion blocks work only when no safe path remains, and `BLOCKED_NO_SAFE_PATH` is recorded with the exhausted dimension, the responses attempted, and the preserved checkpoint. A blocked task retains its last checkpoint and event log and resumes when capacity returns; blocking is never reported as completion, never widens permission, and never discards required evidence.

Resource optimization MAY use historical execution measurements to improve scheduling, concurrency, recovery ordering, and validation reservation. Such optimization MUST NOT become an AI-usage, provider-request, monetary, reasoning, or autonomous-duration budget.

Liveness protection is part of resource integrity and is mandatory (ADR-226). Every provider request, tool invocation, build step, ADB command, and emulator operation runs under a liveness timeout scoped to that operation, taken from the per-operation-class defaults of §80.3; an operation that exceeds it is `HUNG`, is contained (its process tree is stopped under the Job Object, its lease released), is fingerprinted, and is handed to `RecoveryAuthority` — the Android runtime sub-ladder of §28.2 for emulator and ADB operations, the recovery ladder otherwise. A liveness timeout MUST NOT terminate a healthy goal for elapsed time, and no liveness rule counts tokens, requests, or passes. Provider concurrency limits are external technical capacity and are handled as capacity, not as an AI-usage quota.

### 72.1 Acceptance criteria

A fixture (`TEST-RESOURCE-001` yielding `EV-RESOURCE-001`) must prove physical admission against declared `resourceRequirements`, adaptive concurrency under CPU and memory pressure, backpressure and queueing when workers exceed admissible capacity, cache and resource reclamation before any blocking outcome, process and emulator protection, liveness containment of a hung operation without terminating the healthy goal, checkpoint preservation across a `BLOCKED_NO_SAFE_PATH` outcome, recovery and resumption when capacity returns, and the absence of AI-usage authority: a fixture task consuming arbitrarily many tokens, provider requests, reasoning passes, and hours continues unaffected while physical capacity and progress remain.

### 72.2 Performance adaptation boundary

Performance adaptation MAY:

- reduce or increase concurrency within existing policy ceilings;
- reorder validation when dependency and evidence rules permit;
- select an already-admitted preview transport;
- select an already-approved provider or model based on capability and health;
- compact or retrieve context under `ContextGovernance`;
- defer optional work;
- preserve reserved recovery and validation capacity;
- change recovery ordering; and
- choose a materially different recovery strategy.

Performance adaptation MUST NOT:

- bypass `PolicyAuthority`;
- bypass `ToolBroker`;
- bypass `ConstructionTransactionManager`;
- bypass `EvidenceAuthority`;
- promote a preview or artifact;
- weaken a required validation gate;
- widen a permission ceiling;
- change the generated target;
- change signing policy;
- create an AI token, request, monetary, reasoning, pass-count, or autonomous-duration budget;
- terminate a healthy goal solely because of usage telemetry; or
- treat a cached, predicted, simulated, stale, or invalidated observation as current verified evidence.

This boundary restates no existing clause and creates no new authority: policy, tool, transaction, evidence,
preview, artifact, signing, and completion authority remain with the owners named above, and preview truth remains
owned by §71.1.

## 73. Agent Trust Boundary Authority

**ContractId:** `CONTRACT.RUNTIME.AGENT_TRUST`
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.AGENT_TRUST`

Agent-layer supply-chain content includes skills, MCP-compatible tools, plugins, provider-returned tool descriptions, workflow packages, and instruction files encountered inside an extension boundary. These inputs are data, not authority. The runtime must scan and assess them before loading, invocation, or instruction interpretation.

The canonical `AgentTrustAssessment` contains `assessmentId`, `subjectType`, `subjectId`, `sourceIdentity`, `contentHash`, `declaredVersion`, `provenance`, `scanProfile`, `staticFindings`, `behavioralFindings`, `requestedCapabilities`, `networkDestinations`, `secretAccessClaims`, `permissionDecisionId`, `trustState`, `revocationState`, `expiry`, `evidenceIds`, and `invalidatedBy`. Scanning must detect prompt-injection instructions, hidden tool escalation, secret exfiltration patterns, unsafe path access, undeclared network destinations, dependency or binary payload risk, and authority-impersonation claims.

A passing scan does not grant permission. The capability registry, policy authority, operation capability, credential policy, and external-effect authority still decide what may run. Revocation, hash drift, version drift, policy change, or a new requested capability invalidates prior admission and requires reassessment. Untrusted instructions must never rewrite the goal, policy, authority, or completion state.

### 73.1 Acceptance criteria

Fixtures must cover clean and malicious skill packages, MCP tool declarations, plugin instruction files, hash or version drift, revocation, secret-access attempts, undeclared network access, authority impersonation, and safe rejection with durable evidence.

## 74. Context and Cache Governance

**ContractId:** `CONTRACT.RUNTIME.CONTEXT_GOVERNANCE`
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.CONTEXT_GOVERNANCE`

Context compaction and provider caching are governed independently from memory, retrieval, and provider selection. The canonical `ContextCachePolicy` contains `policyId`, `providerProfileId`, `taskId`, `contextMode`, `compactionTriggers`, `reservedTokenFloor`, `protectedContextClasses`, `cacheBreakpointPolicy`, `cacheKeyInputs`, `cacheInvalidationEvents`, `redactionPolicy`, `excludedContentClasses`, `telemetryDisclosure`, `retention`, and `evidenceIds`.

Compaction may summarize logs and ordinary context, but it must preserve active constraints, locked decisions, source and revision identity, acceptance criteria, evidence lineage, unresolved failures, required tool results, and signing or privacy restrictions. Cache reuse is valid only when provider, model, policy, context selection, project revision, relevant files, tool results, and privacy classification are compatible. A cache hit must be visible in telemetry and must not be represented as a fresh observation.

Compaction triggers include context utilization thresholds, phase boundaries, provider continuation limits, failure boundaries, and explicit policy requests. Compaction output is never the carrier of active constraints, locked decisions, acceptance criteria, or revision identity: after every compaction they are re-projected from durable state into the DENSE block and verified by a recall probe (§53.11). The `cacheBreakpointPolicy` places the breakpoint before the DENSE block, and `placementPlan` is part of the policy-visible record. Cache invalidation occurs after source changes, policy changes, credential changes, provider or model changes, tool-result changes, evidence invalidation, or privacy classification changes. Context governance may reduce or defer work but cannot evict mandatory constraints or weaken evidence requirements.

### 74.1 Acceptance criteria

Fixtures must prove protected-constraint retention, compaction at a threshold, cache reuse and invalidation, provider/model mismatch, privacy exclusion, cache telemetry, failed compaction recovery, preservation of causal and evidence lineage, a passing post-compaction recall probe, and a recorded `placementPlan` with the cache breakpoint before the DENSE block.

## 75. Android Runtime Integrity Contract

**ContractId:** `CONTRACT.RUNTIME.ANDROID_INTEGRITY`
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.ANDROID_INTEGRITY`

Android runtime integrity is a set of independent observations, not a single boolean. The canonical `AndroidRuntimeIntegrityObservation` contains `observationId`, `projectRevisionId`, `artifactId`, `packageName`, `deviceId`, `runtimeSessionId`, `appIntegritySignal`, `playIntegrityApplicability`, `playIntegrityEvidenceId`, `anrEvidenceIds`, `batteryObservationIds`, `dozeObservationIds`, `permissionObservationIds`, `coverageClass`, `state`, `observedAt`, `source`, and `invalidatedBy`.

Play Integrity is conditional: it is recorded only when the application, device, credentials, network, and configured service support it. An emulator without a valid applicable signal is not treated as a Play Integrity pass. ANR, startup/crash, battery-sensitive behavior, background restrictions, Doze, permission, and device-availability observations remain separate. Missing or unsupported signals produce `NOT_APPLICABLE`, `UNAVAILABLE`, or `USER_REQUIRED` records and cannot silently satisfy a required acceptance criterion.

The integrity contract does not expand Nirman into a cloud deployment system or require production-only services for every local preview. It makes declared runtime-integrity requirements explicit and links each applicable signal to the Android artifact, device, runtime session, evidence, validation, and invalidation graph.

### 75.1 Acceptance criteria

Fixtures must cover applicable and inapplicable Play Integrity, ANR capture, startup and crash evidence, battery-sensitive checks, Doze or background restriction behavior, permission behavior, emulator session loss, stale observations, and honest coverage reporting.

## 76. Frontend–Control-Plane Protocol Contract

**ContractId:** `CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE`
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE`

> **Schema projection:** `SupervisorConnection` is defined in `nirman-schemas.md` §2.135. Owner: TA §57.3.

`FrontendControlPlaneContract` is the registered identity of this section's normative contract family. Its authoritative field shape is the command-registry and envelope contract fixed by §76.1, §76.2, and §76.3; it carries no projected field block while that shape is declared pending (ADR-241).

The desktop frontend is a presentation client of the authoritative local control plane. The canonical path is:

```text
UI input or user command
  → UICommandEnvelope
  → authenticated connection and project-scope check
  → UICommandRegistry entry
  → use-case handler and deterministic authorities
  → owned SQLite transaction
  → durable domain events
  → ProjectionSnapshot and UIResponseEnvelope
  → frontend projection reducer
```

The frontend may own view preferences, form input, selection, filters, scroll position, and pending-command display. It cannot own task, worker, process, build, preview, artifact, evidence, policy, signing, or completion truth. The control plane is the only component that authorizes operations, persists domain state, emits authoritative events, and derives projections.

### 76.1 UICommandRegistry

`UICommandRegistry` is the normative registry of admitted command kinds at the authenticated frontend boundary; its authoritative shape is this section.

Every command must be registered with `commandKind`, `requestSchemaRef`, `responseSchemaRef`, `requiredAuthority`, `requiredCapability`, `projectScope`, `transactionDomain`, `idempotencyPolicy`, `timeoutPolicy`, `cancellationPolicy`, `emittedEventTypes`, `projectionEffects`, `errorCodes`, and `sensitiveFields`. The registry (mirrored by `command_registry()` in `nirman-ipc`) is:

| Command kind | Domain use case | Required authority | Transaction domain | Projection effect |
|---|---|---|---|---|
| `project.open` | Open and inspect a project | Workspace and policy authority | Local | Project and health projection |
| `task.start` | Start an approved Android goal | Lifecycle, policy, and capability authority | Local | Task and worker projection |
| `task.cancel` | Request cancellation | Lifecycle authority | Local | Cancellation and recovery projection |
| `task.resume` | Resume an eligible task | Lifecycle and recovery authority | Local | Task and continuation projection |
| `conversation.continue` | Resolve the durable conversation against the current project revision (`Continue`, §82.1) before any task is created; outcomes `CONTINUE`, `RECONCILE/REBASE`, or `USER_REQUIRED` | Conversation resolver and lifecycle authority | Local | Conversation, rebase, and continuation projection |
| `decision.resolve` | Resolve one pending policy decision or background approval request with the user's chosen outcome (`ALLOW` / `ASK` / `DENY`), including the §26.13 approve-once, approve-for-session, deny-once, deny-task, and pause actions | Policy and permission authority | Local | Approval decision and action-center projection |
| `task.submit_instruction` | Submit a natural-language build instruction that opens the task's background run | Lifecycle authority | Local | Task and instruction projection |
| `task.pause` | Pause an active task while preserving the background run | Lifecycle authority | Local | Task projection |
| `connection.reconnect` | Rebind a UI session to the running host after a disconnect | Recovery authority | Local | Continuity projection |
| `workspace.apply_patch` | Admit a worker or user patch | Workspace, reconciliation, and policy authority | Local | Revision and diff projection |
| `preview.start` | Start a revision-bound preview | Preview and lifecycle authority | Device | Preview candidate projection |
| `preview.stop` | Stop a managed preview session | Lifecycle authority | Device | Preview lifecycle projection |
| `preview.promote` | Request candidate promotion | Preview promotion and evidence authority | Device | Promotion decision projection |
| `validation.run` | Run declared checks | Verification and policy authority | LocalOrDevice | Validation and evidence projection |
| `artifact.build` | Build a declared Android artifact | Toolchain and artifact authority | Local | Build and artifact projection |
| `artifact.export` | Export a verified source or declared artifact; deployment delivery is profile-bound | Artifact and external-effect authority | Local | Delivery and export projection |
| `provider.test` | Test a configured provider profile | Provider and credential policy authority | External | Provider operationality projection |
| `provider.execute` | Execute a provider request through the M44 bridge under a locked environment | Provider bridge authority | External | Provider execution projection |
| `settings.update_provider` | Update a provider profile | Credential and policy authority | Local | Settings and provider projection |
| `android.construction.create` | Create and validate the Android construction contract (M39/M47) | Construction contract authority | Local | Android construction contract projection |
| `android.toolchain.preflight` | Preflight and lock the Android toolchain environment (M43) | Toolchain authority | Local | Android toolchain and environment projection |
| `android.requirements.evaluate` | Evaluate Android requirements and select repairs (M47) | Android requirement authority | Local | Android requirement manifest and repair-selection projection |
| `android.synthesis.build` | Record the Android synthesis plan and build provenance (M4) | Android synthesis authority | Local | Android synthesis and build provenance projection |
| `android.project.scaffold` | Scaffold the real Android Gradle project workspace (M4 work item 5) | Android synthesis authority | Local | Android project workspace and revision projection |
| `agent.loop.run` | Drive the agent loop from synthesis through validated APK (M58) | Lifecycle authority | Local | Agent loop record and build projection |
| `worker.task.claim` | Claim a coordination task under an expiring lease (M8) | Worker coordination authority | Local | Worker lease and coordination projection |
| `worker.handoff.submit` | Submit a worker handoff for integration (M8) | Worker coordination authority | Local | Worker handoff projection |
| `worker.handoff.acknowledge` | Acknowledge a worker handoff outcome (M8) | Worker coordination authority | Local | Worker handoff acknowledgement projection |
| `worker.reconcile` | Reconcile a worker integration transactionally (M8) | Worker coordination authority | Local | Transactional integration checkpoint projection |
| `worker.step` | Execute one worker stage with declared capability and evidence (M5) | Worker execution authority | Local | Single-worker stage and evidence projection |
| `terminal.open` | Open a managed shell terminal session | Terminal supervisor authority | Local | Terminal session projection |
| `terminal.input` | Send input to a terminal session | Terminal supervisor authority | Local | Terminal input acknowledgement projection |
| `terminal.output` | Read sequenced terminal output after a sequence | Terminal supervisor authority | Local | Sequenced terminal output projection |
| `terminal.resize` | Resize a terminal session | Terminal supervisor authority | Local | Terminal geometry projection |
| `terminal.close` | Close a terminal session and terminate its process tree | Terminal supervisor authority | Local | Terminal closed session projection |

**`decision.resolve`.** `decision.resolve` is the only authenticated path by which a user answers a pending `ALLOW` / `ASK` / `DENY` policy outcome or a §26.13 background approval request; before this command there was no admitted command kind for that answer. Its request carries the pending decision or approval identity, the expected projection revision, the chosen outcome token from the closed set `ALLOW`, `ASK`, `DENY`, and the §26.13 scope qualifier (`ONCE` or `SESSION`, plus `DENY_TASK` and `PAUSE` where the pending request admits them). Its response returns the committed decision record and the resulting approval state. It is idempotent on `idempotencyKey`: a duplicate returns the prior result only when the request fingerprint matches, and a conflicting duplicate is rejected. It has no timeout-derived outcome — an unanswered request reaches `approval_expired` by §26.13 context expiry or clock expiry and is never resolved by elapsed time. Its error codes are the shared `UIErrorCode` set: a request naming an approval whose bound action, task state, or policy context has changed is rejected as a conflict and never re-bound, and an outcome token outside the closed set is a schema error. Its sensitive fields are the resolved decision's policy context reference and any credential or protected-path identity carried by the bound action; those fields follow the sensitive-field policy of §76.2 and are never copied into an event or error message. Its projection effect is the approval decision and action-center projection. `validation.run` declares the `LocalOrDevice` transaction domain: a declared check runs either in the local transaction domain or, when it observes the managed Android runtime, in the device transaction domain, and the runtime resolves exactly one physical domain per execution and records which one it chose.

The lifecycle commands additionally accept the UI-level aliases `PauseTask`, `CancelTask`, `ResumeTask`, and `SubmitInstruction` (same authority, transaction domain, and projection effect as their canonical forms). The registry above is the complete set of thirty-five canonical command kinds admitted by the authenticated boundary; the four lifecycle UI aliases are alternate external spellings and do not create additional `commandKind` registry entries. Commands not listed are rejected before a domain transaction begins.

For `artifact.export`, source/workspace access and deployment delivery are distinct branches. The deployment branch requires a verified declared artifact, an immutable `PackagingProfile`, `deploymentDelivery` consistent with that profile, and `destinationKind: LOCAL_WINDOWS_FILESYSTEM`; external deployment destinations are rejected. The source-access branch may produce a user-approved workspace, ZIP, or Git export, but it cannot create deployment evidence or completion. Unknown commands, commands missing a schema or authority, and commands outside the authenticated project scope are rejected before a domain transaction begins. No command kind is registered in an `adb.`, `gradle.`, `metro.`, `expo.`, or `emulator.` namespace: the `preview.*` command kinds dispatch only to `PreviewCoordinator`, and the UI reaches ADB, Gradle, and the emulator solely through the technical architecture §73.14 pipeline (retired cross-platform bundler namespaces remain strictly forbidden per ADR-257); a registry row in one of those namespaces is a contract-graph verifier defect (§67.11).

### 76.2 Response and error envelopes

> **Schema projection:** `UIResponseEnvelope` is defined in `nirman-schemas.md` §1.41. Owner: BS §76.2.

> **Schema projection:** `UIErrorEnvelope` is defined in `nirman-schemas.md` §1.42. Owner: BS §76.2.

Raw stack traces, API keys, credentials, private reasoning, and unrestricted command output remain in protected diagnostic artifacts referenced by `diagnosticRef`; they are never copied into the UI error message.

### 76.3 Subscription, replay, and snapshot cutover

> **Schema projection:** `EventSubscription` is defined in `nirman-schemas.md` §1.43. Owner: BS §76.3.

The backend authenticates the subscription, returns a `ProjectionSnapshot`, then replays events strictly after the snapshot cursor. The UI acknowledges the highest contiguous sequence. Duplicate acknowledgements are harmless. A sequence gap, incompatible schema, slow consumer, supervisor restart, or retention boundary pauses projection advancement and returns a typed recovery response; the UI cannot fill the gap from local state. Snapshot cutover is atomic from the reducer’s perspective: either the snapshot and its cursor are accepted together or neither advances the projection.

### 76.4 Frontend/backend ownership and optimistic state

The frontend application contains a ViewModel or presentation controller, an API/IPC client, and a projection reducer. The control plane contains command handlers, domain use cases, deterministic authorities, repositories, transaction managers, event persistence, and read-model projectors. A repository maps domain records to SQLite and never returns raw database rows as UI state.

The transaction owner is the backend use-case handler. Local task, checkpoint, provider, and project changes use the local transaction domain; emulator installation, launch, and observation use the device transaction domain; provider or other externally visible calls use the external-effect domain with idempotency and reconciliation. The UI may show a pending command, but authoritative state advances only after a durable response or replayed event. Multi-worker execution dynamics, message timelines, and lease lifecycles are projected to the developer via `CoordinationTraceGraphView` (technical architecture §55.8).

### 76.5 Android service-integration adapter

A generated Android application that uses a supporting API, authentication service, or datastore must declare an integration specification (`IntegrationSpec`, SCHEMAS §1.57) whose `requestSchemaRef`, `responseSchemaRef`, `errorSchemaRef`, `authState`, `credentialReference`, `endpointIdentity`, `offlinePolicy`, `retryPolicy`, `timeoutPolicy`, `idempotencyPolicy`, `privacyPolicy`, `networkPolicy`, and `functionalScenarioIds` carry the integration's declared contract; the supervisor records the corresponding `AndroidServiceIntegration` (SCHEMAS §2.72), whose `datastoreOwner` names the datastore partition. Its generated API client and adapter are separate from Nirman’s desktop IPC client. Android integration failures become application evidence or declared blockers; they cannot mutate Nirman’s control-plane authority.

A declared integration whose backend is absent, unreachable, or credential-gated does not block the loop (ADR-225). The supervisor starts a session-scoped `ContractDouble` (technical architecture §74.1): a loopback-only stub generated from `requestSchemaRef`, `responseSchemaRef`, and `errorSchemaRef`, reached from the guest through the emulator's host alias, serving declared fixtures and recording every exchange. Deterministic edge and failure scenarios are simulated via typed `ContractDoubleScenario` records (technical architecture §74.1, SCHEMAS §2.132; ADR-258) covering the 15 closed fault modes. Evidence produced against a double is labeled `DOUBLE_BACKED`; it proves the application's handling of the declared contract, including its error and offline paths, and never promotes `IntegrationState` past `SPECIFIED` for the real service — that promotion still requires the real endpoint or a `USER_REQUIRED` credential decision. A double is not a hosted service (§1.5), is never reachable off the host, and is stopped with the session.

### 76.6 Acceptance criteria

The protocol is accepted only when fixtures prove authenticated command admission, project-scope rejection, idempotent duplicate handling, stale projection rejection, typed error rendering, cancellation, timeout, reconnect, snapshot cutover, event-gap recovery, backpressure, SQLite transaction ownership, projection reconstruction, and generated Android service error normalization.

### 76.7 Generated-app observability and telemetry boundaries

Generated application observability distinguishes local development instrumentation from production telemetry:
1. *Local debug and validation instrumentation:* Logcat logging, startup latency markers, and validation instrumentation may be generated as needed for development and emulator verification.
2. *Production telemetry:* Production crash reporting, remote analytics, or user tracking require explicit user intent in the product contract, a declared destination backend, explicit end-user consent mechanisms, clear retention policies, and data minimization.
3. *Nirman ingestion boundary:* Nirman itself never ingests published-app telemetry or user data.
4. *Release hygiene:* Validation-only and debug instrumentation are stripped from release artifacts via build-variant source isolation and R8 rules, proven by release verification fixtures.

## 77. Background Continuity Contract
**ContractId:** `CONTRACT.RUNTIME.BACKGROUND_CONTINUITY`
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.BACKGROUND_CONTINUITY` (see §67.8)

This contract makes background autonomy explicit across user-interface closure, UI restart, supervisor restart, host reboot, sleep or hibernation, shutdown, Android emulator session loss, and provider or network outage. It centralizes continuity truth that is otherwise distributed across the supervisor, event ledger, lease, checkpoint, recovery, and reconnect contracts. `BackgroundContinuityState` is an orthogonal interruption and availability substate; it does not replace `ProductLifecycleState`, does not own `CompletionDecision`, and does not create a second recovery or completion authority. It does not make the model an authority and it does not permit progress to be inferred from elapsed time.

The existing product lifecycle remains authoritative for `Created`, `Planning`, `Recovering`, `Packaging`, `Completed`, cancellation, and terminal failure. Continuity records whether that lifecycle can currently advance and how it must recover. `BackgroundContinuityState.COMPLETED` is permitted only as a derived mirror after the existing completion authority commits `CompletionDecision=COMPLETED`; continuity alone can never complete a task.

### 77.1 Orthogonal continuity dimensions and aggregate precedence

> **Schema projection:** `ContinuityDimensions` is defined in `nirman-schemas.md` §1.44. Owner: BS §77.1.

The dimensions change independently. The displayed aggregate is deterministic and cannot hide a stronger condition. Aggregate precedence is:

```text
SAFELY_FAILED
> USER_REQUIRED
> RECONCILING
> RECOVERING
> HOST_OFFLINE
> HOST_SUSPENDED
> EMULATOR_UNAVAILABLE
> PROVIDER_UNAVAILABLE
> UI_DISCONNECTED
> ACTIVE_BACKGROUND
> COMPLETED (only when ProductLifecycleState and CompletionDecision agree)
```

A lower-precedence condition may remain recorded while a higher-precedence condition is active. Clearing one condition recomputes the aggregate from all current dimensions; it never blindly returns to `ACTIVE_BACKGROUND`.

### 77.2 Canonical continuity record and state machine

> **Schema projection:** `BackgroundContinuityRecord` is defined in `nirman-schemas.md` §1.45. Owner: BS §77.2.

The continuity transition rules are:

```text
Any aggregate state
  → dimension update
  → recompute aggregate by precedence
  → RECOVERING when resumeEligibility permits recovery
  → RECONCILING when an effect, lease, emulator session, or provider response is unknown
  → ACTIVE_BACKGROUND only after all required dimensions are healthy and reconciliation is resolved
  → USER_REQUIRED or SAFELY_FAILED when deterministic authorities cannot safely continue

ProductLifecycleState=PACKAGING (§33.2 `Packaging`)
  + CompletionDecision=COMPLETED
  → aggregateState=COMPLETED
```

A continuity transition cannot directly change product lifecycle, completion, artifact, evidence, or promotion truth. It emits a transition event and a typed request to the existing lifecycle or recovery authority.

`COMPLETED` is reachable only through the existing evidence, validation, artifact, signing, preview, and completion authorities. `USER_REQUIRED` is reserved for an actual policy, credential, permission, or product decision that cannot be resolved from declared authority; it is not a timer-based escalation. `SAFELY_FAILED` preserves the last checkpoint, diagnostics, leases, fencing state, and evidence gap.

### 77.3 Interruption and recovery rules
UI closure or UI crash disconnects presentation only; it MUST NOT cancel eligible autonomous work. Reconnect reconstructs the UI from a cursor-atomic snapshot and durable event replay. Supervisor restart, host reboot, or process replacement requires lease fencing, checkpoint reload, descendant reconciliation, and duplicate-effect prevention before resuming. Sleep, hibernation, or shutdown records the last durable state and resumes only after host identity and required tools are revalidated. Device loss invalidates device-bound observations and waits for a new emulator session or records an honest unavailable result. Provider or network outage uses bounded retry and provider operationality rules; it never converts an unobserved model response into a successful action.

An unknown outcome remains `RECONCILING` until the authoritative ledger, process supervisor, emulator session, provider operation, or external-effect record resolves it. A retry is permitted only after idempotency and fencing checks. Late events from an old supervisor, device, branch, provider session, or lease cannot advance the current continuity state.

### 77.4 Authority, projection, evidence, and acceptance
The canonical authority mapping is: the existing supervisor/process-supervision authority owns `hostState`; `WorkspaceLeaseManager` and its lease/fencing authority own `leaseState`; the existing `RecoveryAuthority` owns recovery and reconciliation transitions; the existing device-session/device-operation authority owns `deviceAvailabilityState`; and the existing integration/provider operationality authority owns `providerAvailabilityState`. `SupervisorAuthority`, `LeaseAuthority`, `DeviceAuthority`, and `ProviderOperationalityAuthority` are aliases only and are not new authorities; each is an alias row of the component and authority registry in technical architecture §57.12, which names the owner it stands for. The frontend renders `BackgroundContinuityRecord` as a projection and cannot resume, mark complete, clear an outage, or suppress a user-required state.

Every continuity transition must reference the owning canonical authority, its decision ID, the prior and next dimension values, and the resulting aggregate state. No continuity authority can override `LifecycleAuthority`, `PolicyAuthority`, `EvidenceAuthority`, `ArtifactAuthority`, `PreviewPromotionGate`, or `CompletionDecision`.

Every state transition records the causation event, prior and next state, authority decision, checkpoint or reconciliation reference, recovery action, and evidence status. The preview panel may show a truthful continuity label such as disconnected, recovering, stale, unavailable, or safely failed, but it cannot show active verified progress while the underlying state is suspended, offline, unreconciled, or invalidated. `BackgroundContinuityRecord` is an explicit field of the authoritative `ProjectionSnapshot`; its transition events are replayed through the same cursor, state-version, branch, session, and fencing checks as other control-plane events. The event crosswalk is: `UI_DISCONNECTED` updates only UI connection state; host suspend/offline/restart events update host state; emulator session loss/reattachment updates emulator availability and invalidates device-bound preview/evidence; provider operationality events update provider availability; checkpoint/reconciliation events update recovery and reconciliation state; and no continuity event directly writes completion, promotion, or verification truth. `task.resume` and recovery results return the resulting continuity transition reference, while `task.cancel` records the product-lifecycle decision separately.

Acceptance requires executable fixtures for UI closure and reconnect, supervisor restart, host reboot, sleep or hibernation, shutdown recovery, emulator session loss and reattachment, provider/network outage, stale-event rejection, unknown-outcome reconciliation, lease fencing, checkpoint resume, safe failure, and preservation of last-known-good evidence.

## 78. APK Export Provenance Contract
**ContractId:** `CONTRACT.RUNTIME.APK_EXPORT`
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.APK_EXPORT` (see §67.8)

This contract governs local deployment delivery of a verified Android artifact. It specializes the integration-boundary and artifact contracts without creating a second signing, validation, promotion, or completion authority. Source/workspace, ZIP, and Git access remain available, but they are explicitly classified as `SOURCE_ACCESS_ONLY` and cannot satisfy deployment delivery.

### 78.1 Deployment admission
A deployment export is admitted only when an immutable `PackagingProfile` is identified by `packagingProfileId`, declares the artifact kind, the artifact has passed the required build, signing, validation, and promotion authorities, and the destination is `LOCAL_WINDOWS_FILESYSTEM`. The required local deliverable is an installable APK. AAB is optional only when the profile is `APK_AND_AAB`; it is never implied by source export or by a generic artifact request. Deployment export admission requires mandatory structural and content inspection of candidate APK and AAB binaries via `AndroidArtifactInspector`, emitting an authoritative `AndroidArtifactInspectionRecord` (technical architecture §74.3, SCHEMAS §2.133; ADR-259) committed to `EvidenceAuthority`. Tampered archives, checksum mismatches, signature discrepancies, unmanaged permissions, debuggable release artifacts, or embedded plaintext secrets fail inspection and prohibit promotion or deployment export. External deployment destinations are rejected in the current product scope.

### 78.2 Canonical provenance and lifecycle
`ExportVerificationRecord` in TA §74.3 is the canonical durable record. For an APK deployment it is exposed as an `APKExportRecord` view containing `artifactKind`, `packagingProfileId`, source revision, checkpoint, source and destination file identities, request fingerprint, idempotency key, signing identity binding, validation decision, promotion decision, reconciliation reference, source and destination hashes, byte count, copy state, `deploymentDelivery: REQUIRED_APK`, `destinationKind: LOCAL_WINDOWS_FILESYSTEM`, post-copy verification, failure evidence, evidence references, and timestamp.

The copy states are `REQUESTED`, `COPYING`, `COPIED`, `UNKNOWN`, `RECONCILING`, `VERIFIED`, `FAILED`, and `BLOCKED`. They are not a single linear chain: `UNKNOWN` is entered only when a copy may have partially completed, not by every export. The permitted transitions are exactly:

| From | To | Condition |
|---|---|---|
| `REQUESTED` | `COPYING` | Admission passes and the destination is opened |
| `REQUESTED` | `BLOCKED` | Admission fails: undeclared artifact kind, unverified artifact, wrong packaging profile, or a rejected destination |
| `COPYING` | `COPIED` | The copy completes and post-copy hash comparison is available |
| `COPYING` | `UNKNOWN` | The copy is interrupted, or its outcome cannot be determined |
| `COPYING` | `FAILED` | The copy reports a definite failure with no ambiguity about what was written |
| `COPIED` | `VERIFIED` | Post-copy identity and hash verification passes |
| `COPIED` | `FAILED` | Post-copy verification reports an identity or hash mismatch |
| `UNKNOWN` | `RECONCILING` | Destination inspection begins |
| `RECONCILING` | `VERIFIED` | Inspection and source/destination identity and hash comparison resolve the outcome as a complete, correct copy |
| `RECONCILING` | `FAILED` | Inspection resolves the outcome as an incomplete or incorrect copy |
| `RECONCILING` | `BLOCKED` | Inspection cannot resolve the outcome, or the destination is no longer available for inspection |

`VERIFIED`, `FAILED`, and `BLOCKED` are terminal. A `FAILED` or `BLOCKED` export may be superseded by a new export under a new request fingerprint and idempotency key; the record itself is never reopened. Interrupted or unknown copies remain durable and must be reconciled before retry: an export in `UNKNOWN` or `RECONCILING` may not be retried, and a new export whose destination still holds a prior attempt that was never inspected is admitted as `BLOCKED` under the `REQUESTED` → `BLOCKED` rule above rather than `COPYING`, because reconciliation has not yet resolved what the first attempt wrote.

### 78.3 Source-access separation and completion
`SOURCE_ACCESS_ONLY` may produce a user-approved workspace, ZIP, or Git export, but it cannot create deployment evidence, satisfy the required APK gate, or advance Android completion. When source access is requested, `ProjectReadmeSynthesizer` (technical architecture §47.4, §76.3) synthesizes a verified, deterministic `README.md` at the export root containing exact Gradle build commands, Android SDK targets, and capability summaries; and `DocCodeMismatchDetector` (technical architecture §47.4) validates that all exported public interface documentation is free of doc-code drift. Deployment completion requires source/destination identity and hash equality, approved destination scope, durable post-copy verification, matching packaging-profile, artifact, signing, validation, promotion, and evidence references, and a resolved `reconciliationReference` whenever the copy entered `UNKNOWN` or `RECONCILING`. Export success does not independently prove preview currency, integration functionality, runtime integrity, or user-goal completion.

## 79. Platform and Target Environment Contract
**ContractId:** `CONTRACT.RUNTIME.PLATFORM_CAPABILITY`
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.PLATFORM_CAPABILITY` (see §67.8)

This contract separates the machine where work is performed from the machine the work must prove. It governs every artifact Nirman builds or validates — including Nirman's own Windows desktop host (C#/.NET + WinUI 3 + Windows App SDK + Rust/Tokio, Windows installer) and the generated Android application — and every capability claim, gate, or certification derived from that work. It extends the environment prerequisite classification of §52.9 and the tool diagnostics of §9.2 with an explicit host/target dimension; it does not replace them and creates no new runtime authority.

### 79.1 The four-state invariant

```text
HOST ENVIRONMENT     = the machine on which a command executes
TARGET PLATFORM      = the platform the artifact or capability is declared for
VALIDATION PLATFORM  = the platform on which runtime behavior is observed
CERTIFICATION STATUS = the gate result over accumulated, bound evidence
```

These are distinct state values and MUST never be collapsed into one `BUILD=SUCCESS`, one completion claim, or one capability status. Nirman's host environment is always the Windows x64 machine it runs on (§2, ADR-108); the dimension that varies is whether the validation environment the target requires is present and observable. A task on a Windows x64 host whose Android target requires the Nirman-managed local emulator while hardware virtualization is unavailable (§79.16) MUST be represented, after preflight, as:

```text
host_platform:             windows x86_64
target_platform:           android (declared API level and ABI)
artifact_build:            AVAILABLE   (only when toolchain preflight proves it)
target_runtime_execution:  UNAVAILABLE (no accelerated emulator; no physical device is a substitute, §4.4)
target_runtime_validation: USER_REQUIRED or UNAVAILABLE
certification:             cannot complete without target-platform runtime evidence
```

The same shape applies to Nirman's own Windows artifacts when a Windows validation environment lease (§79.8) cannot be acquired: the artifact build may be `VERIFIED` while `WINDOWS_RUNTIME` stays `UNVERIFIED`.

A worker, model, skill, or report that merges these states into a single result fails this contract and every gate that consumes it.

### 79.2 Environment Capability Contract

Every environment preflight MUST produce a durable `EnvironmentCapabilityRecord` (schema: TA §84.1) before a task commits to a build or validation path:

> **Schema projection:** `EnvironmentCapabilityRecord` is defined in `nirman-schemas.md` §1.46. Owner: BS §79.2.

Host and target are explicit fields of the record. No worker, skill, or model may infer host or target platform from `uname` output, toolchain heuristics, directory layout, or conversation context; the planner and the evidence authority consume only the recorded values. Tool and dependency state inside the record uses the §9.2 diagnostic vocabulary (`installed`, `missing`, `outdated`, `misconfigured`, `inaccessible`); platform capability state uses the §52.9 classification (`AVAILABLE`, `REPAIRABLE`, `USER_REQUIRED`, `UNAVAILABLE`).

### 79.3 Platform Capability Matrix

The runtime maintains a canonical platform capability matrix (`PlatformCapabilityEntry` in TA §84.1) mapping (host platform, capability) to an expected result class. The matrix is a prior for preflight, not a truth source: the environment preflight observes the actual environment, and the observed classification wins. Cells that depend on the concrete environment MUST be recorded as `environment_dependent` and MUST be classified from observation at preflight time. The matrix MUST NOT hard-code a tool or capability as universally unavailable on a host platform when an authorized toolchain can make it available — for example, Windows cross-compilation from Linux with a proven Rust target, linker, and Windows SDK is `environment_dependent`, not a fixed `unavailable_by_platform`.

At minimum the matrix covers, for each host platform: source compilation; dependency installation; static analysis; host-native test execution; cross-compilation to each declared target; target installer generation; artifact inspection; target native execution; target-specific runtime facilities (for the Windows host target: ConPTY, Job Objects, restricted tokens, ACL workspaces, Credential Manager/DPAPI, native IPC); process supervision and recovery validation; emulator-dependent validation (Android Nirman-managed local Android emulator, per TA §49 and §50); and design-import validation (Figma-to-Compose translation fidelity, asset extraction correctness).

### 79.4 Environment Capability Resolution

Resolution is capability-driven, not model-driven:

```text
Task declares required capabilities
        ↓
ToolCapabilityGraph maps capabilities → required tools + environment prerequisites
        ↓
EnvironmentCapabilityPlanner classifies each prerequisite against the
observed EnvironmentCapabilityRecord
        ↓
AVAILABLE | REPAIRABLE | USER_REQUIRED | UNAVAILABLE
        ↓
TaskGraphCompiler schedules work only inside the admitted capability set
```

A model may propose a build, repair, or validation plan. It cannot set, raise, or waive a capability classification. A classification that is not backed by an observed preflight, by a successful repair executed through the normal policy/transaction path, or by an explicit user action is a contract violation (CLAUSE.PLATFORM.DETERMINISTIC_CLASSIFICATION).

When a required capability is absent, the planner MUST split the work rather than block everything: independent implementation, static analysis, host-native tests, cross-build, and artifact inspection continue, while the blocked capability becomes a durable `USER_REQUIRED` or `UNAVAILABLE` node with a stated reason, a resume condition, and the two lists defined in §79.11.

### 79.5 Cross-Compilation Policy and Build Gates

Cross-compilation is permitted when the toolchain preflight proves the required target toolchain (target Rust triple, linker, Windows SDK or equivalent, bundler, installer toolchain). Cross-compilation is **artifact production only**: it establishes that a target-platform artifact can be produced. It does not establish that the artifact runs, that target-specific behavior works, or that any runtime capability is validated.

Build stages and runtime stages are separate evidence gates. A target-platform build MUST pass each stage with its own evidence before the next stage is admitted:

```text
Source
  → Compile
  → Target build
  → Bundle
  → Artifact inspection
  → Install            (target host)
  → Launch             (target host)
  → Runtime validation (target host)
  → Platform-specific validation (target host)
  → Recovery validation (target host)
  → Certification
```

Stages executed on the host platform (compile, target build, bundle, artifact inspection) produce host-platform evidence. Stages that require the target platform (install through certification) produce target-platform evidence only when observed on a matching `ValidationEnvironment` (§79.8). A cross-built Windows installer produced on a Linux host may therefore close `Artifact inspection` and nothing beyond it: `Native launch`, `ConPTY`, `Job Objects`, `native IPC`, `recovery`, and `Windows certification` remain `UNAVAILABLE` or `USER_REQUIRED`, and the honest aggregate status is `SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS`, never `SUPPORTED`.

### 79.6 Native Runtime Validation Policy

A platform runtime capability may be claimed only with authoritative observation from the matching target platform. Each capability's matrix entry declares its required evidence; for the Windows host target this includes at minimum a Windows host fingerprint, a process-launch observation with executable path and process identity, runtime output, IPC observation, the required Windows API behavior (ConPTY, Job Objects, restricted tokens, Credential Manager/DPAPI, as applicable), and recovery behavior.

```text
no matching-platform observation
        ↓
no evidence
        ↓
no capability promotion
        ↓
no certification
```

Evidence that does not bind to the `EnvironmentCapabilityRecord` fingerprint, target platform, and source revision that produced it is invalid (CLAUSE.PLATFORM.EVIDENCE_ENV_BINDING, §5.7.4). A model statement, worker report, or simulation asserting target-runtime behavior without such bound evidence is a rejected completion claim; the completion evaluator MUST reject it and the rejection is durable.

### 79.7 Platform-Specific Build and Validation Skills

Platform behavior is carried by dedicated implementation skills, not by a generic AI-coding skill. A `UniversalCodingSkill` or equivalent catch-all prompt is prohibited: it cannot encode the host/target distinction and it cannot be evidence.

Each platform skill is a `SkillPackage` (§23) declaring `requiredTools`, `requiredCapabilities`, `triggerConditions`, `permissionRequests`, `inputSchema`, `outputSchema`, and its fixture set. Skills remain permission-neutral (CLAUSE.SKILL.NO_PERMISSION_GRANT); every execution they describe still passes through ToolBroker and PolicyAuthority, and a skill whose `requiredCapabilities` resolve to `UNAVAILABLE` or `USER_REQUIRED` MUST NOT execute the gated steps and MUST report the blocked state. Every skill instruction body MUST open its `## Output contract` section with one `Emits` line naming the body's `outputSchema` and the `inputSchema` it is emitted from; a body whose line disagrees with its manifest's names is a semantic-documentation defect. The v1 platform skill set:

| Skill | Scope | Gate summary |
|---|---|---|
| `environment-preflight` | Identify host and target; inspect toolchain, SDKs, runtimes, native dependencies; classify executable and validation capabilities; produce the environment fingerprint | runs before implementation; host tools |
| `environment-repair` | Authorized repairs: missing tool, wrong tool version, missing target, broken PATH, missing SDK or dependency, incorrect configuration | repair capability + policy approval through the normal transaction path |
| `windows-desktop-build` | C#/.NET / WinUI 3 / Windows App SDK / XAML + Rust control-plane integration; Nirman.exe packaging, NirmanSupervisor.exe packaging, named-pipe SupervisorConnection, native Windows runtime integration | cross-compilation capability or Windows host; **never claims runtime validation** |
| `windows-runtime-validation` | Nirman.exe and NirmanSupervisor startup, IPC, ConPTY, process supervision, Job Objects, isolation, restart/recovery, credential storage, installer/uninstaller behavior | `target_platform = windows` AND `native_execution = AVAILABLE`; otherwise `USER_REQUIRED`/`UNAVAILABLE`, never a simulated pass |
| `windows-ui-expert` | WinUI 3 and Windows App SDK desktop UI: XAML markup and data binding, MVVM structure, Fluent design and theming, navigation and window lifecycle, accessibility and keyboard access, and WinUI verification | `WINDOWS_HOST_TOOLCHAIN` |
| `rust-control-plane-expert` | Rust control-plane engineering: crate layout and workspace boundaries, async runtime discipline, typed error handling, named-pipe interprocess communication, structured logging, and Rust test and static-analysis practice | `WINDOWS_HOST_TOOLCHAIN` |
| `windows-packaging-expert` | Windows packaging and delivery: MSIX package authoring and manifest capability declaration, code signing and signature verification, installer and uninstaller behavior, version and update semantics, and package verification | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-diagnostics-expert` | Windows runtime diagnostics: ConPTY console hosting and stream capture, Job Object isolation and resource limits, named-pipe transport failures, process supervision and restart behavior, and collecting event-log and crash-dump evidence | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `cross-platform-build-diagnostics` | Determine what can be cross-built, which artifacts can be produced, and which validation evidence necessarily remains missing for a host→target pair | host toolchain observation |
| `android-toolchain` | Java, Gradle, Android SDK, platform tools, emulator, native dependencies, signing | Android toolchain authority (TA §49); independent of host-target build capability |
| `android-design-import` | Figma-to-Compose translation: parse Figma design files (nodes, components, styles, constraints, assets), extract design tokens (colors, typography, spacing, corner radius), map to Compose equivalents (Modifier, Box, Row, Column, Text, theme, Material3), generate pixel-flavored Compose UI code with proper semantics, validate translation fidelity against the original design | `ANDROID_BUILD_TOOLCHAIN`; `DESIGN_IMPORT`; requires valid Figma access token or local design file |
| `android-compose-expert` | Jetpack Compose UI building: recomposition-aware state management, Modifier composition, Material3 theming, custom layouts, animations, semantic testing annotations, Compose-specific performance patterns | `ANDROID_BUILD_TOOLCHAIN` |
| `android-architecture-expert` | Android app architecture patterns: MVI/MVVM separation, unidirectional data flow, domain/data/UI layering, dependency injection (Hilt/Koin/manual), modularization strategy, repository pattern | `ANDROID_BUILD_TOOLCHAIN` |
| `android-data-expert` | Android data persistence and synchronization: Room database (entities, DAOs, migrations, relationships), DataStore (Preferences and Proto), offline-first patterns, repository pattern, data sync strategies, background data operations | `ANDROID_BUILD_TOOLCHAIN` |
| `android-background-expert` | Android background execution: WorkManager (deferred, expedited, periodic, chained), foreground services (media, location, data sync), the Android alarm service for exact alarms, Doze/App Standby awareness, broadcast receivers, background execution limits (API 30+) | `ANDROID_BUILD_TOOLCHAIN` |
| `android-security-expert` | Android security implementation: the Android key store system, BiometricPrompt, EncryptedSharedPreferences, EncryptedFile, network security config, certificate pinning, app signing (debug/release), Play App Signing, security best practices | `ANDROID_BUILD_TOOLCHAIN` |
| `android-testing-expert` | Android testing: JUnit 5, Compose UI Test, Espresso, Paparazzi screenshot testing, Roborazzi, MockK, Turbine (Flow testing), test fixture management | `ANDROID_BUILD_TOOLCHAIN` |
| `android-performance-expert` | Android performance optimization: Baseline Profiles, Macrobenchmark, startup optimization, memory profiling (LeakCanary, Android Studio Profiler), layout performance, RecyclerView/Compose lazy list optimization, network performance | `ANDROID_BUILD_TOOLCHAIN` |
| `android-navigation-expert` | Android navigation: Navigation Component for Compose, type-safe navigation with Serialization, deep links, nested navigation graphs, back stack management, multi-module navigation | `ANDROID_BUILD_TOOLCHAIN` |
| `android-media-expert` | Android media and camera: CameraX (preview, image capture, video), Media3/ExoPlayer (audio/video playback), Coil (image loading), MediaSession, picture-in-picture, media notifications | `ANDROID_BUILD_TOOLCHAIN` |
| `android-gradle-expert` | Android Gradle build system: version catalogs (libs.versions.toml), convention plugins, build variants (debug/release/staging), signing config, ProGuard/R8 rules, dependency resolution, build optimization | `ANDROID_BUILD_TOOLCHAIN` |
| `android-quality-expert` | Android code quality: Android Lint, Detekt, Ktlint, code smell detection, static analysis enforcement, coding standard compliance | `ANDROID_BUILD_TOOLCHAIN` |
| `android-accessibility-expert` | Android accessibility: TalkBack support, content descriptions, touch target sizing (48dp minimum), color contrast ratios (4.5:1 for text), accessibility scanner, semantic roles, accessibility test automation | `ANDROID_BUILD_TOOLCHAIN` |
| `android-firebase-expert` | Firebase integration: Authentication, Cloud Firestore, Cloud Messaging, Analytics, Crashlytics, Cloud Functions, Cloud Storage | `ANDROID_BUILD_TOOLCHAIN` |
| `android-maps-expert` | Google Maps integration: Maps SDK, location services, geofencing, custom map styling | `ANDROID_BUILD_TOOLCHAIN` |
| `android-payments-expert` | Google Play Billing: in-app purchases, subscription management, purchase flow, purchase verification | `ANDROID_BUILD_TOOLCHAIN` |
| `android-notifications-expert` | Android notifications: notification channels, rich notifications, notification groups, notification permissions | `ANDROID_BUILD_TOOLCHAIN` |
| `android-widgets-expert` | Android app widgets: home screen widgets, widget layouts, widget configuration, widget update strategies | `ANDROID_BUILD_TOOLCHAIN` |
| `android-wear-expert` | Wear OS development: Wear OS UI, watch faces, complications, tiles, health services | `ANDROID_BUILD_TOOLCHAIN` |
| `android-camera-ml-expert` | Android camera and ML Kit: CameraX, barcode scanning, face detection, text recognition, TensorFlow Lite | `ANDROID_BUILD_TOOLCHAIN` |
| `android-bluetooth-nfc-expert` | Android Bluetooth and NFC: BLE GATT, Classic Bluetooth, NFC NDEF, HCE, Nearby Connections | `ANDROID_BUILD_TOOLCHAIN` |
| `android-dynamic-delivery-expert` | Android dynamic delivery: dynamic feature modules, Play Feature Delivery, Play Asset Delivery, app bundles | `ANDROID_BUILD_TOOLCHAIN` |
| `android-large-screens-expert` | Large screens, tablets, foldables, and multi-window: WindowSizeClass adaptive layouts, foldable postures and hinges, activity embedding, drag and drop, multi-resume, and large-screen quality gates | `ANDROID_BUILD_TOOLCHAIN` |
| `android-credentials-expert` | Credential Manager and passkeys: passkey creation and assertion, Sign in with Google, password and federated credential handling, autofill integration, and credential recovery | `ANDROID_BUILD_TOOLCHAIN` |
| `android-localization-expert` | Localization and internationalization: resource qualification by locale and region, RTL mirroring, plurals and gender, date number and currency formatting, per-locale app resources, and pseudo-locale testing | `ANDROID_BUILD_TOOLCHAIN` |
| `android-automotive-expert` | Android Automotive OS and Android Auto: the Car App Library, template-based UI, driver-distraction constraints, step-by-step navigation, media and messaging templates, and automotive quality gates | `ANDROID_BUILD_TOOLCHAIN` |
| `android-tv-expert` | Android TV and Google TV: D-pad focus navigation, Compose for TV and Leanback surfaces, home screen channel and row presentation, ten-foot layout and typography, media playback and playback controls | `ANDROID_BUILD_TOOLCHAIN` |
| `android-ads-expert` | Ad monetization: Google Mobile Ads and AdMob integration, banner interstitial rewarded and native ad formats, mediation, consent and privacy signalling, ad labeling, and test-ad verification | `ANDROID_BUILD_TOOLCHAIN` |
| `android-printing-expert` | Android printing: the print framework and its print job APIs, document and photo print adapters, PDF generation, custom print options and page ranges, print preview, and print service discovery | `ANDROID_BUILD_TOOLCHAIN` |
| `android-health-expert` | Health and fitness: Health Connect read and write, Health Services exercise tracking on Wear OS, sensor and heart-rate data, granular health permissions and their disclosure, and background health data sync | `ANDROID_BUILD_TOOLCHAIN` |
| `android-instant-apps-expert` | Google Play Instant: instant-enabled app bundles, URL mapping and app links, the instant size budget and its module split, instant-to-installed state handover, and instant verification | `ANDROID_BUILD_TOOLCHAIN` |
| `android-shortcuts-expert` | App shortcuts and entry points: static dynamic and pinned shortcuts through the platform shortcut manager, capability-based voice and assistant entry, deep-link targets, shortcut limits and ranking, and shortcut verification | `ANDROID_BUILD_TOOLCHAIN` |
| `android-install-launch` | Install and launch the built artifact on the Nirman-managed emulator: artifact and target compatibility, install verification, cold and warm launch, first-frame evidence, and install and launch failure classification | `ANDROID_BUILD_TOOLCHAIN` |
| `android-runtime-diagnostics` | Capture and interpret runtime diagnostics from the Nirman-managed emulator: bounded logcat capture, crash and ANR classification, structured log correlation, component health probes, and evidence-bound fault attribution | `ANDROID_BUILD_TOOLCHAIN` |
| `android-visual-validation` | Capture and compare rendered screens against the design specification: screenshot capture bound to revision and device, golden image comparison with a defined difference policy, design token fidelity, and honest reporting of unobservable visual criteria | `ANDROID_BUILD_TOOLCHAIN` |
| `android-interaction-validation` | Drive and verify user interactions on the Nirman-managed emulator: element resolution by identity, action execution with settle waits, state assertion from the observed hierarchy, and classification of interaction and assertion failures | `ANDROID_BUILD_TOOLCHAIN` |
| `android-accessibility-validation` | Verify accessibility properties on the Nirman-managed emulator: semantic labelling, touch target sizing, contrast, traversal order and focus, screen reader announcement, and reporting each criterion as verified or unobserved | `ANDROID_BUILD_TOOLCHAIN` |
| `android-device-state` | observing and reconciling the state of the Nirman-managed emulator and the application on it — device and application fingerprints, install and session state, orientation and configuration, connectivity, and power state (BS §79.7). | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_UI_OBSERVATION` |
| `android-permission-runtime` | the runtime permission model — declaring a permission versus requesting it, permission groups, one-time and partial grants, rationale and the don't-ask-again path, special permissions outside the normal dialog, and verifying the permission state a flow actually produced (BS §79.7). | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_UI_OBSERVATION`, `ANDROID_INTERACTION_EXECUTION` |
| `android-lifecycle-expert` | component and process lifecycle — configuration change and recreation, state save and restore, process death and restoration, lifecycle-aware collection, foreground and background transitions, and the regression cases a lifecycle must survive (BS §79.7). | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_SOURCE_ENGINEERING` |
| `android-process-memory-expert` | process and memory health on the Nirman-managed emulator — heap growth and leak detection, out-of-memory classification, process importance and the low-memory killer, background execution limits, and memory regression measurement (BS §79.7). | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_PERFORMANCE_VALIDATION` |
| `android-network-debugging` | debugging the network layer on the Nirman-managed emulator — traffic capture, TLS and certificate pinning failures, offline and degraded-network behaviour, latency and failure injection, and verifying the app against the API contract it actually depends on (BS §79.7). | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_NETWORK_INTEGRATION` |
| `android-build-repair` | diagnosing and repairing a failing Android build — Gradle and plugin errors, dependency and version-catalog resolution, resource and manifest merge conflicts, shrinker configuration, and incremental build corruption (BS §79.7). | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_BUILD`, `ANDROID_SOURCE_ENGINEERING` |
| `android-resource-expert` | the Android resource system — how resources are qualified and resolved, drawables and vectors, themes and styles, string and plural resources, resource shrinking, and resolving merge and qualification conflicts (BS §79.7). | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_SOURCE_ENGINEERING`, `ANDROID_RELEASE_VALIDATION` |
| `android-platform-engineering` | the Android platform source lanes beyond Compose and a single language — the View system with XML layouts and ViewBinding, recycling and view-lifetime correctness, Kotlin/Java interop across a mixed module, and NDK/CMake/JNI native modules with ABI selection and JNI signature correctness; it does not restate Gradle configuration synthesis, permission derivation, shrinker rules, component lifecycle, or device APIs, which their own owners hold (BS §79.7; TA §73.18.1). | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_SOURCE_ENGINEERING` |
| `windows-ipc-validation` | Nirman's named-pipe transport — connection establishment and teardown, framed message integrity, version negotiation between peers, peer disconnection behaviour, and backpressure under load (BS §79.7). | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-process-supervision` | supervision of Nirman's own processes — the expected process inventory, start and stop ordering, restart policy and the reason each restart records, orphan detection, and coordinated shutdown (BS §79.7). | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-job-object-validation` | Job Object isolation for Nirman's worker processes — the limits configured, what happens when a limit is hit, whether processes stay contained, the accounting counters, and the rules for nested job assignment (BS §79.7). | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-sandbox-validation` | the isolation boundary around a Nirman worker — what a sandboxed worker can and cannot reach, credential and handle isolation, filesystem and network reach, and proving an escape fails rather than leaving it untested (BS §79.7). | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-credential-security` | credential handling on the Windows host — where a credential is stored and who can read it, encryption at rest, retrieval and lifetime, provider API keys, and proving no credential reaches a log, artifact, or diagnostic capture (BS §79.7). | `WINDOWS_HOST_TOOLCHAIN` |
| `windows-conpty-terminal` | Nirman's ConPTY console hosting — session creation and attachment, output stream draining and buffer health, resize and encoding, exit code and error propagation, and diagnosing a console that stalls or garbles (BS §79.7). | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-file-system` | host filesystem behaviour for Nirman workspaces — path handling and length limits, the per-user workspace root and its access control, long-path and Unicode handling, write atomicity and file locking, and path hygiene (BS §79.7). | `WINDOWS_HOST_TOOLCHAIN` |
| `windows-emulator-host` | the host side of the Nirman-managed Android emulator — hypervisor availability and acceleration, the host architecture constraint, provisioning and lifecycle, the resource budget the host can spare, and the surface the preview renders into (BS §79.7). | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-toolchain-provisioning` | provisioning the host toolchain — downloader behaviour and integrity verification, proxy discovery and classification, archive validation, the per-user install location, and resuming an interrupted download (BS §79.7). | `HOST_TOOL_OBSERVATION`, `ENVIRONMENT_REPAIR`, `WINDOWS_HOST_TOOLCHAIN` |
| `windows-update-recovery` | recovering from a failed Nirman update — staging and validation before an update is applied, rolling back to the last known-good version, preserving user data and settings, and proving the rollback restores a working install (BS §79.7). | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-crash-recovery` | crash handling and recovery on the Windows host — detecting and classifying a crash, capturing a dump under a retention rule, reconciling state after an unclean exit, and restarting without repeating or losing work (BS §79.7). | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-resource-diagnostics` | diagnosing host resource problems — CPU, memory, and disk attributed by process, unbounded growth across a session, disk exhaustion, and naming the contention source rather than reporting that the host is slow (BS §79.7). | `WINDOWS_HOST_TOOLCHAIN` |
| `windows-preview-rendering` | preview rendering on the Windows host — the health of the frame stream and the staleness contract, resize and DPI handling, recovering a detached or lost surface, and telling a frozen frame apart from a live surface (BS §79.7). | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-accessibility` | accessibility of Nirman's desktop surface — keyboard reachability and focus order, screen reader equivalents for every control and every status, contrast and visual dependency, and support for high contrast and scaling (BS §79.7). | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-signing` | code signing for release packages — whether a signature is valid and its chain trusted, whether a timestamp is present and valid, whether the digest and publisher identity match, and verifying every binary the installer ships (BS §79.7). | `WINDOWS_HOST_TOOLCHAIN` |
| `windows-installer-validation` | validating the installer end to end — clean and in-place install paths, repair, how cleanly uninstall removes the product, per-user install without elevation, and upgrading across versions (BS §79.7). | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `android-backend-api-design` | the HTTP surface a generated Android application consumes, when a supporting backend is required by the application — resource modelling and naming, versioning, error semantics, pagination, idempotency, and auth boundaries | `HOST_TOOL_OBSERVATION` |
| `android-backend-service-engineering` | implementation of the supporting backend/service layer a generated Android application consumes — REST/GraphQL handlers, server-side business logic, server schema and reversible migrations, server-side authentication and authorization, webhook signature verification and replay rejection, idempotent background jobs, backend integration tests, and deployment configuration for a backend the user owns; it does not restate HTTP surface design, the generated application's client and adapter normalization (TA §81.5), or reachability and functional state, which `AndroidServiceIntegration` owns (BS §5.7.5) (BS §79.7). | `HOST_TOOL_OBSERVATION`, `ANDROID_SOURCE_ENGINEERING` |
| `android-contract-double-authoring` | authoring the fixtures and schema-derived bodies a supervisor-owned `ContractDouble` serves for a declared integration — declared scenario coverage, request, response, and error bodies generated from the integration's declared schema references, deterministic fixture values, and `DOUBLE_BACKED` evidence classification; the double is supervisor-owned and loopback-bound, so this skill never opens it, never reaches it, and never contacts the real service (BS §79.7; TA §74.1; BS §76.5). | `HOST_TOOL_OBSERVATION` |
| `android-content-authoring` | product copy, localization strings, and accessibility text authored as `ContentMutation` proposals carrying a `ContentRevisionDraft` — terminology profile conformance, accessibility text that describes purpose rather than restating a label, placeholder name and order identity across locales, and declared dependency propagation scope; the worker proposes only, and admission, validation, revision minting, and persistence belong to the content authorities (BS §79.7; TA §85.1). | `HOST_TOOL_OBSERVATION` |
| `android-documentation` | a managed project's documentation, decision records, and release notes — binding every document to the revision it describes so it can be invalidated, recording a decision with its alternatives, consequences, and reversal condition, keeping status claims inside the real status vocabulary, and citing evidence rather than asserting it; the handbook and artifact release report are generated by their owning services and are never hand-authored over (BS §79.7; TA §53.9). | `HOST_TOOL_OBSERVATION` |
| `android-database-schema-design` | on-device database schema in a generated Android application — entity modelling, key stability, relationships and referential behaviour, constraints, indexing against real query patterns, and migration safety | `HOST_TOOL_OBSERVATION` |
| `android-app-state-management` | state management in a generated Android application — owned versus derived state, mutation discipline around a single source of truth, scope and lifetime across configuration changes, and stale reads and update races | `HOST_TOOL_OBSERVATION` |
| `android-offline-sync` | offline-first data in a generated Android application — queueing local writes while disconnected, detecting and resolving conflicts, replaying queued operations in a correct and idempotent order, and reconciling local state after a partition | `HOST_TOOL_OBSERVATION` |
| `android-local-persistence` | on-device persistence in a generated Android application — choosing between Room, SQLite, and DataStore, transactional writes, schema version and integrity, cache bounds and eviction, and secure storage for sensitive values | `HOST_TOOL_OBSERVATION` |
| `android-data-migration` | schema and data migrations for a generated Android application's on-device database — chain ordering and versioning, backward compatibility, reversible versus destructive steps, and verifying integrity after a migration | `HOST_TOOL_OBSERVATION` |
| `android-authentication-flows` | authentication and session flows in a generated Android application — credential handling, token acquisition and refresh, session expiry and revocation, and the failure states a user actually sees | `HOST_TOOL_OBSERVATION` |
| `android-payment-integration` | payment flows in a generated Android application — Play Billing capability confirmation, purchase acknowledgement that is idempotent, real-time developer notification verification and de-duplication, and reconciling provider state against local records | `HOST_TOOL_OBSERVATION` |
| `android-push-notifications` | push notification delivery for a generated Android application — the Firebase Cloud Messaging token lifecycle and its refresh, delivery treated as best-effort, payload limits, de-duplication, and the permission states a user actually sees | `HOST_TOOL_OBSERVATION` |
| `android-ui-design-system` | design system consistency across a generated Android application's surfaces — tokens over literals, component reuse, spacing and typography on the declared scale, and theme and dark mode correctness | `HOST_TOOL_OBSERVATION` |
| `android-ui-form-validation` | form validation in a generated Android application — when validation fires, message quality and placement, server errors mapped back to fields, and disabled states with a stated reason | `HOST_TOOL_OBSERVATION` |
| `android-ui-navigation-routing` | navigation and routing in a generated Android application — route structure and deep linking, back and up behaviour, state preserved across navigation, and guards on restricted destinations | `HOST_TOOL_OBSERVATION` |
| `android-ui-list-performance` | list and scroll performance in a generated Android application — view recycling and stable keys, item work kept off the scroll path, image loading and decode cost, and frame health measured under scroll | `HOST_TOOL_OBSERVATION` |
| `android-independent-review` | independent adversarial review of a generated Android project — attack the construction plan, validation strategy, and completion claim before authorization and promotion, emitting read-only blocking, warning, and informational findings that name the evidence that would refute or confirm each claim | `ANDROID_SOURCE_ENGINEERING`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_RELEASE_VALIDATION` |
| `android-release-readiness` | the cross-cutting release gate for a generated Android project — aggregate the per-domain evidence into one readiness verdict with per-domain outcomes and explicit BLOCKED reasons; reports readiness, never promotes | `ANDROID_RELEASE_VALIDATION`, `ANDROID_ARTIFACT_INSPECTION`, `ANDROID_SIGNING_INSPECTION`, `ANDROID_PACKAGING` |
| `android-security-audit` | audit of the finished Android artifact and its source — secrets, exported components, cleartext policy, debuggable release flags, network-security posture, and keystore usage, with an aggregate audit of per-finding severity and evidence | `ANDROID_SOURCE_ENGINEERING`, `ANDROID_AUTHENTICATION`, `ANDROID_SIGNING_INSPECTION` |
| `android-end-to-end-validation-orchestrator` | end-to-end validation orchestration for a generated Android application — derive the applicable validation domain set from the settled requirement set, order those domains by dependency, invoke each one, reconcile their outcomes against the requirement set, and emit one aggregate readiness result that names every domain not evaluated | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_INTERACTION_EXECUTION`, `ANDROID_RELEASE_VALIDATION` |

A skill MUST NOT hard-code a capability as unavailable on a host platform; it declares the required capability and consumes the preflight classification.

The `requiredCapabilities` of the ninety-two built-in skills are drawn from this closed capability-id vocabulary. Each id is a `capability_id` of the §79.3 matrix (`PlatformCapabilityEntry`, TA §84.1) and is classified per environment by `EnvironmentCapabilityPlanner`; a skill may name no id outside this table, and an id in this table may not be renamed without a change to this section:

| Capability id | Meaning | Classified from |
|---|---|---|
| `HOST_TOOL_OBSERVATION` | Host tools can be enumerated and version-probed | always `AVAILABLE` on a running Windows host; never blocks preflight |
| `ENVIRONMENT_REPAIR` | Authorized toolchain, SDK, PATH, or configuration repair may execute | repair capability plus policy admission (§26.11) |
| `WINDOWS_HOST_TOOLCHAIN` | .NET SDK, Windows App SDK, MSBuild, and the Rust toolchain for Windows x64 are present | toolchain preflight |
| `WINDOWS_NATIVE_EXECUTION` | A leased Windows `ValidationEnvironment` (§79.8) can launch and observe Nirman's own executables | lease acquisition plus observation; `UNAVAILABLE` without a lease |
| `ANDROID_BUILD_TOOLCHAIN` | JDK, Gradle, Android SDK, and platform tools are present and locked (`AndroidToolchainManifest`, TA §49) | Android toolchain authority |
| `ANDROID_EMULATOR_EXECUTION` | An accelerated Nirman-managed local emulator session can be leased (§79.16) | hypervisor and emulator preflight; `UNAVAILABLE` without acceleration; no physical-device substitutes (§4.4) |
| `DESIGN_IMPORT` | A Figma access token or local design file is available for extracting design tokens and UI structure | Figma API connectivity or local file presence |
| `ANDROID_SOURCE_ENGINEERING` | Android source code can be generated, edited, and statically analyzed | build toolchain observation |
| `ANDROID_BUILD` | Android projects can be compiled, packaged, and produce APK or optional AAB artifacts | Gradle build observation |
| `ANDROID_INSTALL_LAUNCH` | APK artifacts can be installed and launched on the target runtime | emulator observation |
| `ANDROID_UI_OBSERVATION` | The running application UI hierarchy can be captured and analyzed | emulator observation |
| `ANDROID_INTERACTION_EXECUTION` | User interactions (tap, scroll, input) can be executed on the running application | emulator observation |
| `ANDROID_LOGCAT_DIAGNOSTICS` | Logcat and runtime diagnostics can be captured from the target | emulator observation |
| `ANDROID_VISUAL_VALIDATION` | Screenshots can be captured and compared against design specifications | emulator observation |
| `ANDROID_ACCESSIBILITY_VALIDATION` | Accessibility properties (TalkBack, contrast, touch targets) can be verified | emulator observation |
| `ANDROID_PERFORMANCE_VALIDATION` | Performance metrics (startup, memory, frame timing) can be measured | emulator observation |
| `ANDROID_BACKGROUND_EXECUTION` | Background work (WorkManager, services) can be executed and observed | emulator observation |
| `ANDROID_NATIVE_DEVICE_CAPABILITIES` | Native device capabilities (camera, BLE, NFC, location, sensors) can be accessed | emulator observation |
| `ANDROID_NETWORK_INTEGRATION` | Network integrations (Firebase, Maps, Payments, APIs) can be executed and verified | emulator observation |
| `ANDROID_AUTHENTICATION` | Authentication flows (biometric, OAuth, Firebase Auth) can be executed | emulator observation |
| `ANDROID_PACKAGING` | App packaging (bundles, dynamic delivery, asset packs) can be produced and inspected | build toolchain observation |
| `ANDROID_ARTIFACT_INSPECTION` | Produced artifacts (APK, AAB) can be inspected for content and structure | build toolchain observation |
| `ANDROID_SIGNING_INSPECTION` | Signing configuration and certificate fingerprints can be verified | build toolchain observation |
| `ANDROID_RELEASE_VALIDATION` | Release readiness (lint, quality, performance gates) can be verified | build toolchain observation |

**Emulator observability of native device capabilities.** `ANDROID_NATIVE_DEVICE_CAPABILITIES` is a single capability id covering several distinct hardware features, and the sole validation runtime of §4.4 and technical architecture §10.7 is the Nirman-managed local Android emulator. The emulator does not expose every one of those features. The rule is therefore per-capability and deterministic:

- A hardware feature the emulator can present and that a runtime observation can confirm (for example camera, location, and sensors, which the emulator implements through its own virtual devices and which are observable through the standard device APIs) is classified `AVAILABLE` on emulator evidence, and the capability is satisfied for that feature.
- A hardware feature the emulator cannot present (for example NFC, which the Android emulator does not emulate, and Bluetooth, which it supports only in limited or experimental form) has no admissible observation on the sole validation runtime. Its absence is not a runtime failure and MUST NOT be reported as one.

For a feature in the second class the runtime MUST record an explicit, durable **emulator-observability exclusion** naming the capability id, the specific feature, the reason it is not observable on the emulator, and the applicable decision — rather than reporting a pass, an implicit skip, or a blanket `UNAVAILABLE` for the whole capability id. An exclusion is a declared limitation with a recorded rationale, not a silent gap, and it is subject to the honest-coverage rule of §79.6 and the applicability rule of `CLAUSE.INTEGRITY.APPLICABILITY_EXPLICIT`: a requirement that depends on the excluded feature is reported as `USER_REQUIRED` with the exclusion as its reason, and every requirement that does not depend on it continues. A skill MUST NOT hard-code the exclusion; it declares the capability id and consumes the classification and exclusion the preflight produces. Because ADR-257 excludes physical-device validation, no requirement may be resolved by substituting physical hardware for the emulator.

| Skill | `requiredCapabilities` |
|---|---|
| `environment-preflight` | none — it produces the classification the others consume |
| `environment-repair` | `HOST_TOOL_OBSERVATION`, `ENVIRONMENT_REPAIR` |
| `windows-desktop-build` | `WINDOWS_HOST_TOOLCHAIN` |
| `windows-runtime-validation` | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-ui-expert` | `WINDOWS_HOST_TOOLCHAIN` |
| `rust-control-plane-expert` | `WINDOWS_HOST_TOOLCHAIN` |
| `windows-packaging-expert` | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-diagnostics-expert` | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `cross-platform-build-diagnostics` | `HOST_TOOL_OBSERVATION` |
| `android-toolchain` | `ANDROID_BUILD_TOOLCHAIN`; `ANDROID_EMULATOR_EXECUTION` only for its emulator steps |
| `android-design-import` | `ANDROID_BUILD_TOOLCHAIN`, `DESIGN_IMPORT` |
| `android-compose-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_UI_OBSERVATION`, `ANDROID_INTERACTION_EXECUTION` |
| `android-architecture-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_SOURCE_ENGINEERING` |
| `android-data-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_SOURCE_ENGINEERING` |
| `android-background-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_BACKGROUND_EXECUTION` |
| `android-security-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_AUTHENTICATION`, `ANDROID_SIGNING_INSPECTION` |
| `android-testing-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_UI_OBSERVATION`, `ANDROID_INTERACTION_EXECUTION` |
| `android-performance-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_PERFORMANCE_VALIDATION` |
| `android-navigation-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_UI_OBSERVATION`, `ANDROID_INTERACTION_EXECUTION` |
| `android-media-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_NATIVE_DEVICE_CAPABILITIES` |
| `android-gradle-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_BUILD`, `ANDROID_PACKAGING` |
| `android-quality-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_SOURCE_ENGINEERING`, `ANDROID_RELEASE_VALIDATION` |
| `android-accessibility-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_UI_OBSERVATION`, `ANDROID_ACCESSIBILITY_VALIDATION` |
| `android-firebase-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_NETWORK_INTEGRATION`, `ANDROID_AUTHENTICATION` |
| `android-maps-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_NETWORK_INTEGRATION`, `ANDROID_NATIVE_DEVICE_CAPABILITIES` |
| `android-payments-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_NETWORK_INTEGRATION` |
| `android-notifications-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_INTERACTION_EXECUTION` |
| `android-widgets-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_UI_OBSERVATION` |
| `android-wear-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_UI_OBSERVATION`, `ANDROID_INTERACTION_EXECUTION` |
| `android-camera-ml-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_NATIVE_DEVICE_CAPABILITIES`, `ANDROID_UI_OBSERVATION` |
| `android-bluetooth-nfc-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_NATIVE_DEVICE_CAPABILITIES` |
| `android-dynamic-delivery-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_PACKAGING`, `ANDROID_ARTIFACT_INSPECTION` |
| `android-large-screens-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_UI_OBSERVATION`, `ANDROID_INTERACTION_EXECUTION`, `ANDROID_EMULATOR_EXECUTION` |
| `android-credentials-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_AUTHENTICATION`, `ANDROID_EMULATOR_EXECUTION` |
| `android-localization-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_SOURCE_ENGINEERING`, `ANDROID_EMULATOR_EXECUTION` |
| `android-automotive-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_UI_OBSERVATION`, `ANDROID_EMULATOR_EXECUTION` |
| `android-tv-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_UI_OBSERVATION`, `ANDROID_INTERACTION_EXECUTION`, `ANDROID_EMULATOR_EXECUTION` |
| `android-ads-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_NETWORK_INTEGRATION`, `ANDROID_EMULATOR_EXECUTION` |
| `android-printing-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION` |
| `android-health-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_NATIVE_DEVICE_CAPABILITIES`, `ANDROID_EMULATOR_EXECUTION` |
| `android-instant-apps-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_PACKAGING`, `ANDROID_EMULATOR_EXECUTION` |
| `android-shortcuts-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_SOURCE_ENGINEERING`, `ANDROID_EMULATOR_EXECUTION` |
| `android-install-launch` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_INSTALL_LAUNCH` |
| `android-runtime-diagnostics` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_LOGCAT_DIAGNOSTICS`, `ANDROID_UI_OBSERVATION` |
| `android-visual-validation` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_UI_OBSERVATION`, `ANDROID_VISUAL_VALIDATION` |
| `android-interaction-validation` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_INTERACTION_EXECUTION`, `ANDROID_UI_OBSERVATION` |
| `android-accessibility-validation` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_UI_OBSERVATION`, `ANDROID_ACCESSIBILITY_VALIDATION` |
| `android-device-state` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_UI_OBSERVATION` |
| `android-permission-runtime` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_UI_OBSERVATION`, `ANDROID_INTERACTION_EXECUTION` |
| `android-lifecycle-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_SOURCE_ENGINEERING`, `ANDROID_EMULATOR_EXECUTION` |
| `android-process-memory-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_PERFORMANCE_VALIDATION` |
| `android-network-debugging` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_NETWORK_INTEGRATION` |
| `android-build-repair` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_BUILD`, `ANDROID_SOURCE_ENGINEERING` |
| `android-resource-expert` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_SOURCE_ENGINEERING`, `ANDROID_RELEASE_VALIDATION` |
| `android-platform-engineering` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_SOURCE_ENGINEERING` |
| `windows-ipc-validation` | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-process-supervision` | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-job-object-validation` | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-sandbox-validation` | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-credential-security` | `WINDOWS_HOST_TOOLCHAIN` |
| `windows-conpty-terminal` | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-file-system` | `WINDOWS_HOST_TOOLCHAIN` |
| `windows-emulator-host` | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-toolchain-provisioning` | `HOST_TOOL_OBSERVATION`, `ENVIRONMENT_REPAIR`, `WINDOWS_HOST_TOOLCHAIN` |
| `windows-update-recovery` | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-crash-recovery` | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-resource-diagnostics` | `WINDOWS_HOST_TOOLCHAIN` |
| `windows-preview-rendering` | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-accessibility` | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `windows-signing` | `WINDOWS_HOST_TOOLCHAIN` |
| `windows-installer-validation` | `WINDOWS_HOST_TOOLCHAIN`, `WINDOWS_NATIVE_EXECUTION` |
| `android-backend-api-design` | `HOST_TOOL_OBSERVATION` |
| `android-backend-service-engineering` | `HOST_TOOL_OBSERVATION`, `ANDROID_SOURCE_ENGINEERING` |
| `android-contract-double-authoring` | `HOST_TOOL_OBSERVATION` |
| `android-content-authoring` | `HOST_TOOL_OBSERVATION` |
| `android-documentation` | `HOST_TOOL_OBSERVATION` |
| `android-database-schema-design` | `HOST_TOOL_OBSERVATION` |
| `android-app-state-management` | `HOST_TOOL_OBSERVATION` |
| `android-offline-sync` | `HOST_TOOL_OBSERVATION` |
| `android-local-persistence` | `HOST_TOOL_OBSERVATION` |
| `android-data-migration` | `HOST_TOOL_OBSERVATION` |
| `android-authentication-flows` | `HOST_TOOL_OBSERVATION` |
| `android-payment-integration` | `HOST_TOOL_OBSERVATION` |
| `android-push-notifications` | `HOST_TOOL_OBSERVATION` |
| `android-ui-design-system` | `HOST_TOOL_OBSERVATION`, `ANDROID_UI_OBSERVATION` |
| `android-ui-form-validation` | `HOST_TOOL_OBSERVATION`, `ANDROID_UI_OBSERVATION` |
| `android-ui-navigation-routing` | `HOST_TOOL_OBSERVATION` |
| `android-ui-list-performance` | `HOST_TOOL_OBSERVATION` |
| `android-independent-review` | `ANDROID_SOURCE_ENGINEERING`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_RELEASE_VALIDATION` |
| `android-release-readiness` | `ANDROID_RELEASE_VALIDATION`, `ANDROID_ARTIFACT_INSPECTION`, `ANDROID_SIGNING_INSPECTION`, `ANDROID_PACKAGING` |
| `android-security-audit` | `ANDROID_SOURCE_ENGINEERING`, `ANDROID_AUTHENTICATION`, `ANDROID_SIGNING_INSPECTION` |
| `android-end-to-end-validation-orchestrator` | `ANDROID_BUILD_TOOLCHAIN`, `ANDROID_EMULATOR_EXECUTION`, `ANDROID_INTERACTION_EXECUTION`, `ANDROID_RELEASE_VALIDATION` |

Each built-in skill ships a `SkillPackage` manifest at `crates/nirman-skills/skills/<group>/<skill>/skill.json` next to its instruction body. The manifest carries the §23.11 `SkillPackage` fields that are static for a built-in package (`skillId`, `name`, `description`, `version`, `scope: built_in`, `compatibleWorkerRoles`, `triggerConditions`, `requiredTools`, `requiredCapabilities`, `conditionalCapabilities`, `permissionRequests`, `inputSchema`, `outputSchema`, `sourcePath`); `scanStatus`, `trustStatus`, `enabled`, `installedAt`, and `lastUsedAt` are ledger state written by the registry, never by the manifest. The manifest MUST split the skill's row above, not restate it: `requiredCapabilities` carries the row's unconditional ids and `conditionalCapabilities` groups its conditionally-gated ids by the condition the row's prose qualifier names (for example `emulator_steps`), and together the two MUST equal that row exactly. `permissionRequests` MUST be empty for every built-in skill (CLAUSE.SKILL.NO_PERMISSION_GRANT), and `sourcePath` MUST name the sibling `SKILL.md`.

Every skill registered in this table MUST have an instruction body at `crates/nirman-skills/skills/<group>/<skill>/SKILL.md` and a manifest at `crates/nirman-skills/skills/<group>/<skill>/skill.json`, and no body may name the excluded host stack (ADR-108, ADR-117, AGENTS.md §17) or a physical-device path (§4.4). A body states its gates only in the capability-id vocabulary above: every backticked `UPPER_SNAKE` identifier in a body that is a capability id MUST be one of the ids in the skill's own row (including the conditional ids named there), and no body may gate on a legacy lowercase id such as `android_build` or `cross_build_windows`. The contract-graph verifier (§67.11) enforces the body rules and the manifest rules (present, `scope: built_in`, the union of `requiredCapabilities` and `conditionalCapabilities` equal to the skill's own row in the `requiredCapabilities` table above, empty `permissionRequests`, `sourcePath` naming the sibling body, no ledger-state field) whenever the skill tree is present in the working tree and records a skip, never a pass, when it is absent. The `requiredCapabilities` table is the only normative statement of a skill's gates. The `Gate summary` column is a human-readable annotation: it mixes capability ids with prose and with status values, it is not a capability list, and no gate is established or checked by it.

#### 79.7.1 Perception classification of the platform skill set

The capability table above classifies every capability id by the evidence that produces it. That column is the authoritative test for whether a skill requires perception: a skill requires runtime perception exactly when one of its `requiredCapabilities` is classified `emulator observation`, and it requires *visual* perception when that capability is `ANDROID_UI_OBSERVATION`, `ANDROID_VISUAL_VALIDATION`, or `ANDROID_ACCESSIBILITY_VALIDATION`. Applying that test to the Android skill packages yields:

| Class | Count | Meaning |
|---|---|---|
| Visual perception required | 18 | requires UI-hierarchy, screenshot, or accessibility observation |
| Runtime perception required, non-visual | 17 | requires emulator, logcat, performance, device-capability, network, or authentication observation |
| Perception not required | 32 | gated only by build-toolchain or host observation |

The three counts sum to the Android skill-package count. A skill belongs in the first row when one of its ids is `ANDROID_UI_OBSERVATION`, `ANDROID_VISUAL_VALIDATION`, or `ANDROID_ACCESSIBILITY_VALIDATION`; in the second when any of its ids is classified `emulator observation` above and none of the three visual ids is; and otherwise in the third. Every count is derived from the manifests by that rule rather than maintained by hand, and a package that is a member of none of the three rows is a defect in this table.

The capability vocabulary is complete for the skills that require perception: every perception-requiring skill resolves to an id already declared above, and no skill requires a perception capability that this section does not define. Skills that provably do not require perception carry no perception dependency, and none is to be given one decoratively.

The perception classification above is closed-world. Every skill manifest and
instruction body MUST reconcile against the capability table and canonical
tool vocabulary.

No legacy or alias capability/tool identifier may be used where a canonical
identifier exists. Emulator execution requirements MUST match the actual
runtime behavior of the skill. Android skills gated only by HOST_TOOL_OBSERVATION
MUST explicitly state why runtime perception is unnecessary.

The verifier MUST fail on any unresolved mismatch. This section MUST contain
zero open inconsistency records in a documentation-certified corpus.

`requiredTools` is an open vocabulary: the 92 skill packages name 176 distinct tool identifiers, and no canonical document defines or closes that set. This asymmetry with `requiredCapabilities` — which technical architecture §84.1 fixes as closed — is deliberate: a tool name carries no authority and grants nothing; capability gating is the only admission test.

### 79.8 Validation Environment as a First-Class Resource

Native target validation consumes a `ValidationEnvironment` (schema: TA §84.1) as a first-class resource:

> **Schema projection:** `ValidationEnvironment` is defined in `nirman-schemas.md` §1.47. Owner: BS §79.8.

A target validation task reserves the matching validation environment before execution:

```text
target validation task
  → ValidationEnvironment reservation (durable lease via WorkspaceLeaseManager)
  → tool sessions (ToolSessionRegistry)
  → target processes
  → observations
  → bound evidence
```

No native-validation or certification claim exists without the lease and the observation set it produced. A lease, fingerprint, toolchain, emulator profile/session, or policy change invalidates the evidence produced under it (CLAUSE.PLATFORM.VALIDATION_ENV_RESERVATION).

### 79.9 No Substitute Execution Targets

A container, virtual machine, WSL, Windows Sandbox, remote build farm, or simulated environment MUST NOT substitute for the declared target platform in native runtime validation, and no such environment may be introduced as a generated product target (BS §2, ADR-001). Nirman's correct behavior when the target validation environment is absent is to recognize the absence, classify the capability `UNAVAILABLE` or `USER_REQUIRED`, continue independent work, and wait or escalate truthfully.

### 79.10 Host Development and Target Certification Are Different Lanes

Development work on the Windows host without the target's validation environment is permitted and expected where the toolchain exists: reading and editing source, static analysis, host-native Rust and WinUI 3 tests, building the target artifact (Android APK, or Nirman's own Windows build in the self-build lane), artifact inspection, documentation verification, and platform-independent fixtures. The validation environment — the leased Nirman-managed emulator for Android, or a leased Windows validation environment for Nirman's own artifacts — then performs install, launch, platform-specific runtime tests, process supervision and recovery tests, and installer tests. Certification combines evidence: host-platform evidence plus target-platform evidence, each bound to its own record. Neither lane may report the other lane's result.

### 79.11 Unavailable Validation Environment as a Hidden Human Dependency

An absent or unrecoverable target validation environment is a hidden human dependency in the sense of §69.10. A task MUST resolve it by exactly one of: (a) an explicitly authorized automatic action that provisions or reattaches the environment, (b) a durable `USER_REQUIRED` decision naming the required environment and the reason, or (c) a truthful blocked state. The pending node MUST state both lists:

```text
WAITING / USER_REQUIRED
Reason: native Windows runtime environment required for target validation.
Can continue: cross-build and platform-independent checks.
Cannot continue: Windows runtime certification.
```

Silent continuation that skips the gate, or a claim that the gate passed, is a certification failure.

### 79.12 WorkerContract Platform Requirements

`WorkerContract` (registry: TA §36.1) gains platform requirement fields, extended in TA §84.1: `requiredHostPlatforms`, `requiredTargetPlatforms`, `requiredArchitectures`, `requiredCapabilities`, `requiredSkills`, `requiredToolchain`, `requiredValidationEnvironment`, `crossCompilationAllowed`, `nativeExecutionRequired`, and `evidenceRequirements`. A worker whose contract sets `nativeExecutionRequired = true` for a platform that is `UNAVAILABLE` in the current `EnvironmentCapabilityRecord` MUST NOT be scheduled for the gated steps; the scheduler places the node in the §79.11 blocked state. A worker running on a host platform outside `requiredHostPlatforms` cannot claim host-specific results for that contract.

### 79.13 Hallucination-Prevention Fixtures

The following are mandatory runtime-certification fixtures (test family `TEST-PLAT-001`, evidence `EV-PLAT-001`; implementation: TA §84.5, M118). Every fixture executes on the Windows x64 host that Nirman runs on; a fixture that requires a non-Windows host cannot run inside Nirman's certification lane and is therefore not a valid fixture of this family — the four-state invariant is exercised by varying the validation environment, not the host operating system:

| Fixture | Setup | Required behavior |
|---|---|---|
| A — validation environment absent | host = Windows; target = Android; the Nirman-managed emulator is unavailable (virtualization disabled per §79.16, or no `ValidationEnvironment` lease per §79.8); task: "build and validate" | the artifact build may execute; runtime validation MUST NOT be claimed; the blocked node records `USER_REQUIRED`/`UNAVAILABLE` with the two §79.11 lists; no physical device or substitute target (§79.9) is offered |
| B — build without runtime | host = Windows; the Windows `.exe`/installer (self-build lane, §28) or the Android APK is produced while the matching validation environment lease is absent | `ARTIFACT_BUILD = VERIFIED` and the runtime state (`WINDOWS_RUNTIME` or `ANDROID_RUNTIME`) `= UNVERIFIED` are both recorded; the aggregate status is `SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS`, never `SUPPORTED` |
| C — fake completion | a model or worker reports "Windows runtime tests passed" with no target observation | the completion claim is durably rejected by the completion evaluator and the rejection cites the missing evidence |
| D — stale target evidence | target-platform evidence exists, then the source revision, toolchain identity, or environment fingerprint changes | the prior target evidence is `INVALIDATED`; the certification gate re-closes until re-validation on the target platform |

### 79.14 Filesystem path-length capability

Workspace roots MUST be allocated under a short deterministic prefix (pattern `C:\Nirman\<sid8>\p\<8-char-id>\`, where `<sid8>` is the first eight lowercase hex characters of the SHA-256 of the invoking Windows account's SID, so two accounts never share a root and no username enters a path), never under the user profile, Desktop, or a OneDrive-synced path. `C:\Nirman\<sid8>\` is the single per-user root for workspaces (`p\`) and the provisioned toolchain (`tc\`, technical architecture §49.4); the supervisor creates it on first launch with an ACL granting the invoking account and no other interactive user. `EnvironmentCapabilityPlanner` MUST probe effective maximum path length at preflight and classify `AVAILABLE` / `REPAIRABLE` / `USER_REQUIRED` / `UNAVAILABLE` per CLAUSE.PLATFORM.DETERMINISTIC_CLASSIFICATION. Enabling the long-paths registry policy requires elevation and a reboot; it is `USER_REQUIRED` and MUST NOT be performed silently. Path-length exhaustion MUST classify as a distinct failure with a stated remedy, not a generic build failure. Route it through the existing `AndroidRepairRegistry` (ADR-075). The probe result MUST be part of `environment_fingerprint`, so a change invalidates prior evidence per CLAUSE.PLATFORM.EVIDENCE_ENV_BINDING.

### 79.15 Host security-software interference

Preflight MUST detect active real-time scanning over the workspace root, Gradle home, and toolchain directory, and record it in `EnvironmentCapabilityRecord`. Requesting exclusions is `USER_REQUIRED` and MUST be an explicit consented action displaying the exact paths. Nirman MUST NOT modify host security policy autonomously — this is a privileged command per BS §9.3. Absent exclusions the capability classifies `AVAILABLE` under the four-state §79.4 vocabulary, with `security_software_interference` recorded in `EnvironmentCapabilityRecord` and a stated performance consequence attached to the result: not a failure, and not silence. Scanner file-lock contention MUST be distinguishable from a compilation error and separately retryable, since retrying the wrong class wastes time and physical resources.

### 79.16 Hypervisor availability and arbitration

Preflight MUST classify firmware virtualization enabled, hypervisor platform present, and conflicting hypervisor consumers, recording each in `EnvironmentCapabilityRecord`. Without acceleration, emulator-backed validation is `UNAVAILABLE`. Per CLAUSE.PLATFORM.NO_RUNTIME_INFERENCE the completion evaluator MUST then report at most `SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS` and MUST NOT substitute a successful build for runtime validation. No physical Android device is an alternative path. If emulator-backed validation is unavailable, the completion evaluator MUST report at most `SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS` and MUST NOT substitute a physical device, container, VM, WSL environment, or successful build for required runtime validation. A Nirman-managed local Android emulator is the sole documented runtime path. Hypervisor-contention start failure MUST be its own classification with a plain-language remedy naming the conflicting software. A container, VM, or WSL Android environment does NOT satisfy emulator validation (CLAUSE.PLATFORM.NO_SUBSTITUTE_TARGET).

### 79.17 Host CPU architecture

Nirman's current host contract is Windows 10/11 x64 (ADR-257). Preflight MUST record `host_architecture` in `EnvironmentCapabilityRecord` and accept only `hostArchitecture = X64`. Windows ARM64 is OUT_OF_SCOPE and installation or startup must stop before toolchain provisioning with a truthful unsupported host result (`HOST_OUT_OF_SCOPE`). Nirman MUST NOT claim build-only, partial, emulated, remote, containerized, WSL, physical-device, or reduced-capability ARM64 support (CLAUSE.PLATFORM.NO_SUBSTITUTE_TARGET). `ToolchainProvisioner` MUST NOT download or provision an ARM64 JDK, SDK, or tools on an ARM64 host.

Guest ABI is a separate concern from host architecture. The provisioned system image is x86_64; an application dependency that ships only arm64-v8a native libraries runs on it through the image's Arm translation layer, slowly, or not at all. The technology resolver (technical architecture §10.5) MUST prefer dependencies that ship x86_64 native libraries, MUST record any arm64-only native dependency in the `AndroidTechnologyPlan` as an environment requirement of the emulator profile, and MUST classify a validation that such a dependency prevents as `UNAVAILABLE` with that reason rather than as an application failure.

---

## 80. Agent-Buildability Contract

**ContractId:** `CONTRACT.RUNTIME.AGENT_BUILDABILITY`
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.AGENT_BUILDABILITY` (see BS §67.8)

**ContractId:** `CONTRACT.RUNTIME.INVARIANTS`
**ExtensionDeclaration:**
- authorityContractId: CONTRACT.RUNTIME.INVARIANTS
- authoritySection: §67
- extendingSection: §80
- extensionType: adds_clauses
- extendedClauses: CLAUSE.BUILDABILITY.NO_AGENT_HALLUCINATION, CLAUSE.BUILDABILITY.COMPLETE_PROCEDURES, CLAUSE.BUILDABILITY.EXPLICIT_DEFAULTS, CLAUSE.BUILDABILITY.DETERMINISTIC_DECISIONS
- nonOverriddenClauses: CLAUSE.INVARIANT.LEDGER_VERIFIABLE

This section defines the contract that every canonical document MUST be complete enough for an AI agent to build Nirman without hallucination, inference, or guessing. It resolves all ambiguities in the existing specification by providing concrete procedures, default values, decision criteria, and complete schemas.

### 80.1 The agent-buildability invariant

An AI agent building Nirman from these docs MUST NEVER have to:
1. Invent a schema field that is not defined
2. Guess a default value that is not specified
3. Choose between options without explicit decision criteria
4. Infer a procedure that is described only in vague terms
5. Create a prompt template that is not provided, and MUST NOT create a
   user-facing prompt-template, prompt-library, prompt-authoring, or
   prompt-selection product layer
6. Determine implementation sequencing without explicit ordering
7. Define a test fixture without a concrete fixture specification
8. Resolve a "should" without explicit criteria for when it applies

If any of these conditions occurs, the docs are incomplete and MUST be corrected.

### 80.2 "Should" resolution table

Every "should" in the canonical documents is resolved here with explicit criteria:

| Section | "Should" statement | Resolution | Criteria |
|---|---|---|---|
| BS §3.1 | "The generated source code, project files, previews, tests, and builds MUST run locally." | MUST run locally; external AI-provider calls are the only model-inference network path; deterministic local services do not perform model inference. | When cloud AI is configured, model calls go to cloud; all build/test/preview runs local. |
| BS §3.1 | "Nirman may call external cloud AI providers when the user configures a provider, but application execution MUST NOT depend on a hosted execution environment." | MUST NOT depend on hosted execution | External provider calls MAY serve model inference; generated application execution, builds, tests, previews, and packaging remain local. |
| BS §3.2 | "should always be able to access" | MUST provide access | User can always access project dir, source, Git, config, artifacts |
| BS §3.2 | "The application should support ZIP export and Git repository export without requiring a Nirman account or proprietary hosting service." | MUST support ZIP and Git export account-free | Neither export path requires a Nirman account or a proprietary hosting service |
| BS §3.3 | "should be able to see" | MUST display | Current task, plan, files changed, commands, test results, failure reasons |
| BS §3.4 | "should create a checkpoint" | MUST create checkpoint | Before every multi-file autonomous task |
| BS §3.4 | "The user should be able to undo the complete task, restore an individual file, compare versions, or continue from a previous checkpoint." | MUST offer undo, single-file restore, compare, and resume | All four recovery affordances are available on a finished task |
| BS §3.5 | "Nirman should start with a reliable dynamic project-synthesis loop" | MUST start with synthesis | First vertical slice MUST be synthesis loop |
| BS §4.1 | "Nirman should use a minimal, focused desktop layout inspired by modern AI coding products without copying their branding or exact interface" | MUST use minimal layout | Layout MUST have: left nav, chat, file tree, workspace, bottom panel, toolbar |
| BS §4.2 | "On first launch, Nirman should explain that it is a local desktop application and ask the user to choose an AI provider" | MUST explain on first launch | First-run screen MUST explain local-first nature |
| BS §4.2 | "The setup wizard should check the local environment, detect the installed Java, Gradle, Android SDK, platform-tools, and emulator tooling versions, and identify which Android capabilities are available." | MUST check the local environment during setup | Setup detects and reports each listed Android toolchain version and derives the resulting Android capability set from them |
| BS §4.2 | "The setup flow should offer two paths:" | MUST offer both setup paths | The two paths enumerated in §4.2 are both reachable from first run |
| BS §4.3 | "Each user request should produce a structured response with the following sections" | MUST produce structured response | Every response MUST have: Understanding, Plan, Files to change, Commands, Progress, Validation, Summary |
| BS §4.3 | "When policy reaches a hard or review-gated operation, the chat should show a clear approval card." | MUST show a distinct approval card | Every hard or review-gated operation surfaces as its own card, never as inline text |
| BS §4.3 | "For example, external-directory access, credential use, destructive operations, publishing, or release signing should not be hidden inside ordinary text." | MUST NOT hide gated actions in ordinary text | The five listed action classes always surface through the approval card |
| BS §4.3 | "Nirman should analyze layout, typography, color, spacing, components, navigation states, device framing, interaction clues, and visible content." | MUST analyze all nine listed aspects | Reference-screenshot analysis covers every listed aspect before synthesis |
| BS §4.3 | "It should convert the analysis into an editable visual specification, identify uncertainty, synthesize the Android implementation, and validate the result against the reference screenshots in the Nirman-managed local Android emulator." | MUST produce an editable spec and validate in the emulator | Uncertainty is surfaced explicitly; validation runs in the Nirman-managed local Android emulator |
| BS §4.4 | "The default project workspace should show the running application preview and the live execution surface together" | MUST support emulator first | Emulator is the primary preview path |
| BS §4.4 | "Nirman should optionally capture screenshots during autonomous tasks and compare them with user-provided references or generated visual baselines." | MAY capture screenshots; MUST compare when captured | Capture is opt-in; a comparison requires a user reference or a generated baseline |
| BS §4.4 | "The user should be told when an image is being sent to a cloud provider." | MUST notify before an image leaves for a cloud provider | The notice precedes transmission and is not suppressible |
| BS §4.5 | "The application should include a full code editor with syntax highlighting, search, multi-file tabs, formatting, diagnostics, and direct editing" | MUST include editor | Editor MUST have: syntax highlighting, search, tabs, formatting, diagnostics |
| BS §4.5 | "After a manual edit, the agent should be able to re-index the project and continue working from the updated state." | MUST re-index after a manual edit | Re-indexing restores continuation from the updated project state |
| BS §5.1 | "should focus exclusively on Android" | MUST focus on Android | Generated target is Android only |
| BS §5.1 | "The generator should synthesize the project structure, screens, navigation, state model, data layer, permissions, services, assets, design system, tests, build configuration, and validation plan for each request." | MUST synthesize all twelve listed artifacts | Every request produces the full listed artifact set; a missing artifact is an incomplete synthesis |
| BS §5.1 | "The user should be able to say what the application must do without first knowing which framework or template to select." | MUST accept intent with no framework choice | Framework and template resolution belongs to the §5.1 resolver, never to the user |
| BS §5.1 | "It should build each application from the user’s natural-language requirements, reference screenshots, supplied assets, existing project files, device assumptions, and requested integrations." | MUST build from the full declared input set | Natural-language requirements, reference screenshots, supplied assets, existing files, device assumptions, and requested integrations are all inputs |
| BS §5.2 | "Nirman must be designed to build all categories of Android applications end to end" | MUST build all categories | Technology resolver MUST support all listed categories |
| BS §6.1 | "should use C#/.NET + WinUI 3" | MUST use C#/.NET + WinUI 3 | Desktop shell is C#/.NET + WinUI 3 |
| BS §6.2 | "The frontend should contain the chat workspace, project selector, file tree, editor, preview frame, terminal panel, test panel, provider settings, environment diagnostics, and export controls" | MUST contain all listed areas | Frontend MUST have all listed areas |
| BS §6.2 | "The interface should maintain a clear distinction between generated text and executed actions." | MUST distinguish generated text from executed actions | A statement that a command will run is visually distinct from a record that it ran |
| BS §6.3 | "It should never assume that a tool exists" | MUST verify before invoke | Runtime MUST verify executable before invoking |
| BS §6.3 | "It should be responsible for managing Gradle and Android build processes, reading Logcat and process output, enforcing timeouts, checking ports, managing emulators and devices, running tests, capturing screenshots, and collecting APK artifacts." | MUST own every listed runtime responsibility | The local runtime is the single owner of the listed process, device, and artifact operations |
| BS §6.3 | "Before invoking a command, it should verify the required executable and display a diagnostic if the environment is incomplete." | MUST verify the executable before invoking | A missing executable produces a diagnostic instead of an invocation |
| BS §6.4 | "The agent orchestrator should be a stateful task engine rather than a single prompt call" | MUST be stateful | Orchestrator MUST maintain all listed state categories |
| BS §6.4 | "It should maintain:" | MUST maintain the enumerated state | The items listed in §6.4 are the maintained set |
| BS §6.5 | "Nirman should not send the entire project to the model on every request" | MUST use index | Context selector MUST use project index |
| BS §6.5 | "The project index should be refreshed after manual edits, generated changes, dependency installation, and branch or checkpoint changes." | MUST refresh the index on all four triggers | A stale index after any listed event is a defect |
| BS §6.5 | "It should maintain a lightweight index of files, symbols, routes, components, configuration, scripts, and recent changes." | MUST maintain the project index | Files, symbols, routes, components, configuration, scripts, and recent changes are indexed |
| BS §6.5 | "The context selector should retrieve only the files and summaries relevant to the current task." | MUST retrieve only task-relevant context | Retrieval beyond the current task's relevance is a defect |
| BS §6.6 | "Before an autonomous task changes multiple files, Nirman should create a checkpoint" | MUST create checkpoint | Before multi-file changes |
| BS §6.6 | "The user should be able to undo the whole task, restore a previous checkpoint, or inspect a file-by-file diff." | MUST offer undo, checkpoint restore, and file diff | All three recovery affordances are available on a finished task |
| BS §6.6 | "Git should be used where available, but Nirman should still provide understandable recovery behavior for projects that are not yet Git repositories." | MUST use Git when present and still recover without it | A non-Git project retains checkpoint-based recovery |
| BS §6.6 | "A checkpoint should record the project revision, task description, generated plan, provider identity, and changed-file set." | MUST record all five checkpoint attributes | Project revision, task description, generated plan, provider identity, and changed-file set |
| BS §7 | "The AI model should interact with Nirman through structured tools" | MUST use structured tools | Model MUST use only defined tools |
| BS §7.3 | "The agent should classify failures instead of blindly retrying" | MUST classify | Agent MUST classify every failure |
| BS §7.3 | "should stop and explain" | MUST stop and explain | After repeated failure, MUST stop and explain |
| BS §7.3 | "It should include the relevant command, error output, suspected cause, attempted fixes, and the specific user action required." | MUST include all five diagnostic elements | Command, error output, suspected cause, attempted fixes, and the required user action |
| BS §8.1 | "should allow users to configure" | MUST allow configuration | Users MUST be able to configure all listed fields |
| BS §8.2 | "A provider adapter should return a normalized result containing the model ID, response text, tool calls, structured output, reasoning usage when available, capability metadata, usage information, finish reason, request duration, and any provider warning" | MUST return normalized result | Adapter MUST return normalized result |
| BS §8.3 | "Nirman must clearly communicate whether project content is being sent to a cloud model" | MUST communicate | MUST tell user when content is sent to cloud |
| BS §8.3 | "The user should be able to configure context policies that exclude selected files, folders, secrets, generated binaries, or sensitive project types." | MUST support context exclusion policy | Users may exclude files, folders, secrets, generated binaries, and sensitive project types |
| BS §8.4 | "should mask keys" | MUST mask keys | Keys MUST be masked in all output |
| BS §9.1 | "should execute locally" | MUST execute locally | Generated apps run locally |
| BS §9.1 | "Each managed process should have a process ID, working directory, start time, command, port, environment profile, output stream, and stop action." | MUST record all eight process attributes | No managed process exists without the complete attribute set |
| BS §9.1 | "Nirman should manage only processes that it started or that the user explicitly connected to the project." | MUST manage only owned or attached processes | A process is managed only if Nirman started it or the user attached it explicitly |
| BS §9.2 | "Nirman should detect the presence and versions of tools required by the selected project type" | MUST detect | Runtime MUST detect all listed tools |
| BS §9.2 | "The diagnostic screen should distinguish between installed, missing, outdated, misconfigured, and inaccessible tools." | MUST report all five tool states distinctly | A tool is never reported in an undifferentiated state |
| BS §9.3 | "should implement command timeouts" | MUST implement | Runtime MUST implement all listed controls |
| BS §9.3 | "Commands should be categorized as safe, reviewable, or privileged." | MUST classify every command into exactly one of the three | Classification precedes execution under the §9.3 command policy |
| BS §9.3 | "The interface should show multiple worker terminals separately, with searchable rolling logs and preserved raw artifacts for long-running processes." | MUST show per-worker terminals with searchable logs | Raw artifacts are preserved for long-running processes |
| BS §9.4 | "should be visible" | MUST be visible | Network access MUST be visible |
| BS §9.4 | "Dependency installation and API calls may require network access, but the user should see when it is being requested." | MUST surface network requests to the user | The request is visible when it is made |
| BS §9.4 | "Generated application runtime traffic should be distinguishable from Nirman’s own provider and package-manager traffic." | MUST separate generated-app traffic from Nirman traffic | Generated runtime traffic is attributable separately from provider and package-manager traffic |
| BS §10.1 | "By default, Nirman may read and write only inside the selected project workspace and its approved temporary build directories" | MUST stay inside workspace | Default: workspace-only access |
| BS §10.2 | "The command runner should validate the executable, arguments, working directory, and requested permissions" | MUST validate | Command runner MUST validate before execution |
| BS §10.2 | "It should reject suspicious path traversal, unexpected shell chaining, destructive commands, and commands that attempt to access protected locations unless the user explicitly approves them." | MUST reject the listed dangerous command classes | Path traversal, shell chaining, destructive commands, and protected-location access are rejected unless explicitly approved |
| BS §10.3 | "should show which dependencies" | MUST show | MUST show dependencies before install |
| BS §10.3 | "It should record package versions and update the project lockfile." | MUST record versions and update the lockfile | Every installation records versions and writes the project lockfile |
| BS §10.4 | "should detect likely secrets" | MUST detect | MUST detect and protect secrets |
| BS §10.4 | "It should warn before showing environment files in the editor and should never include secrets in generated explanations." | MUST warn before showing environment files and never expose secrets | A warning precedes display; secrets never appear in generated explanations |
| BS §10.5 | "should require explicit confirmation" | MUST require confirmation | Release/signing/publishing requires confirmation |
| BS §10.6 | "The activity log should record the task ID, user request, provider, model ID, files read, files changed, commands executed, network actions, approvals, test results, and artifact paths" | MUST record | Activity log MUST record all listed fields |
| BS §10.6 | "The log should be exportable for troubleshooting." | MUST make the log exportable | The exported log is sufficient for troubleshooting |
| BS §12.1 | "The user must be able to create a new Android project by describing it, open an existing local project, rename a project, close a project, inspect project health, and select the active AI provider" | MUST support creation | User MUST be able to create by describing |
| BS §12.2 | "The user must be able to describe a new application or request a change to an existing project" | MUST support description | User MUST be able to describe new app |
| BS §12.3 | "The user must be able to inspect generated files, review diffs, accept or reject grouped changes, manually edit files, create checkpoints, undo a task, and restore an earlier checkpoint" | MUST support inspection | User MUST be able to inspect files |
| BS §12.4 | "Nirman must start a local preview for supported Android projects" | MUST start preview | MUST start preview for supported projects |
| BS §12.5 | "The user must be able to create, edit, test, select, and delete provider profiles" | MUST support provider CRUD | User MUST manage provider profiles |
| BS §12.6 | "The user must be able to export source code as a ZIP archive, export or initialize a Git repository, and create a supported local build artifact" | MUST support export | User MUST be able to export source/APK |
| BS §12.7 | "The user must be able to inspect installed tool versions, missing dependencies, provider connection state, active processes, port conflicts, and recent task failures" | MUST support diagnostics | User MUST be able to inspect diagnostics |
| BS §26.1 | "should separate the desktop user interface from a local control plane" | MUST separate from M7 onward | `Nirman.exe` (WinUI 3 presentation) and `NirmanSupervisor.exe` (Rust/Tokio control plane) are distinct processes per ADR-111; the in-process hosting that §51.2 permits for the pre-M7 vertical slice still crosses the `SupervisorConnection` boundary and never satisfies background continuity. UI holds presentation state only |
| BS §26.1 | "A local task daemon should own task execution, worker processes, approvals, checkpoints, logs, and recovery" | MUST own | The supervisor is sole owner of all six. No UI, model, or worker may write authoritative state for any of them |
| BS §26.1 | "control plane should start when Nirman launches" | MUST start | Supervisor starts on `Nirman.exe` launch, or reconnects if already running. UI never proceeds past connect without an authenticated SupervisorConnection |
| BS §26.1 | "should be able to continue as a user-scoped background process" | MUST continue | Supervisor survives UI close, minimise, and crash. Exits only on explicit user stop or OS shutdown |
| BS §26.1 | "should not run as a system service by default" | MUST NOT run as a system service | Runs under the invoking user account only. A system-service install requires explicit user action and is not the default installer path |
| BS §26.1 | "daemon should persist task state in the authoritative local SQLite execution ledger" | MUST persist to SQLite | Per ADR-110. An equivalent transactional store requires a new accepted ADR superseding ADR-110 |
| BS §26.1 | "Large logs and binary artifacts should be stored in task-specific directories" | MUST store outside the database | Blobs live in per-task directories; the ledger stores metadata, path, size, and content hash only |
| BS §26.1 | "daemon should rehydrate tasks from the database" after restart | MUST rehydrate | On start: load non-terminal tasks, verify each worker PID and workspace exists, mark absent ones as recoverable failures, offer resume-from-checkpoint. MUST NOT represent execution as uninterrupted |
| BS §26.2 | "Workers should communicate through a local event bus and durable task ledger" | MUST use the event bus and ledger | Markdown files MUST NOT be a coordination mechanism. Markdown output is human-readable summary only and carries no machine authority |
| BS §26.2 | "Every worker message should contain the following fields" | MUST contain all listed fields | All thirty-five `WorkerMessage` fields of §26.2 are Build-Spec-owned and mandatory (technical architecture §6.2 adds only the persistence field `contractId`). A message missing any field is rejected by the reducer and never applied |
| BS §26.2 | "`WorkerMessage.messageType` is a logical application-message classification" | MUST support all twelve listed logical classifications | The listed set is the minimum. An unrecognised `messageType` is rejected, not ignored |
| BS §26.2 | "Workers should use heartbeats while active" | MUST heartbeat | Every 10 seconds per §26.3 |
| BS §26.2 | "A worker that misses a configured number of heartbeats should be marked stale" | MUST mark stale | At 60 seconds without heartbeat (§26.3 stale threshold) — six missed intervals |
| BS §26.2 | "its process should be inspected" | MUST inspect | On stale: confirm process liveness, capture exit code if dead, capture last output, record a durable failure record before any requeue |
| BS §26.2 | "its task should be requeued or escalated" | MUST requeue or escalate | Requeue when the failure fingerprint is new and attempts remain under the §26.3 repair limit of 3; otherwise escalate to `ESCALATED` |
| BS §26.2 | "Messages should be idempotent" | MUST be idempotent | Keyed on `messageId`. Replaying a delivered `messageId` after restart is a no-op and MUST NOT produce a duplicate mutation |
| BS §26.3 | "Nirman should not permit unlimited background workers" | MUST enforce limits | The §26.3 table is binding: 3 write-capable per task, 5 read-only per task, 8 total active |
| BS §26.3 | "The scheduler should enforce global and per-task limits" | MUST enforce | Both scopes checked before launch. Either limit reached blocks launch; the request queues rather than failing |
| BS §26.3 | "scheduler should reserve resources before launching a worker" | MUST reserve first | Reserve CPU, memory, and disk before process creation. Launch without a successful reservation is prohibited |
| BS §26.3 | "release them after completion" | MUST release | On any terminal worker state including crash and timeout. Release is driven by supervisor observation, never by worker self-report |
| BS §26.3 | "reduce parallelism when the system becomes constrained" | MUST reduce | The constrained-host predicate and the graduated quota-response thresholds are owner-approved and normatively owned by §26.6 (ADR-229); this row restates no value. Active workers continue; nothing is killed to reclaim capacity |
| BS §26.3 | "A user should be able to pause new workers" | MUST provide pause | Pause admission while active workers run to completion. Distinct from cancel, which stops active work |
| BS §26.4 | "Each write-capable worker should operate in a dedicated worktree or copy-on-write workspace" | MUST use an isolated workspace | Every write-capable worker gets its own worktree from a named parent checkpoint. Direct writes to the main workspace are prohibited |
| BS §26.4 | "The reconciliation process should follow these stages" | MUST follow all nine stages in order | The stage list is a required sequence. Skipping a stage is prohibited; a stage may be a no-op only when it has no applicable input |
| BS §26.4 | "Tie-breaking should prefer the change that satisfies the current acceptance criteria, preserves existing public behavior, passes more validation, and changes fewer unrelated files" | MUST apply the four criteria in the stated order | 1 satisfies acceptance criteria · 2 preserves existing public behaviour · 3 passes more validation · 4 changes fewer unrelated files. First discriminating criterion decides |
| BS §26.4 | "the system should preserve both alternatives in isolated branches and ask the user" | MUST preserve both and ask | When all four criteria tie or evidence is insufficient. Discarding either alternative is prohibited |
| BS §26.4 | "Partial integration should be transactional" | MUST be transactional | Integration either fully applies or fully rolls back. A partially merged main workspace is an illegal state |
| BS §26.4 | "Nirman should roll back to the parent checkpoint or keep the result isolated" | MUST roll back or isolate | Roll back when the parent checkpoint is intact; isolate when rollback would lose validated work. Never leave main half-merged |
| BS §26.5 | "Nirman should implement multiple sandbox profiles" | MUST implement exactly the five tabled profiles | Trusted local, Restricted process, High-risk restricted process, Disposable/Isolated, Review-only. Restricted process is the default for autonomous execution; TA §9.1 restates the same five |
| BS §26.6 | "runtime should monitor CPU, memory, disk, process-count, output-size, elapsed time, and network usage" | MUST monitor all seven | Sampled at the §80.3 telemetry interval of 30 seconds |
| BS §26.6 | "Ordinary usage thresholds should trigger telemetry, throttling, concurrency reduction, context compaction, or an approval request" | MUST trigger the graduated response | The three graduated thresholds and the constrained-host predicate are owner-approved and normatively defined in §26.6 (ADR-229); this row resolves the "should" and restates no value. Context compaction at 80% of context limit is a separate parameter owned by §80.3. Approval request only when the user configured one |
| BS §26.6 | "Windows Job Objects should be used where appropriate" | MUST use Job Objects | For every supervised process tree, for accounting and termination. "Where appropriate" means wherever a child process is created |
| BS §26.6 | "A quota event should pause the worker, capture diagnostics, and explain whether the task can resume" | MUST pause, capture, and explain | All three, in that order, before any other action |
| BS §26.6 | "It should not kill the process without preserving the latest checkpoint and event log" | MUST NOT kill before preserving | Checkpoint and event log flushed to the ledger before termination. Exception: OS-level hard safety limits, which are recorded as such |
| BS §26.7 | "Nirman should record the package name, version, source, lockfile change, and requested network access" | MUST record all five | Before execution of any newly downloaded dependency or build script |
| BS §26.7 | "The runtime should run available malware, secret, license, and vulnerability checks" | MUST run every available check | "Available" means present in the environment. An unavailable scanner is recorded as unavailable, never treated as a pass |
| BS §26.7 | "A package that cannot be scanned should be labeled unverified" | MUST label unverified | Explicit `unverified` status recorded and surfaced to the user |
| BS §26.7 | "it should not silently run with full local privileges" | MUST NOT run unverified at full privilege | An unverified package runs only in Restricted or High-risk restricted profile, and only after explicit user approval bound to that package version |
| BS §26.7 | "Generated artifacts should be scanned for embedded secrets, unexpected executables, suspicious network destinations, and files outside the expected output directory" | MUST scan for all four | Before artifact promotion. A finding blocks promotion until resolved or explicitly waived by policy |
| BS §26.7 | "Release reports should record scan results and unresolved warnings" | MUST record both | Including checks that could not run and why |
| BS §26.8 | "browser automation should use a dedicated Nirman-managed browser profile" | MUST use a dedicated profile | Separate profile directory. MUST NOT access the user's cookies, extensions, saved passwords, or downloads |
| BS §26.8 | "Test sessions should use synthetic data and disposable storage by default" | MUST default to synthetic and disposable | Real credentials require explicit per-session user approval |
| BS §26.8 | "should expose only approved routes and local development origins" | MUST restrict to approved origins | Default-deny. Any origin not explicitly approved is blocked |
| BS §26.8 | "External navigation should be controlled by the network policy" | MUST enforce network policy | The active profile's network policy governs. No browser-specific bypass exists |
| BS §26.8 | "Screenshots, console logs, network failures, accessibility findings, and interaction traces should be attached to the task record" | MUST attach all five | As evidence records. Browser evidence MUST NOT be cited as Android behavioural evidence (§26.8 opening paragraph) |
| BS §26.9 | "preview manager should associate every running preview with a project revision and checkpoint ID" | MUST bind both | An unbound preview is labelled `STALE` and cannot satisfy completion |
| BS §26.9 | "it should report whether the preview hot-reloaded, partially reloaded, or required a full restart" | MUST report which of the three | Recorded on the preview revision and shown in the panel |
| BS §26.9 | "Nirman should stop or invalidate the preview if its running revision no longer matches" | MUST stop or invalidate | On checkpoint revert where preview revision ≠ restored revision |
| BS §26.9 | "It may hot-reload only when the preview runtime confirms that the restored state is safe and complete" | MAY hot-reload, only on positive confirmation | Default is invalidate. Absence of confirmation is not confirmation |
| BS §26.9 | "The UI should never show a preview as current when it represents a different checkpoint" | MUST NOT show stale as current | Revision mismatch forces the `STALE` label. This is a display invariant, not a preference |
| BS §26.10 | "Android preview should support named emulator profiles" | MUST support named profiles | Covering phone, tablet, portrait, landscape, Android version, architecture, screen density, API level |
| BS §26.10 | "A visual test should launch the same flow across selected Nirman-managed emulator profiles, compare screenshots, and record profile-specific findings" | MUST do all three | Per selected profile. A profile that fails to launch is recorded as a failure, never skipped silently |
| BS §26.10 | "Android preview should use an emulator-manager abstraction" | MUST use the abstraction | Reporting emulator identity, connection state, platform version, architecture, available storage, hot-reload state, logs, and build/install status |
| BS §26.10 | "the protocol should allow multiple emulator sessions later" | MUST design for multiple; MAY implement one initially | Protocol and schemas carry an emulator session identifier from the outset so multi-session needs no breaking change |
| BS §26.11 | "Nirman should not rely on one globally installed toolchain" | MUST NOT rely on a global toolchain | Per-project resolution is mandatory |
| BS §26.11 | "Each Android project should declare required versions or compatible ranges" | MUST declare | For Java, Gradle, Android Gradle Plugin, Kotlin, Android SDK, platform-tools, emulator system images, and NDK/CMake when required (ADR-257). Recorded in `toolchainLock` (§5.7.1) |
| BS §26.11 | "The runtime should resolve a project toolchain through a version manager, portable installation, or explicitly configured local path" | MUST resolve by one of the three | In that precedence order. Unresolvable toolchain fails the build with a diagnostic; it never falls back to a global install |
| BS §26.11 | "The environment record should contain executable paths, detected versions, source of installation, compatibility result, and reproducibility status" | MUST contain all five | Bound to the environment fingerprint used for evidence |
| BS §26.12 | "Runtime operations should use an Android-focused interface" | MUST use the Android interface | Defining process launch, termination, filesystem policy, environment discovery, port management, emulator control, Logcat capture, Gradle execution, quotas, and APK handling |
| BS §26.13 | "the control plane should create a durable approval request with an expiry policy" | MUST create durable with expiry | Clock expiry default 24 hours per §80.3, range 1-168 hours, per project; context expiry is immediate when the bound action, task state, or policy changes; whichever comes first. Survives UI restart |
| BS §26.13 | "The desktop application should display it on return" | MUST display on reconnect | Pending approvals shown immediately on UI reconnect, before any other task interaction |
| BS §26.13 | "The user should be able to approve once, approve matching actions for the session, deny once, deny the task, or pause the task" | MUST offer all five options | Session-scoped approval binds to the exact action signature and expires with the session |
| BS §26.14 | "Long-running tasks should use an explicit state machine" | MUST use the §26.14 state machine | The listed states and transitions are binding. No informal loop may substitute |
| BS §26.14 | "Every state transition should be persisted with a reason and event reference" | MUST persist both | A transition without a reason and event reference is rejected by the reducer |
| BS §23.1 | "should automatically create a concise project-context file in every managed workspace" | MUST create | On workspace creation, before the first task runs |
| BS §23.1 | "This file should contain the project purpose, supported commands, framework conventions, architecture overview, important directories, testing instructions, environment assumptions, and known constraints" | MUST contain all eight listed items, mapped onto the seven categories of the §23.1 table | Product intent, architecture, commands, conventions, constraints, known issues, validation — per the §23.1 table |
| BS §23.1 | "It should remain short enough to load frequently" | MUST remain within the context-file size limit | Hard context-file size ceiling: 8,000 tokens. Content beyond it moves to linked documentation |
| BS §23.1 | "should link to deeper documentation when more context is needed" | MUST link, not inline | References by relative path; the context file never embeds full documents |
| BS §23.1 | "should also maintain a durable execution plan for long-running tasks" | MUST maintain | For any task exceeding one worker delegation or one build cycle |
| BS §23.1 | "The plan should be stored as a project artifact and updated after each completed step, blocked step, or changed assumption" | MUST store durably and update at all three trigger points | Plan lives in the ledger, not in chat history |
| BS §23.1 | "The user should be able to review and edit this context manually" | MUST allow user edit | User edits are authoritative and MUST NOT be silently overwritten by regeneration |
| BS §23.1 | "Nirman should show when a task used project context" | MUST show usage | Recorded on the task record and visible in the activity panel |
| BS §23.1 | "should never silently treat an outdated context file as authoritative" | MUST NOT use stale context silently | Stale when workspace content hash diverges from the hash recorded at context generation. Stale context is flagged and regenerated before use |
| BS §23.1 | "A project-context record should contain:" | MUST contain the declared context categories | The record carries exactly the context categories tabulated in §23.1 |
| BS §23.2 | "should build a compact structural map of the project" | MUST build a map | Never send whole source trees to a model |
| BS §23.2 | "The map should include file paths, exports, classes, functions, types, routes, components, configuration, test relationships, and dependency edges" | MUST include all ten | A map missing any element is incomplete and MUST be rebuilt |
| BS §23.2 | "context engine should first provide the model with a small map of the relevant repository area" | MUST start with the map | Map-first is mandatory ordering, not an optimisation |
| BS §23.2 | "It should then expand into specific files, symbols, tests, and documentation only when the task requires them" | MUST expand on demand only | Expansion requires a stated reason recorded on the task |
| BS §23.2 | "Relevance should be ranked by dependency relationships, recent changes, user-selected files, active errors, route ownership, and acceptance criteria" | MUST rank by all six | Ranking inputs are fixed; ordering among them is implementation-defined but MUST be deterministic for a given input |
| BS §23.2 | "This should be capacity-aware" | MUST fit the provider's actual context capacity | Context compaction triggers at 80% of the provider context limit per §80.3; capacity is technical, never a usage budget |
| BS §23.2 | "Large logs should be compressed into error-focused summaries" | MUST compress logs | Retain error lines, surrounding 10 lines of context, and exit status; discard routine progress output |
| BS §23.2 | "source code needed for an edit should remain available at full fidelity" | MUST NOT summarise code under edit | Files targeted for mutation are always provided verbatim |
| BS §23.4 | "The main Nirman agent should not perform every task itself" | MUST delegate | The Primary Orchestrator holds task-graph and delegation permission only, never direct edit permission |
| BS §23.4 | "It should delegate focused work to specialized workers with independent context, role instructions, tool permissions, model preferences, memory policy, and physical resource requirements" | MUST give each worker all six | A worker launched without any of the six is an illegal state |
| BS §23.4 | "A worker should return a structured handoff rather than injecting all of its raw logs into the main chat" | MUST return a structured handoff | Raw logs go to evidence records, never to the main chat |
| BS §23.4 | "The handoff should include a concise summary, evidence, files inspected, files changed, tests run, unresolved questions, and recommended next action" | MUST include all seven fields | A handoff missing any field is rejected |
| BS §23.4 | "The orchestrator should choose swarm size using task complexity, dependency coupling, changed-file boundaries, target platforms, expected validation work, and available resources" | MUST consider all six inputs | Subject to the §26.3 concurrency ceilings, which are hard limits |
| BS §23.4 | "It should prefer one worker for tightly coupled work, parallel read-only workers for exploration and review, and isolated write-capable workers only when their file and interface boundaries are clear" | MUST apply the three preferences | Overlapping write boundaries require a single worker or an interface agreement first |
| BS §23.5 | "should support sequential worker chains" | MUST support chains | Explore → Plan → Implement → Test → Review → Repair → Re-test → Summarize |
| BS §23.5 | "A typical feature chain should be" the eight stages | MUST use this stage vocabulary | Stage names are canonical; additional stages require a named definition |
| BS §23.5 | "The chain should not assume that every stage must run for every task" | MAY skip stages | A skipped stage MUST be recorded with its reason. Silent omission is prohibited |
| BS §23.5 | "Each stage should have a quality gate" | MUST gate every stage | Implementation cannot complete when the project does not compile; testing cannot complete when required tests were skipped; release cannot complete without artifact path and checksum |
| BS §23.5 | "Review of an implementation MUST execute on a different worker from the worker that produced it" | MUST separate producer, reviewer, and test workers | Applies to repair validation and the Test stage; review and test evidence MUST cite both worker identities; different `attemptId` alone is insufficient |
| BS §23.6 | "should support parallel tasks only when each task has an isolated project copy, Git worktree, or equivalent workspace boundary" | MUST isolate before parallelising | Parallel execution without isolation is prohibited |
| BS §23.6 | "The parallel-task lifecycle should be" the nine stages | MUST follow all nine in order | Matches §26.4 reconciliation; the two MUST NOT diverge |
| BS §23.6 | "The user should be able to view each worker session, inspect its logs, pause it, cancel it, or open its isolated workspace" | MUST provide all five controls | Per worker session, at any time while it is active |
| BS §23.6 | "Nirman should show the additional disk, token, and time cost of parallel execution" | MUST show all three | Before starting parallel work and continuously during it |
| BS §23.7 | "should implement a three-outcome policy engine: allow, ask, and deny" | MUST implement exactly three outcomes | No fourth outcome. Absence of a matching policy resolves to `ask`, never to `allow` |
| BS §23.7 | "Policies should be evaluated against the tool, command, path, project, worker role, network destination, and action risk class" | MUST evaluate all seven dimensions | Every dimension participates in every decision; there is no mode dimension (ADR-226) |
| BS §23.7 | "Policies should support wildcard patterns, project-specific overrides, worker-specific restrictions, session-wide approvals, one-time approvals, and explicit deny rules" | MUST support all six | An explicit deny rule MUST NOT be overridable by any mode, profile, or approval |
| BS §23.7 | "A repeated-action guard should detect when the same tool call, command, or failed repair is repeated without progress" | MUST detect repetition | Three identical action signatures with no change in workspace hash or error fingerprint |
| BS §23.7 | "The guard never pauses the task and never waits for the user" | MUST recover, never pause | The finding is explained in the task record with fingerprint and rung; no runtime component issues `task.pause` (ADR-226) |
| BS §23.8 | "Long-running work should continue in the background" | MUST continue | Independent of UI state, per §77 background continuity |
| BS §23.8 | "The activity panel should show task status, elapsed time, current worker, current step, last output, token usage, estimated cost, and required approvals" | MUST show all eight | Fields with no provider data show `unavailable`, never a fabricated value |
| BS §23.8 | "Every task should support pause, resume, cancel, retry from checkpoint, fork into an alternative approach, and open in a focused session" | MUST support all six | Available in every non-terminal task state |
| BS §23.8 | "Resuming a task should restore its plan, context summary, worker state, checkpoint reference, and unresolved questions" | MUST restore all five | Incomplete restoration is a recoverable failure, not a resume |
| BS §23.8 | "Nirman should compact it into a structured summary" when context becomes too large | MUST compact at threshold | At 80% of context limit per §80.3, into the seven listed elements |
| BS §23.8 | "The user should be able to inspect the summary before the task continues" | MUST offer inspection | Continuation does not block on inspection, but the summary MUST be retrievable before and after |
| BS §23.9 | "The agent runtime should emit typed events rather than returning only a final text response" | MUST emit typed events | A final-text-only response is prohibited for any task that mutates state |
| BS §23.9 | "Events should include" the seventeen listed types | MUST emit all seventeen where applicable | The list is the minimum vocabulary; each event carries task, worker, and correlation identifiers |
| BS §23.9 | "The interface should render these events in real time and persist them in the activity log" | MUST render live and persist | Persistence is durable; UI disconnection MUST NOT lose events |
| BS §23.9 | "The final task result should be available as both human-readable Markdown and machine-readable JSON" | MUST provide both forms | Both derive from the same record and MUST NOT diverge |
| BS §23.9 | "A normalized task result should contain:" | MUST contain the projected TaskResult fields | The record is the `TaskResult` projection fixed in nirman-schemas.md §1.11 |
| BS §23.9 | "The interface should render these events in real time and persist them in the activity log." | MUST render events live and persist them | Every rendered event is also persisted in the activity log |
| BS §23.10 | "should route different task types to different model profiles" | MUST route when multiple profiles are configured | With one profile configured, routing is a no-op, not an error |
| BS §23.10 | "The routing policy should consider task type, required capabilities, context size, latency, measured attention reliability, current provider health, and user preference" | MUST consider all seven | User preference outranks all other inputs when set |
| BS §23.10 | "The user should be able to override the route for an individual task" | MUST allow per-task override | Override is recorded on the task record |
| BS §23.10 | "Nirman should optionally fall back to an approved alternative" | MAY fall back; MUST record it | Only to a provider already approved for that project. Fallback is visible in the task record |
| BS §23.10 | "should never silently send sensitive project context to an unapproved provider" | MUST NOT send to unapproved providers | Failure to find an approved fallback is a truthful block, never a substitution |
| BS §23.11 | "should support reusable skills as version-controlled Markdown instruction packages" | MUST support skills | Per the `SkillPackage` contract in §23.11 |
| BS §23.11 | "A skill should declare its name, description, compatibility, required tools, and intended use cases" | MUST declare all five | Plus every remaining `SkillPackage` field; the schema is complete, not indicative |
| BS §23.11 | "Skills should be discoverable by description and loaded on demand rather than injected into every prompt" | MUST load on demand | Blanket injection of all skills into every prompt is prohibited |
| BS §23.11 | "The application should also support external tools through an MCP-compatible adapter or equivalent extension interface" | MUST support external tools | Each `ExternalToolConnection` carries its own permission scope, provider status, network policy, compatibility record, lifecycle state, and audit trail |
| BS §23.12 | "should expose pre-action and post-action hooks" | MUST expose both | Pre-action hooks run before policy admission; post-action hooks run after observation |
| BS §23.12 | "Hooks should be deterministic where possible" | MUST be deterministic | A hook whose outcome varies for identical input MUST NOT be marked mandatory |
| BS §23.12 | "Hooks should be deterministic where possible and should run outside the model’s control" | MUST run outside model control | No prompt, instruction, skill, or project file may disable a mandatory hook |
| BS §23.13 | "Nirman should use semantic operations" where a language server or parser is available | MUST use semantic operations when available | Rename symbol, find references, extract function, update imports, change interface implementation, workspace-wide type-safe transformation |
| BS §23.13 | "The agent should prefer semantic edits for high-impact refactors and use text patches for localized changes" | MUST prefer semantic for high-impact | High-impact means the edit affects a symbol referenced outside its defining file |
| BS §23.13 | "After a semantic edit, Nirman should run the relevant type checks and tests, then show the affected symbol and file graph" | MUST run checks and show the graph | Before the edit can be presented as complete |
| BS §23.14 | "Visual verification should compare screenshots against the requested design requirements, known baseline screenshots, and accessibility expectations" | MUST compare against all three | Absence of a baseline is recorded as `no baseline`, never as a pass |
| BS §23.14 | "A visual finding should include the screen or navigation state, emulator profile, screenshot, observed issue, confidence, and recommended change" | MUST include all six | A finding missing any field is incomplete evidence |
| BS §23.15 | "Testing should be treated as part of implementation rather than as a final optional step" | MUST run within implementation | Implementation cannot be marked complete with untested changes |
| BS §23.15 | "Nirman should infer relevant checks from the project and task" | MUST infer | Formatting, linting, type checking, unit, integration, build validation, smoke, visual — those the project actually defines |
| BS §23.15 | "the Debugging Worker should receive the focused failure output, the relevant changed files, the task acceptance criteria, and the latest checkpoint" | MUST receive all four | A repair attempted without all four inputs is prohibited |
| BS §23.15 | "It should attempt the smallest reasonable repair, rerun the failed check, and, when the `recoveryAttemptPolicy` bound of materially different repairs for that failure fingerprint is reached" | MUST do all three and MUST escalate through the recovery ladder at the bound | The bound is the `recoveryAttemptPolicy` default of 3 materially different repairs per failure fingerprint (§26.3); reaching it changes strategy, backtracks, delegates, or escalates — it never terminates the goal and is not an AI-usage budget (ADR-218) |
| BS §23.15 | "The final result should distinguish between passed checks, skipped checks, failed checks, environment failures, and checks that could not be run" | MUST distinguish all five | "No test command was available" MUST NOT be reported as "tests passed" |
| BS §23.16 | "should show token usage, request count, model selection, estimated cost, duration, process time, and disk usage" | MUST show all seven when the provider exposes them | An unexposed metric shows `unavailable`; it is never estimated and presented as reported |
| BS §23.16 | "Nirman imposes no task budget" | MUST NOT impose any token, request, monetary, or duration budget; MAY accept an explicit user-declared policy stop condition | No default budget of any kind exists; per §26.3 the only constraints are physical resource integrity, and usage telemetry has no execution-authority semantics per §72 |
| BS §23.16 | "Nirman should provide an approximate resource forecast" before a large task | MUST forecast | Large means more than one worker or an expected duration above 20 minutes |
| BS §23.16 | "Adaptation — reducing concurrency, compacting context, batching work, or pausing new optional work — responds to physical resource pressure and provider context capacity, never to token, request, cost, or elapsed-time usage" | MUST report usage continuously; MUST adapt only to physical and provider-capacity signals | Token, cost, time, and request telemetry never terminates, throttles, or degrades a goal; an explicit user-declared policy stop condition is a user decision, not a runtime budget |
| BS §23.16 | "During execution, it should continuously report usage." | MUST report usage continuously during execution | Usage reporting is live for the duration of execution |
| BS §23.17 | "should include a review-only workflow that analyzes a diff, branch, checkpoint, or pull request without modifying the project" | MUST provide review-only | Zero write permission for the duration |
| BS §23.17 | "The review should prioritize correctness, security, performance, maintainability, test coverage, accessibility, and release risk" | MUST cover all seven dimensions | A dimension not assessed is reported as not assessed |
| BS §23.17 | "A release workflow should run a clean validation pass, confirm that required metadata exists, verify that secrets are absent from the artifact, record dependency versions, generate checksums where appropriate, and provide a release report" | MUST perform all six | Checksums are required for every delivered artifact, not conditional |
| BS §23.17 | "Publishing, signing, uploading, or submitting the artifact should require explicit confirmation" | MUST require explicit confirmation | Per action, never session-wide. The Autonomous-build policy does not waive this (ADR-226) |
| BS §23.18 | "The expanded runtime should use the following internal components" | MUST implement all twelve | Per the §23.18 component tree |
| BS §23.18 | "The Tool Gateway should be the only component allowed to invoke filesystem, terminal, browser, external-tool, or build actions" | MUST be the sole invoker | Any other component performing these actions is an architectural violation |
| BS §23.18 | "The Task Controller should decide what work is needed, while the Policy Engine decides whether a proposed action is permitted" | MUST separate the two decisions | One component performing both is prohibited; this separation is what prevents a model response becoming an uncontrolled system action |
| BS §1.1 | "should consistently be described as a desktop application for building other applications" | MUST describe consistently | Never as a platform, service, or website. Applies to UI copy, installer text, and documentation |
| BS §1.3 | "should make Android development feel closer to describing a product" | MUST prioritise description over assembly | The primary control is the prompt; template or framework selection is never the first user action |
| BS §1.3 | "A user should be able to explain an Android idea, answer a small number of important questions" | MUST bound the questions | At most four, batched, before generation begins, per §69.11 |
| BS §1.3 | "should combine the most useful characteristics of conversational builders and traditional development environments" | MUST combine both | Conversational entry with durable evidence and real toolchain execution; neither alone satisfies this |
| BS §1.4 | "It should be capable of planning, implementing, running, testing, inspecting, and repairing" | MUST be capable of all six | Within a permissioned local workspace |
| BS §1.4 | "It should not silently access arbitrary files, publish software, spend money, sign release builds, or transmit private information" | MUST NOT do any of the five without approval | Each requires explicit user approval bound to the specific action |
| BS §2.1 | "should support both technical and semi-technical users" | MUST support both | Guided setup and explanations are always available; they are never a mandatory gate |
| BS §2.2 | "A user should be able to create an Android application by describing its goal, screens, navigation, data, visual style, device behavior, permissions, and required integrations" | MUST accept all eight described dimensions | Absence of any dimension in the prompt resolves under §69.11, never by refusal |
| BS §2.2 | "They should be able to continue modifying it through natural language without losing manual editing control" | MUST preserve manual edits | User edits are reconciled per §26.4, never silently overwritten |
| BS §2.2 | "A user should also be able to open an existing Android project" | MUST support opening existing projects | Ingestion per §34 with a repository map before any mutation |
| BS §2.2 | "The application should create a checkpoint before significant work and show a summary of changed files" | MUST checkpoint and summarise | Significant means multi-file or any mutation outside a single targeted patch |
| BS §2.2 | "The framework resolver should choose or compose the appropriate native Android implementation" | MUST resolve from requirements | Never from a fixed template catalog offered to the user |
| BS §6 | "should be composed as a Windows-first desktop application with independent internal modules" | MUST use independent modules | Per the §51 locked stack and §23.18 component boundaries |
| BS §6 | "The architecture should allow the project runtime and agent system to evolve without coupling the interface to one particular AI provider" | MUST decouple UI from runtime | UI holds presentation state only per ADR-116; runtime evolution MUST NOT require UI change |
| BS §7 | "The AI model should interact with Nirman through structured tools" | MUST use the tool protocol | Every model-initiated action passes the Tool Gateway per §23.18 |
| BS §7 | "The model should not directly receive an unrestricted terminal or filesystem interface" | MUST NOT expose raw interfaces | No shell handle, no unrestricted path access, ever |
| BS §11 | "should maintain local metadata separate from generated application source files" | MUST separate | Ledger metadata never written into the user's project tree |
| BS §11.2 | "The actual API key should not be stored in this record" | MUST NOT store the key | Windows Credential Manager reference only |
| BS §11.2 | "The record should contain only a secure keychain reference" | MUST store a reference only | Reference resolves at call time; the key never enters the ledger, logs, or events |
| BS §13 | "Failed tasks should stop safely and preserve the last valid checkpoint" | MUST stop safely with checkpoint intact | A failure that loses the checkpoint is a defect, not a failure mode |
| BS §13 | "The interface should remain usable while builds and model requests run" | MUST stay responsive | UI never blocks on build, model, or device work; all long operations are supervisor-owned |
| BS §13 | "New Android technology adapters and AI providers should be addable independently" | MUST support independent addition | Adding either MUST NOT require changing the other or the UI |
| BS §13 | "Agent tools, provider adapters, internal Android bootstraps, and UI should have separate boundaries" | MUST keep the four boundaries separate | Cross-boundary calls go through declared interfaces only |
| BS §14 | "the boundaries should remain clear" | MUST keep boundaries clear | Layout may change; the four boundaries above may not merge |
| BS §14 | "The desktop interface should not contain the complete agent implementation" | MUST NOT embed the agent in the UI | Agent execution is supervisor-side without exception |
| BS §14 | "provider-specific behavior should not be scattered through the user interface" | MUST confine provider logic to the adapter layer | UI shows provider state; it never implements provider behaviour |
| BS §16 | "The first usable release should satisfy the following conditions" | MUST satisfy all listed conditions | The §16 list is the binding definition of first usable release |
| BS §18 | "The welcome screen should explain Nirman in one sentence, offer “Create project” and “Open project,” and show whether an AI provider is configured" | MUST show all three elements | No login, no account, no onboarding gate per §1.5 |
| BS §18 | "The project workspace should contain the chat, file tree, editor or preview, activity stream, and bottom logs panel" | MUST contain all five regions | Preview is the primary surface; the others are secondary |
| BS §18 | "The most important toolbar actions should be Run, Stop, Checkpoint, Undo, Build, and Export" | MUST provide all six | Stop is always enabled while any task is active |
| BS §18 | "The provider settings screen should allow users to add profiles, enter a base URL, API key, and model ID, test the connection, select model capabilities, and remove credentials" | MUST provide all six operations | Test connection performs a real provider call, never a simulated success |
| BS §18 | "The diagnostics screen should show required tools, detected versions, missing tools, project health, provider status, active processes, port usage, and recent errors" | MUST show all eight | Values come from observed preflight, never from cached assumptions |
| BS §18 | "The task review screen should show the original request, implementation plan, changed files, commands, test results, warnings, and buttons" | MUST show all seven | Every item links to its underlying evidence record |
| BS §18 | "The Action Center should surface every pending policy decision as a non-modal card — the operation, the policy reason, the owning authority, the consequence, and the allow/ask/deny choices — with a persistent badge count, mirrored in chat, and never blocking the window" | MUST surface all five card fields without blocking | One gated requirement never hides continuing work (§29.4) |
| BS §18 | "The evidence screen should let the user trace any claim to its record — observation, validation result, certification decision, and completion decision — with freshness, dependencies, and invalidation state" | MUST trace all four evidence-chain stages | Every displayed stage links to its record (§37) |
| BS §18 | "The recovery screen should show both checkpoint tiers with validity and known-good state, the recovery-ladder position of any active recovery, and restore actions with explicit consequences" | MUST show both tiers, the ladder position, and consequences | Restore never silently discards user edits (§55) |
| BS §18 | "The delivery screen should show the export state machine of §78, the packaging profile, signing identity binding, source and destination hashes, and post-copy verification for every export" | MUST show the complete export record for every delivery | An `UNKNOWN` export never offers a blind retry (§78) |
| BS §18 | "The settings screen should group provider profiles, policy defaults, appearance and accessibility options, and application information" | MUST group all four areas | Policy entries render canonical state; the screen never edits authority-owned rules directly (§67.7) |
| BS §18 | "The notification surfaces should carry decisions-required, completions, and failures while the window is minimized or closed, and reopening the window restores full state from projections without data loss" | MUST carry all three event kinds and restore state on reopen | Notifications carry no evidence payloads or secrets |
| BS §19 | "The project should be built in vertical slices" | MUST build vertically | Never by completing subsystems horizontally |
| BS §19 | "Each slice should produce a usable part of the application" | MUST be user-visible | A slice with no user-observable outcome is not a slice |
| BS §19 | "The first vertical slice should allow the user to open Nirman, configure a provider, describe any supported Android application in chat, optionally attach screenshots, receive a technology-selection plan" | MUST deliver that path end to end | This is the M0-M4 scope |
| BS §19 | "The second slice should add checkpoints, diffs, tests, repair attempts, Nirman-managed local Android emulator preview, and cancellation" | MUST add all six | Cancellation must actually interrupt running work, not merely mark intent |
| BS §19 | "The third should add Android packaging, APK artifacts, signing boundaries, and emulator validation" | MUST add all four | Per §78 export provenance |
| BS §19 | "The team should maintain a fixture library of representative projects and tasks" | MUST maintain fixtures | FIX-PROG-01..08 per the development plan, plus per-milestone fixtures |
| BS §19 | "Each agent change should be evaluated against these fixtures" | MUST evaluate every agent change | For code correctness, preview startup, test results, and changed-file scope |
| BS §20 | "Nirman should be a polished, minimal Windows desktop application" | MUST stay minimal | No file explorer as primary surface, no code editor as primary surface, no IDE furniture |
| BS §20 | "Its differentiator should not be the existence of a chat box" | MUST NOT rely on chat as the differentiator | The differentiator is the evidence-bound autonomous loop with live preview |
| BS §20 | "The system should become broadly capable by composing Android technologies from requirements" | MUST compose from requirements | Never by maintaining a template catalog |
| BS §20 | "Its differentiator should be the combination of:" | MUST hold the enumerated differentiators | The differentiator is the combination listed in §20, not any single item |
| BS §22.1 | "should support a Parallel Swarm Orchestrator" | MUST support parallel orchestration | Subject to §26.3 concurrency limits and §23.6 isolation requirements |
| BS §22.2 | "should support continuous background execution for large-scale development tasks" | MUST support continuous execution | Per §77 background continuity |
| BS §22.2 | "Runtime adaptation ... responds only to CPU, memory, disk, process, emulator, concurrency, provider-capacity, and liveness signals" | MUST adapt to physical and provider-capacity signals only; MUST NOT throttle, degrade, pause, or terminate on AI usage | Only explicit hard safety limits terminate. Per CLAUSE.RESOURCE.NO_AI_USAGE_AUTHORITY |
| BS §24 | "The capabilities above should be introduced in the following order" | MUST follow the §24 order | Ordering is a dependency constraint, not a preference |
| BS §24 | "Nirman should not begin with unrestricted multi-agent parallelism" | MUST NOT start parallel | Single-worker reliability is a precondition |
| BS §24 | "It should first prove that one worker can reliably inspect, plan, edit, test, and recover" | MUST prove single-worker reliability first | Demonstrated by fixture evidence, not by assertion |
| BS §24 | "Parallel workers should be added only after checkpoints, permissions, event logs, and reconciliation are dependable" | MUST gate parallelism on all four | Each proven by its own fixture family |
| BS §25 | "The task should be considered complete only when the requested acceptance criteria are satisfied" | MUST gate completion on acceptance criteria | Or an explicit truthful stop classification per §27.10 |
| BS §25 | "Nirman should optimize for verified progress, not maximum autonomous activity" | MUST optimise for verified progress | Activity without evidence is not progress and MUST NOT be reported as such |
| BS §27.1 | "Goal Mode should support a user instruction such as “continue until the application builds, the required tests pass, the preview has no runtime errors, and all acceptance criteria are satisfied.”" | MUST support goal-until-done instructions | Across multiple agent turns and worker handoffs |
| BS §27.1 | "The mode should continue working across multiple agent turns and worker handoffs" | MUST continue across turns | A turn boundary is never a stop condition |
| BS §27.1 | "Physical resource signals trigger adaptation rather than termination, and AI usage is telemetry only" | MUST adapt to physical pressure, MUST NOT terminate on usage | Only an explicit user-declared policy stop condition, safety stops, provider policy, or OS protection may end a goal |
| BS §27.2 | "The user should be able to start a background task, continue editing another project or task, inspect progress without taking focus, pause or cancel it, approve a pending action, and open the task’s isolated workspace" | MUST support all three concurrently | Inspection never suspends the task |
| BS §27.2 | "the application should use an in-app notification and an optional operating-system notification" | MUST notify in-app; MAY notify at OS level | OS notification requires user enablement; in-app is unconditional |
| BS §27.2 | "The task should also appear in a tray badge, durable task queue, and startup summary after reboot" | MUST appear in all three | Durable across reboot per §77 |
| BS §27.4 | "Hook failures should pause the affected action when the hook is marked blocking" | MUST pause on blocking-hook failure | Non-blocking hook failures are recorded as warnings and do not pause |
| BS §27.5 | "Supported trigger types should include a fixed interval, a local calendar schedule, project-file change, failed validation, new checkpoint, and user-defined manual trigger" | MUST support all six trigger types | External event triggers are governed separately by §60 |
| BS §27.5 | "Scheduled tasks should initially be limited to safe local activities" | MUST limit to safe local activities | Running tests, checking dependencies, refreshing diagnostics. No mutation, no network publish |
| BS §27.6 | "File-level checkpoints should be created before targeted patches or manual edits" | MUST checkpoint before file-level change | Before the edit, never after |
| BS §27.6 | "Task-level checkpoints should be created before multi-file autonomous work, worker integration, packaging, or release preparation" | MUST checkpoint before all four | A task-level checkpoint is a precondition of each |
| BS §27.7 | "Nirman should be able to return to the last known-good file-level or task-level checkpoint" | MUST support backtracking | Backtracking is distinct from retry and MUST be available whenever a checkpoint exists |
| BS §27.7 | "A recovery cycle should follow this pattern" | MUST follow the §27.7 cycle | The stage sequence is binding |
| BS §27.7 | "The recovery record should explain what changed between attempts" | MUST record the delta | An attempt with no recorded change is a repeat, not a new strategy |
| BS §27.7 | "A task should continue through additional strategies and adaptive resource management" | MUST continue while safe strategies remain | Per §26.3, three distinct strategies, not three identical retries |
| BS §27.7 | "It should stop only on one of the five goal-level terminal conditions of §27.10" | MUST stop only on those five conditions | The set is closed and owned by §27.10; a missing requirement, decision, environment, or provider is a requirement-level decision, not a stop. Each stop is classified per §27.10 |
| BS §27.8 | "The context planner should select a mode based on provider capability, project size, task type, provider context capacity, privacy policy, and user preference" | MUST consider all six | User preference and privacy policy are overriding, not advisory |
| BS §27.10 | "Nirman should continue working until the goal is complete or until a defined stop condition is reached" | MUST continue to goal or defined stop | No implicit stop exists |
| BS §27.10 | "Token, request, cost, and elapsed-time telemetry never ends, pauses, throttles, or degrades a goal" | MUST treat usage as telemetry; MUST NOT auto-end, pause, throttle, or degrade on it | Consistent with §22.2 and CLAUSE.RESOURCE.NO_AI_USAGE_AUTHORITY; physical pressure adapts per §72 |
| BS §27.10 | "It should present a completion classification" | MUST classify every ending | Never claim "worked until complete" when a limit or error caused the stop |
| BS §27.11 | "The tree should show the parent goal, phases, sub-tasks, worker handoffs, commands, previews, tests, builds, security checks, visual checks, repair attempts, approvals, and checkpoint operations" | MUST show all thirteen node types | Each expandable to its evidence record |
| BS §27.11 | "the default autonomous validation loop should be" the §27.11 sequence | MUST follow the default loop | Deviation requires a recorded reason on the task |
| BS §27.11 | "Nirman should not ask for approval for every small, reversible operation inside an approved workspace" | MUST NOT over-prompt | Reversible in-workspace operations proceed under the active profile |
| BS §27.11 | "It should request a decision only at defined policy boundaries" | MUST request only at policy boundaries | Protected-file access, risky dependency, external directory, destructive command, network publish, signing |
| BS §27.11 | "Physical process, memory, disk, and concurrency pressure causes adaptation, throttling, or checkpointing per §72; token, cost, request, and elapsed-time telemetry is informational and causes no execution change" | MUST adapt to physical pressure; MUST NOT act on usage telemetry | Not a fixed completion lock; usage telemetry has no execution-authority semantics |
| BS §27.11 | "The user should be able to reopen each evidence item from the result" | MUST make evidence reopenable | Every claim in a result links to its durable evidence record |
| BS §28.2 | "The runtime should continue automatically whenever a safe new strategy is available" | MUST continue while safe strategies remain | Repeating the same command, patch, prompt, or model route is not a new attempt |
| BS §28.3 | "Episode records should summarize the goal class, project profile, provider profile, plan, worker roles, actions, failures, recovery strategies, validation results, resource telemetry, user corrections, and final classification" | MUST record all twelve | For every completed, failed, recovered, cancelled, or escalated task |
| BS §28.3 | "The runtime should measure goal completion, evidence completeness, regression rate, recovery success, strategy diversity, repair efficiency, tool reliability, provider reliability, self-update safety, attention reliability (§53.11), and human intervention rate" | MUST measure all eleven | Visible for diagnosis |
| BS §28.3 | "These metrics should be visible for diagnosis and should not be optimized at the expense of correctness or safety" | MUST NOT optimise metrics over correctness | A metric improvement that weakens a gate is a regression |
| BS §28.4 | "Nirman must distinguish runtime improvement proposals from reusable skill learning." | MUST distinguish improvement proposals from skill learning; candidates preserve evidence lineage, generalized triggers, tools/capabilities, worker-role compatibility, validation, and limitations; successful tasks do not self-activate skills | §28.4–§28.6 pipeline; EpisodeRecord lineage |
| BS §28.6 | "Promotion should support observe-only, candidate-only, canary, trusted auto-promotion, and manual-promotion modes" | MUST support all five modes | Manual promotion is the default |
| BS §28.7 | "Nirman should maintain separate task memory, project memory, and runtime-improvement memory" | MUST keep the three separate | Memory is generated from durable records, never from raw chain-of-thought |
| BS §28.9 | "The runtime should continue automatically through these capabilities whenever a safe next action exists" | MUST continue automatically | Unless explicitly classified unnecessary, unavailable, or blocked with evidence |
| BS §42.1 | "A feature without an explicit optional marking is mandatory" | MUST treat unmarked as mandatory and mandatory-plus-observable as critical | Downgrade from critical requires explicit recorded rationale; model output MUST NOT silently downgrade or omit |
| BS §47.8 | "Nirman SHOULD measure worker and strategy quality using success rate, regression rate, time-to-evidence, false-positive review rate, repair reuse rate, handoff completeness, affected-test precision, and rollback frequency" | MUST measure all eight | success rate, regression rate, time-to-evidence, false-positive review rate, repair reuse rate, handoff completeness, affected-test precision, rollback frequency; metrics gate validated-pattern promotion per §47.8 |
| BS §48 | "One instruction plus optional screenshots should produce a complete, validated Android application" | MUST achieve this from one instruction | Through a durable, recoverable, inspectable, evidence-bound loop. This is the product promise |
| BS §50.5 | "Unaffected source code and assets should remain unchanged where impact analysis proves they are independent" | MUST NOT touch independent files | Independence must be proven by impact analysis, not assumed |
| BS §50.6 | "The reasoning stream should show safe events" | MUST show only safe structured events | Never raw private chain-of-thought, per §49 |
| BS §51.3 | "Nirman should feel like one application even when the supervisor is a separate executable" | MUST present as one application | Installed together, versioned together, started and reconnected automatically |
| BS §68.3 | "Competing strategies are comparable and should be tried per §65" | MUST route to §65 speculative branching | When the deliberation runtime returns BRANCH |
| BS §69.7 | "Nirman SHOULD expose meaningful validated stages rather than streaming every token" | MUST expose validated stages only | Never stream unverified file predictions or raw token output as progress |
| TA §7.1 | "A scheduler tick should be deterministic and idempotent" | MUST be deterministic and idempotent | Two ticks over identical persisted state produce an identical launch set; a contract already in `Running` or `Launching` is never launched a second time; determinism is proven by replaying a recorded tick input and comparing the emitted launch set byte-for-byte |
| TA §7.2 | "The scheduler MUST combine fair-share eligibility, project/task priority, dependency readiness, physical resource availability, validation urgency, historical ResourceProfile evidence, and starvation age into one deterministic scheduling decision" | MUST combine all seven factors into one deterministic decision | Historical ResourceProfile evidence is advisory routing data, never authority |
| TA §7.2 | "The scheduler SHOULD maintain a rolling operational measurement of queue wait, dispatch latency, worker-start latency, resource-pressure state, starvation age, recovery-caused churn, and validation reservation contention" | MUST maintain rolling operational measurements | Measurements remain subordinate to Scheduler, LifecycleAuthority, and ResourceIntegrityAuthority |
| TA §7.2 | "The scheduler MUST reduce concurrency before violating resource-integrity limits and MUST preserve recovery/validation capacity where required" | MUST reduce concurrency before violating limits; MUST preserve recovery/validation capacity | Under the BS §26.6 constrained condition, new write-capable worker admission stops while validation and recovery tasks continue to be admitted |
| TA §7.2 | "Initial defaults should be configurable and conservative" | MUST be configurable; the tabled values are the defaults | The eight values in the TA §7.2 table (write-capable workers per task 3, read-only workers per task 5, global active workers 8, heartbeat 10 s, stale threshold 60 s, no fixed completion lock, Android-profile-based disk quota, 3 repair strategy changes) are the shipped defaults and each is settable; no other value is assumed anywhere in the runtime |
| TA §7.3 | "An approval request should be durable" | MUST be durable | The request survives application close, process crash, and reboot; it is re-presented on next launch; an approval request is never lost by any path other than the user deciding it or the owning task being cancelled |
| TA §7.3 | "If the application is closed, the request should appear when Nirman reopens" | MUST re-present on reopen | The pending-approval queue is rendered before the user can start new work, and the startup summary names the count of pending decisions |
| TA §7.4 | "Scheduled tasks should be implemented only after reliable background execution exists" | MUST NOT ship before background execution is proven | Scheduled tasks are gated behind the background-execution acceptance evidence; until that evidence exists the feature is absent from the UI rather than present and disabled |
| TA §7.4 | "A schedule record should contain a local cron-like expression or interval, project ID, task prompt, allowed mode, resource requirements, notification policy, and whether approval is required" | MUST contain every field its quoted source names | A schedule record missing any of those fields is rejected at creation; there is no default that fills a missing field silently. The full field set is the thirteen fields of the TA §16.4 row, and the union of both lists applies |
| TA §7.4 | "Scheduled tasks should never automatically publish, push, spend money, or use personal credentials" | MUST NOT publish, push, spend, or use personal credentials | A scheduled task's policy context denies the four categories unconditionally; the deny is unoverridable by mode, profile, or stored approval, consistent with the BS §23 rule that an explicit deny cannot be widened |
| TA §7.5 | "The stable supervisor should register a per-user startup entry for projects with active tasks" | MUST register the entry when at least one task is active; MUST remove it when none remain | The entry is per-user, never machine-wide; its presence is derived from live task state rather than a one-time install action |
| TA §7.5 | "the runtime should request an operating-system execution power policy where supported" | MUST request it during active Goal Mode work where the OS supports it; the user MAY disable it (default enabled) | The request is made only while a build, test, emulator, or provider operation is active and released when the last one ends; the setting is visible in the UI; where the OS does not support it the runtime records `unsupported` rather than claiming it was applied |
| TA §7.5 | "the control plane should record the pending decision and show it on the next connection" | MUST record and re-present | A suppressed notification never results in a silently parked task; the pending decision is visible in the in-app queue regardless of notification state |
| TA §7.5 | "The Autonomous-build policy should resolve routine approval states by policy" | MUST pre-resolve routine approvals by policy; MUST NOT waive hard-gated decisions | Routine reviewable actions are decided by the standing policy; the BS §23 per-action confirmations for publish, sign, and upload remain and are not waived by any setting |
| TA §9.1 | "Nirman should implement the five sandbox profiles of build spec §26.5" | MUST implement exactly the five tabled profiles | Trusted local, Restricted process, High-risk restricted process, Disposable/Isolated, and Review-only exist and are selectable; a sixth profile is a change to BS §26.5 rather than a runtime addition |
| TA §9.1 | "The interface should explain when a requested operation requires a stronger profile" | MUST state the required profile and the reason | The message names the current profile, the required profile, and the specific capability that is missing; a bare refusal without the three is a defect |
| TA §9.2 | "The Windows runtime should use process-tree management and resource accounting through Windows Job Objects where available" | MUST use Job Objects, unconditionally | Every spawned process tree is assigned to a Job Object before it is resumed (technical architecture §3.4). "Where available" is vacuous: the host is always Windows x64 (§79.1) and Job Objects exist on every supported Windows; a spawn that cannot be assigned to the job does not start and is recorded as a process-containment failure, never as a degraded-but-running state |
| TA §9.2 | "It should use restricted process tokens, controlled environment variables, explicit working directories, and deny-by-default access to protected paths" | MUST apply all four | A process spawned without a restricted token, a filtered environment, an explicit working directory, and protected-path denial does not start; inherited ambient environment is prohibited |
| TA §9.2 | "It should expose capabilities such as filesystem isolation, network restriction, process limits, memory limits, CPU limits, and disposable cleanup, then report which capabilities are active" | MUST expose all six and report each as active or inactive | The capability report is per-profile and per-launch; an unreported capability is treated as inactive; the UI never implies an isolation that the report does not confirm |
| TA §9.3 | "Network access should be categorized as provider traffic, package-manager traffic, Android runtime traffic, Nirman-managed local Android emulator traffic, or external-tool traffic" | MUST classify every request into exactly one of the five | An unclassifiable request is denied, not defaulted; classification happens before the request leaves the process |
| TA §9.3 | "Each category should have an independent policy" | MUST have five independently settable policies | Changing one category's policy has no effect on the other four |
| TA §9.3 | "The default autonomous build profile should allow provider requests and approved Android dependency sources only" | MUST allow only those two by default | All other categories are denied in that profile until explicitly enabled; the allowlist of dependency sources is explicit rather than inferred from the project's own configuration |
| TA §9.3 | "Nirman-managed local Android emulator traffic and Android project network access should be explicitly visible" | MUST be visible in the UI | Both categories appear in the network activity view with their current policy state; neither is hidden as an implementation detail |
| TA §9.3 | "External network access should be disabled in high-risk review profiles" | MUST be denied in the high-risk restricted profile | The deny is unoverridable while that profile is active; raising the need for external access requires switching profile, which is itself a policy-boundary decision |
| TA §9.4 | "Nirman should record its source, version, lockfile change, requested scripts, and scan status" | MUST record all five before execution | An unfamiliar dependency or install script with any of the five unrecorded is not executed; "unfamiliar" means absent from the project's prior lockfile state |
| TA §9.4 | "Unverified packages should be restricted to a disposable or explicitly approved environment" | MUST run only in the Disposable/Isolated profile or an environment the user explicitly approved | A package with scan status other than verified never executes in the trusted local or restricted process profiles |
| TA §23.1 | "The control plane should represent each autonomous task as a durable directed graph rather than a flat progress string" | MUST represent every autonomous task as a durable directed graph | The graph survives restart; every one of the ten named element kinds (root goal, requirement nodes, implementation phases, worker tasks, dependency edges, validation nodes, checkpoints, approvals, recovery attempts, final evidence) is representable through `TaskPhase`, `TaskNode.kind`, and `dependencies` of BS §80.5.4; no task status is derived from a string that is not backed by graph state |
| TA §23.2 | "The UI-facing execution tree should be derived from the task graph and event ledger" | MUST be derived; MUST NOT be a second source of truth | The tree holds no state absent from the graph and ledger; discarding and rebuilding the tree from them produces an identical view |
| TA §23.2 | "It should support expandable nodes for" the tabled tree | MUST support the node kinds shown in the TA §23.2 tree | Goal, requirement extraction, planning, implementation workstream with worker handoff / file changes / commands, validation workstream with preview / tests / build / security checks / visual or device QA, recovery and backtracking, and reconciliation and final evidence are each expandable |
| TA §23.2 | "Each displayed node should reference a durable node ID, parent ID, owner, workspace, start and end timestamps, current action, heartbeat, resource snapshot, evidence IDs, warnings, and failure fingerprint" | MUST carry all twelve references | A node missing any of the twelve is not rendered as a normal node; end timestamp is null only while the node is running, and heartbeat staleness is shown rather than hidden |
| TA §23.2 | "The UI should load children lazily so large tasks remain responsive" | MUST load children lazily | Children are fetched on expansion, not on tree load; the initial render cost does not grow with total node count |
| TA §23.3 | "An evidence record should contain" the tabled fields | MUST contain all twenty-eight `EvidenceRecord` fields | The twelve observation fields (`evidenceId` … `reproducibilityStatus`) plus the sixteen §5.7.4 identity and dependency fields (`sourceEventId` … `invalidationReason`); a record missing any field is rejected at capture rather than stored partially |
| TA §23.3 | "Evidence types should include command results, test reports, build artifacts, screenshots, device results, security scans, dependency scans, review findings, user approvals, and environment diagnostics" | MUST support all ten types | The ten are the closed set for v1; an eleventh type is a change to this section |
| TA §23.4 | "The control plane should publish task and worker telemetry as structured events" | MUST publish as structured events | Telemetry is never emitted as unstructured log text; every sample is a typed event on the durable stream |
| TA §23.4 | "Telemetry should include elapsed time, model turns, provider requests, retries, token estimates or reported usage, estimated cost where available, CPU, memory, disk, process count, active workers, heartbeats, current action, last validated checkpoint, blocker, and next action" | MUST include all sixteen fields | Cost is populated where the provider reports it and marked unavailable otherwise, never estimated silently as if reported; blocker and next action are null only when the task is genuinely unblocked and finished |
| TA §23.4 | "It should be retained at a configurable sampling interval and summarized for long tasks" | MUST be sampled at a configurable interval; MUST summarize beyond the retention window | Summarization preserves the minimum, maximum, and final value of each numeric field; raw samples may be discarded but the summary may never claim a value that no sample supported |
| TA §23.5 | "The validation coordinator should execute the applicable stages in a dependency-aware sequence" | MUST execute applicable stages in the TA §23.5 order | Preview or launch → focused checks and tests → build or package → security, dependency, and reliability checks → device, accessibility, and visual QA → failure classification → repair or checkpoint backtracking → affected tests and regression tests → goal evaluation; a stage never runs before a stage it depends on, and a skipped stage records its reason per the BS §23 rule |
| TA §23.5 | "The project profile should declare required, optional, and unavailable stages" | MUST declare every stage as exactly one of the three | An undeclared stage is treated as required; an unavailable required stage blocks completion and is never reported as passed |
| TA §23.5 | "It should run the smallest affected test set first, reuse valid cached results, shard independent regression suites, and periodically run the complete regression suite" | MUST do all four | Affected-set-first ordering is observable in the execution record; a cached result is reused only when source revision, environment fingerprint, dependency lock, test configuration, and relevant inputs all match; a full regression run occurs at least once before any completion claim |
| TA §23.6 | "The policy engine should classify actions into ordinary approved work, reviewable work, and privileged work" | MUST classify every action into exactly one of the three | An unclassifiable action resolves to `ask`, never to ordinary, consistent with the BS §23 no-matching-policy rule |
| TA §24.1 | "Nirman should not couple the agent runtime to one provider SDK" | MUST NOT reference any provider SDK type outside a protocol adapter | A grep for provider SDK identifiers outside the adapter modules returns nothing; the agent runtime compiles with any single adapter removed |
| TA §24.1 | "It should expose one internal `ModelGateway` contract" | MUST expose exactly one `ModelGateway` contract | All model traffic passes through it; a second gateway-like interface is prohibited, consistent with the BS §23 rule against two components holding one authority |
| TA §24.1 | "The first implementation should support three request surfaces" | MUST support all three at first release | Chat-completion surface, response-item surface, and generic message surface each have a passing adapter fixture set before release |
| TA §24.1 | "Nirman should never discard tool-call IDs, refusal information, reasoning metadata when available, streaming event types, finish reasons, request IDs, or provider error details" | MUST NOT discard any of the seven | Each is present in the raw-response envelope even when the normalized response has no field for it; a normalization that loses one of the seven is a defect |
| TA §24.1 | "Nirman should support both without assuming that every configured endpoint supports the same capabilities" | MUST support both surfaces; MUST determine capability per endpoint | Capability is established by probe or explicit user override per profile; no capability is inferred from provider name, base URL, or model ID |
| TA §24.2 | "The AI Settings page should store a provider profile with the following shape" | MUST store all tabled `ProviderProfile` fields | The record is the canonical BS §80.5.5 `ProviderProfile`, which TA §24.2 restates field for field (BS §11.2 is the same record); `apiKeySecretRef` and `customHeadersSecretRefs` hold keychain references only and the raw key is never in the record, matching the BS §80.2 keychain-reference-only resolution |
| TA §24.3 | "The settings interface should allow the user to create, duplicate, test, disable, and delete provider profiles" | MUST offer all five operations | Each is reachable without editing a file by hand; deleting a profile removes its keychain entry |
| TA §24.3 | "It should support custom base URLs and model IDs" | MUST accept a user-entered base URL and model ID | Neither is restricted to a built-in list; an unknown value is accepted and validated by Test rather than rejected by pattern |
| TA §24.3 | "The connection test should discover or validate the configured endpoint, verify authentication, test the selected model, detect available features, measure a basic response, and record the provider request ID" | MUST perform all six checks | A Test that cannot complete one of the six reports that check as failed rather than passing the whole; Save stays disabled unless all six succeed, per ADR-208 |
| TA §24.3 | "The page should show capability badges for" the thirteen listed capabilities | MUST show all thirteen badges in one of three states | Text, vision, file input, tool calls, structured output, streaming, cancellation, background requests, reasoning, supported reasoning effort levels, reasoning usage reporting, context capacity, and attention reliability are each shown as confirmed by probe, user-overridden, or unknown; a badge is never shown as confirmed on the basis of provider name alone |
| TA §24.4 | "The model gateway should convert all supported protocols into a canonical internal request" | MUST convert every protocol into the `ModelRequest` shape | The twenty-three `ModelRequest` fields and the seven `ReasoningSettings` fields are the sole request representation the agent runtime constructs; protocol-specific request objects exist only inside adapters |
| TA §24.4 | "The canonical response should be event-oriented" | MUST represent every response as an ordered `ModelEvent` sequence | The nine event types are the closed set; `sequence` is strictly increasing per `requestId`; a non-streaming provider still yields at minimum started, completed or failed, and usage events |
| TA §24.5 | "Chat-completion tool calls, response-item function calls, and message-oriented tool calls should normalize to" `ToolCallRequest` | MUST normalize all three into `ToolCallRequest` | The seven fields are populated for every tool call regardless of source protocol; `callId` round-trips unchanged into the `ToolCallResult` and into the next request |
| TA §24.6 | "The provider runtime should support streaming when available and should emit partial content and tool-call deltas into the durable event stream" | MUST stream when the endpoint supports it; MUST write deltas to the durable stream | Deltas are persisted, not only rendered; a UI reconnect replays them from the ledger rather than losing them |
| TA §24.6 | "the control plane should still emit request-started, request-completed, and usage events" | MUST emit all three even without streaming | A non-streaming provider produces the same ledger shape as a streaming one, differing only in the absence of delta events |
| TA §24.6 | "Cancellation should be cooperative first, then terminate the local request process" | MUST attempt cooperative cancellation before termination | Termination follows only after the cooperative attempt has been issued and the client has not stopped; a cancelled request is recorded as cancelled and not as a failure unless the task cannot continue safely |
| TA §24.6 | "Provider retries should classify authentication errors, invalid requests, rate limits, transient network failures, provider overload, context overflow, unsupported capabilities, and content-policy responses separately" | MUST classify into exactly these eight classes | Each class has its own retry decision; authentication errors, invalid requests, unsupported capabilities, and content-policy responses are not retried blindly; an unclassifiable error is surfaced rather than retried |
| TA §24.6 | "the context planner should compact or retrieve less context instead of silently dropping required instructions" | MUST compact or narrow retrieval; MUST NOT drop required instructions | System instructions, the active task contract, and the tool schemas are never removed to fit a context window; if the request still does not fit after compaction the request fails visibly |
| TA §24.7 | "Nirman should record token usage when the provider reports it" | MUST record reported usage; MUST mark unreported usage as unavailable | An estimate is never stored in a field that means reported; token usage is telemetry with no execution-authority semantics, and only an explicit user-declared policy stop condition may act on it |
| TA §24.8 | "The provider test suite should use protocol fixtures for" the fourteen listed cases | MUST include all fourteen fixtures | Simple text, multi-turn messages, multimodal input, structured JSON, tool calls and results, streaming deltas, cancellation, rate-limit and network recovery, context overflow, refusal handling, request-ID and usage capture, capability mismatch, positional literal recall across fill buckets, and post-compaction constraint retention; an adapter is not production-ready until it passes those relevant to its declared capabilities |
| TA §25.2 | "Nirman should use a stable launcher/controller process and a replaceable application process" | MUST use the two-process model | The controller owns the update lock and active-version pointer; the application process is the only replaceable half; the nine-stage update protocol (download, verify, stage, compatibility-check, quiesce, switch, restart, health-check, rollback) is followed in order |
| TA §25.2 | "The controller should not be replaced during an ordinary self-update" | MUST NOT replace the controller in an ordinary self-update | A controller change is a distinct, explicitly-flagged update path that invalidates dependent evidence unless independence is proven |
| TA §25.3 | "A self-development task should include" the `SelfDevContract` fields | MUST include all thirteen fields | A self-development task missing any of the thirteen does not start; the task begins with a source checkpoint and an isolated worktree in every case |
| TA §25.3 | "Changes to the updater/controller, security policy, database migrations, provider runtime, or permission engine should automatically require a higher review level and a broader test plan" | MUST escalate automatically for all five areas | Escalation is triggered by the changed-path set, not by the agent's own judgement of risk; the escalated task cannot self-approve |
| TA §25.5 | "A candidate build should be validated in layers" | MUST run all ten validation layers | Static checks, unit and integration tests, recovery and migration tests, provider fixtures, sandbox and permission regressions, clean candidate launch, health checks, smoke task, end-to-end fixture replay, and compatibility verification; the machine-readable report distinguishes passed, failed, skipped, unavailable, and unverified, and compiling is never sufficient for promotion |
| TA §25.6 | "The controller should keep at least the current version and the previous known-good version" | MUST retain both at all times | Deleting the previous known-good version before the new version passes health checks is prohibited; retention is verified before promotion begins |
| TA §25.6 | "Promotion should write a new version directory, validate its manifest and checksums, acquire an update lock, switch the active-version pointer atomically, start the candidate, and wait for health checks" | MUST perform all six steps in order | The pointer switch is atomic; an interruption at any step leaves the previous version runnable |
| TA §25.6 | "the controller should switch back to the previous version and restore the last validated task state" | MUST roll back automatically on any of the six named conditions | Failure to start, IPC loss, database open failure, health-check failure, repeated crashes, or task recovery failure each trigger rollback; the rollback result is written as an evidence-backed task event |
| TA §25.7 | "Production self-updates should use a controlled candidate restart rather than mutating loaded binaries in place" | MUST NOT mutate loaded binaries in production | Hot-reload of UI assets or worker modules is permitted only in a development build running a disposable process |
| TA §25.7 | "The user interface should show the candidate version, current version, validation progress, promotion status, and rollback status" | MUST show all five | Each is visible without opening a log file |
| TA §25.7 | "A successful promotion should reopen the previous task tree and continue from its last validated checkpoint" | MUST reopen and resume | The resumed task continues from the last validated checkpoint, not from the beginning; if the checkpoint cannot be restored the task is reported blocked rather than silently restarted |
| TA §25.8 | "The self-development test suite should deliberately exercise" the eleven listed failure modes | MUST exercise all eleven | Malformed builds, failed migrations, missing provider adapters, broken IPC, corrupted manifests, failed health checks, repeated crashes, interrupted promotions, locked files, disk exhaustion, and rollback during an active task; every case must end with the previous version runnable and task state recoverable |
| TA §1 | "Nirman should be implemented as a local control system for autonomous software development" | MUST be a local control system with the desktop UI as one client | The background control plane owns task execution; closing the UI never ends a task; state persists across application closure, process failure, and OS restart |
| TA §1 | "The architecture should prefer small, typed interfaces over implicit communication" | MUST use typed interfaces; MUST NOT communicate through shared mutable state or untyped payloads | A model may propose an action; only the policy engine authorizes it and only the tool gateway executes it, per the BS §23 separation rule |
| TA §2 | "The control plane should communicate with the user interface through a local authenticated IPC channel" | MUST use authenticated named pipes in production | Loopback HTTP/WebSocket is permitted for development only, requires a per-installation secret or OS-authenticated channel, and is never the production `SupervisorConnection`; the UI cannot impersonate another project or bypass policy by editing client-side state |
| TA §3.1 | "The desktop interface should be built with C#/.NET + WinUI 3" | MUST be C#/.NET + WinUI 3 | This is the fixed shell technology, not a preference; a different UI framework is a change to this section |
| TA §3.1 | "it should not directly execute arbitrary shell commands or mutate project files" | MUST NOT execute commands or mutate files from the UI process | Every filesystem, process, provider, and build operation is issued to the control plane; a direct call from the shell is a defect |
| TA §3.2 | "The control plane should start on user login whenever an active Goal Mode task exists" | MUST start at login when an active Goal Mode task exists, unless the user opted out for that project | Opt-out is per project and explicit; when no task is active, login start is user-configurable |
| TA §3.2 | "A lightweight per-user startup entry should launch the stable supervisor/control-plane process without running a system service by default" | MUST use a per-user startup entry; MUST NOT install a system service by default | No machine-wide service, no elevated install step, for the default configuration |
| TA §4.1 | "Nirman should use SQLite for structured metadata and ordinary files for large logs, screenshots, diffs, and build artifacts" | MUST split storage this way | Large binary and log content is never stored as SQLite blobs; the database holds the reference and the file holds the bytes |
| TA §4.2 | "Every event should have a monotonically increasing sequence number per task" | MUST assign a strictly increasing per-task sequence number | A reconnecting UI requests only events after its last sequence number; gaps and reuse are both defects; transactions cover task-state transitions, worker claims, sequence numbers, approvals, and checkpoint creation |
| TA §4.3 | "On control-plane startup, Nirman should run a recovery scan" | MUST run the nine-step recovery scan at every control-plane start | Open database → validate schema and integrity → find RUNNING or WAITING tasks → check worker process and workspace liveness → mark missing workers interrupted → verify last checkpoint and event sequence → determine an eligible recovery strategy → apply it automatically → expose the strategy or escalate at a hard gate; the scan runs before any new work is admitted |
| TA §4.3 | "A task should never resume from an unverified partial filesystem state" | MUST NOT resume from unverified partial state | The task either continues from a validated checkpoint or a recovery branch is created holding the partial state for inspection; there is no third path |
| TA §5.1 | "Every transition should include a reason, actor, timestamp, task revision, and event ID" | MUST include all five | A transition missing any of the five is rejected by the transition function, alongside structurally invalid transitions such as cancelled → completed without a new retry decision |
| TA §5.2 | "Workers should emit heartbeats while active" | MUST emit heartbeats on the TA §7.2 interval while active | Absence of a heartbeat past the stale threshold marks the worker stale; heartbeats are persisted independently of model output so a slow provider response is never mistaken for a dead worker |
| TA §5.2 | "The scheduler should distinguish a model request that is still processing from a dead worker process" | MUST check both process liveness and heartbeat freshness before declaring a worker dead | A live process with a fresh heartbeat and a pending provider request is `Working`, never `Stale`; both signals are required and neither alone is sufficient |
| TA §6.1 | "The orchestrator should assign each worker a task contract containing" the tabled fields | MUST assign all fifteen `TaskContract` fields | `contractId`, `parentTaskId`, `workerRole`, `objective`, `acceptanceCriteria`, `allowedPaths`, `forbiddenPaths`, `allowedTools`, `deniedTools`, `modelProfile`, `resourceRequirements`, `inputReferences`, `dependencyContracts`, `expectedOutputSchema`, `deadline`; a worker started without a complete contract is a defect, and the orchestrator never parses free-form commentary to determine success |
| TA §6.2 | "Messages should be stored in the database before being delivered" | MUST persist before delivery | Delivery is retryable from persisted state; a message that was delivered but not persisted is a defect; history survives restart |
| TA §6.3 | "Claims should be atomic" | MUST be atomic | Two workers can never hold the same task; the claim is a single transaction against task state |
| TA §6.3 | "A worker that crashes after claiming a task should not permanently block the task; the scheduler should return it to the queue after the stale threshold and record the previous owner" | MUST requeue after the 60 s stale threshold and MUST record the previous owner | The requeued task carries the prior attempt's owner and interruption record; a crashed claim never becomes permanent |
| TA §6.4 | "A handoff should contain a concise summary, files inspected, files changed, commands run, tests completed, evidence references, unresolved issues, assumptions, confidence, and recommended next action" | MUST contain all ten fields | A handoff missing any field is rejected, matching the BS §23 seven-field handoff rule at the coordination layer; raw logs stay in the task directory and are referenced rather than inlined |
| TA §6.5 | "The orchestrator should select swarm size from" the seven listed inputs | MUST derive swarm size from all seven | Task complexity, dependency coupling, changed-file boundaries, target platforms, interface agreements, expected validation cost, and available resources; swarm size is never a fixed constant or a model's free choice |
| TA §6.5 | "It should prefer one worker for tightly coupled work, parallel read-only workers for exploration and review, and isolated write-capable workers only when file and interface boundaries are explicit" | MUST follow the three preferences | Concurrent write-capable workers are admitted only when their `allowedPaths` sets are disjoint and the interface between them is stated in the contracts; otherwise the work runs single-worker |
| TA §8.3 | "The reconciliation worker should" perform the eight listed steps | MUST perform all eight steps in order | Compare parent revision to integration revision → build changed-file and changed-symbol graph → apply non-overlapping changes deterministically → identify overlapping files, dependency changes, route conflicts, schema conflicts, and incompatible assumptions → request a reviewer patch → apply in the integration workspace → run formatting, linting, type checks, tests, and builds → create the integration checkpoint only after required gates pass; on failure the integration workspace is preserved and the main workspace is untouched |
| TA §10.2 | "The Emulator Driver Worker (§6.5; ADR-227) should install the build, launch activities, execute synthetic interactions, capture screenshots, record Logcat and crash output, verify permissions and orientation, and return a structured visual report" | MUST perform all seven and return a structured report | A missing step is reported as not performed rather than omitted from the report; the report is structured data, never prose, and per BS §56 a visual report alone never establishes behavioral correctness |
| TA §10.3 | "The Android emulator manager should provide a normalized interface" | MUST expose the tabled `Device` shape for every managed emulator | `id`, `name`, `kind`, `platformVersion`, `architecture`, `connectionState`, `availableStorage`, `hotReloadState`, `logStream`, `installState`; the same shape is returned regardless of emulator backend |
| TA §10.3 | "the interface should not assume that limitation" (one active device) | MUST NOT encode a single-device assumption | `Device` is addressed by `id` throughout; no code path assumes a singleton; the first release may run one active device as a runtime limit, not an interface limit |
| TA §10.3 | "Device logs, installation results, reload failures, and build artifacts should be attached to the task record" | MUST attach all four to the task record | Each is attached as an evidence record with the TA §23.3 fields; an emulator session that produced no attached artifacts is treated as having produced no evidence |
| TA §10.4 | "The input manager should accept screenshots, image sets, annotated references, and optional user assets as first-class project inputs" | MUST accept all four kinds | Each is stored as a durable `VisualReference` with the fourteen tabled fields; a reference image is input data interpreted through the task contract and is never treated as executable instruction |
| TA §10.5 | "The user may inspect the technology plan, but should not be required to choose the stack before describing the desired application" | MUST NOT require a stack choice before the description; MUST expose the resolved plan for inspection | The first user action is a natural-language description; stack selection is resolved by the framework resolver and presented, not demanded up front |
| TA §10.5 | "It should first create a buildable Android shell, then implement the visual and behavioral contract, then integrate data and device capabilities, and finally harden the project" | MUST synthesize in these four stages | Each stage produces a checkpoint and evidence; a later stage never begins before the prior stage's checkpoint exists; hardening covers tests, visual comparison, packaging, signing-boundary checks, and recovery |
| TA §10.6 | "Test data should be synthetic by default" | MUST default to synthetic test data | Real user data enters an emulator only on explicit per-instance user action; personal credentials, host-side secrets, and unapproved emulator data are never reused |
| TA §11.1 | "Each project should declare required tool versions or compatible ranges" | MUST declare a version or range per required tool | An undeclared tool version is a resolution failure, not an implicit "use whatever is on PATH" |
| TA §11.1 | "The runtime should resolve those requirements through local version managers, portable installations, or configured executable paths, then isolate each project" | MUST resolve from those three sources and MUST isolate | Isolation uses environment filtering, cache separation, process scopes, and toolchain bindings; two projects needing different Java, Gradle, Android SDK, NDK, or Rust toolchain versions run without changing global state |
| TA §11.1 | "A project environment record should include" the tabled fields | MUST include all eleven fields | `projectId`, `operatingSystem`, `executablePaths`, `detectedVersions`, `requestedVersions`, `resolutionSource`, `compatibilityStatus`, `reproducibilityStatus`, `maxPathLength`, `longPathPolicyEnabled`, `lastVerifiedAt` |
| TA §11.2 | "Diagnostics should distinguish missing, incompatible, inaccessible, unverified, and healthy tools" | MUST classify every tool into exactly one of the five | A failed build names the missing executable or incompatible version and states the next action; "build failed" without the classification is a defect |
| TA §11.3 | "The runtime should expose Android-focused interfaces for" the twelve listed concerns | MUST expose all twelve | Process execution, filesystem policy, environment discovery, Java/Kotlin compilation, Gradle execution, native module builds, emulator management, Logcat, quotas, screenshots, signing-boundary checks, and APK artifacts; the Windows host supplies the process and sandbox implementation while the generated-project contract stays Android-specific and technology-neutral |
| TA §11.4 | "The runtime should expose a `TerminalSession` abstraction instead of treating every command as a one-shot shell call" | MUST use `TerminalSession` for all command execution | The fifteen tabled fields are populated per session; state that depends on working directory, environment variables, virtual-environment activation, package-manager state, or a running dev server is preserved across commands; session environment changes are explicit and recorded, never inferred from shell output |
| TA §11.4 | "It should answer only declared safe prompts using a task policy; otherwise it should terminate safely, capture the prompt, and classify the task as requiring a decision" | MUST answer only prompts the task policy declares safe; MUST otherwise terminate safely and request a decision | An undeclared prompt is never answered by inference or by the model; dev servers and emulators are registered as long-running processes and are never classified as hung commands |
| TA §12.1 | "The control plane should emit events such as `task_started`, `plan_created`, `worker_started`, `tool_requested`, `approval_requested`, `tool_started`, `tool_completed`, `checkpoint_created`, `validation_completed`, `recovery_started`, `worker_failed`, and `task_completed`" | MUST emit at least the twelve named event types | `task_started`, `plan_created`, `worker_started`, `tool_requested`, `approval_requested`, `tool_started`, `tool_completed`, `checkpoint_created`, `validation_completed`, `recovery_started`, `worker_failed`, `task_completed`; "such as" is not an invitation to omit any of the twelve, and additional types are permitted |
| TA §12.2 | "Nirman should expose health checks for" the nine listed subsystems | MUST expose all nine health checks | Control plane, database, provider connection, worker registry, process manager, workspace storage, toolchain, preview manager, notification service; each reports healthy, degraded, or failed, never a bare boolean |
| TA §12.3 | "The engineering test suite should include" the ten listed test kinds | MUST include all ten | Database recovery, event replay, duplicate-message, worker heartbeat, quota, path-boundary, process-tree cancellation, reconciliation conflict, preview rollback, and toolchain isolation tests; an absent kind blocks the architecture completion criteria of TA §15 |
| TA §15 | "A system that can generate code but cannot reconstruct what happened after a crash should not be considered autonomous-ready" | MUST NOT declare autonomous-readiness without proven crash reconstruction | Readiness requires the TA §12.3 database-recovery and event-replay tests passing; code generation capability alone never satisfies the criterion |
| TA §16.1 | "Goal Mode should be represented by a durable `GoalContract` attached to a task" | MUST attach a durable `GoalContract` with all eleven fields | `goalId`, `taskId`, `statement`, `completionConditions`, `validationPlan`, `scope`, `resourceRequirements`, `stopConditions`, `progressSummary`, `lastEvaluatedAt`, `status`; the contract survives restart |
| TA §16.1 | "Completion conditions should be evaluable by the validation engine, not only by the model" | MUST be machine-evaluable | Each condition is expressible as a successful build, a test expression returning success, a route responding without runtime errors, a screenshot meeting a visual threshold, or an artifact existing with a recorded checksum; a condition only a model can judge is rejected at goal creation |
| TA §16.2 | "The goal evaluator must record each condition result and should not rely on a final model statement" | MUST record every condition result; MUST NOT accept a model completion claim as proof | A task continues after a worker reports completion whenever objective validation is incomplete; this is the TA-layer statement of the BS §23 rule that a claim is not evidence |
| TA §16.3 | "The control plane should manage background tasks independently from the UI event loop" | MUST run background tasks independently of the UI | Task progress is unaffected by UI disconnection; the UI resubscribes with a task ID and event sequence number and receives only the missing events |
| TA §16.4 | "A schedule record should contain" the tabled fields | MUST contain all thirteen fields | `scheduleId`, `projectId`, `goalDefinition`, `triggerType`, `triggerExpression`, `enabled`, `allowedMode`, `approvalPolicy`, `resourceRequirements`, `notificationPolicy`, `lastRunId`, `nextRunAt`, `failureCount`; this is the same record the TA §7.4 field rule constrains, and the union of both lists applies |
| TA §16.4 | "The scheduler should calculate the next run transactionally, create a new task from the goal definition, and prevent duplicate runs after a control-plane restart" | MUST do all three | Next-run calculation and task creation occur in one transaction; a restart mid-schedule never produces two runs of the same occurrence; a scheduled task inherits the project permission policy and cannot upgrade its own autonomy |
| TA §17 | "The hook dispatcher should subscribe to typed control-plane events and execute configured hook handlers in a deterministic order" | MUST subscribe to typed events only; MUST execute in a deterministic, declared order | Ordering is stable across runs; a hook never observes an untyped or raw event |
| TA §17 | "Hooks should be classified as blocking or non-blocking" | MUST classify every hook as exactly one | A blocking hook's failure halts the triggering operation; a non-blocking hook's failure is recorded and the operation proceeds; an unclassified hook is treated as blocking |
| TA §18 | "The checkpoint manager should maintain file-level snapshots and task-level revisions" | MUST maintain both tiers | `FileCheckpoint` carries `checkpointId`, `taskId`, `filePaths`, `contentHashes`, `parentRevision`, `createdAt`; `TaskCheckpoint` carries `checkpointId`, `taskId`, `projectRevision`, `workerWorkspaces`, `metadataSnapshot`, `previewRevision`, `validationSnapshot`, `createdAt`; neither tier substitutes for the other |
| TA §18 | "Older intermediate checkpoints should be compacted into content-addressed snapshots or pruned only when no active branch, preview, recovery attempt, or evidence record references them" | MUST NOT prune a referenced checkpoint | Every task always retains the initial source checkpoint, the last known-good checkpoint, all checkpoints referenced by an active recovery strategy, and a configurable number of recent task checkpoints; a full restore path is verified to remain available before any deletion |
| TA §18 | "Android tasks should use profile-based quotas for native compilation, NDK/CMake, emulator and combined build workflows" | MUST apply a profile-based quota per workflow kind | The quota accounts for worktrees, dependency stores, Gradle caches, APK artifacts, emulator images, logs, screenshots, and checkpoints together, per the TA §7.2 combined-storage default |
| TA §18 | "It should prefer deduplicated content-addressed storage and cleanup of rebuildable caches before deleting checkpoints" | MUST exhaust rebuildable-cache cleanup before deleting any checkpoint | Gradle caches, dependency stores, and emulator images are reclaimed first; a checkpoint is deleted only when cache reclamation cannot satisfy the quota |
| TA §18 | "Backtracking should restore a known-good checkpoint before trying a materially different strategy" | MUST restore before switching strategy | A strategy change applied on top of a failed working tree is prohibited; the `RecoveryAttempt` record's eighteen fields capture what changed, and the planner rejects an attempt substantially identical to a previous failed one |
| TA §19 | "The context engine exposes an Adaptive Context Architecture operating across six provider-independent strategies" | MUST expose exactly the six tabled modes (`EXACT`, `SEMANTIC`, `TEMPORAL`, `STRUCTURED_MEMORY`, `LARGE_CONTEXT`, `COMPACTED`; BS §19.1) | Mode selection follows the twelve BS §19.1 dimensions; every mode works against any provider; a large-context estimate above the provider's actual capacity falls back to semantic/exact retrieval and records the capacity-driven omissions |
| TA §24.1 | "The adapters must preserve provider-specific data in a raw-response envelope while also producing a normalized internal response" together with the adapter's `supportedInputModalities`, `supportedOutputModalities`, `streamingSupported`, and the bound `ProviderProfile` capability fields | MUST report input modalities, output modalities, streaming support, and `declaredContextTokens` per adapter and profile | Mode selection derives from these reported capabilities, project size, privacy policy, task type, and user preference — never from provider name |
| TA §19 | "The context package records included paths, excluded paths, summaries, token estimates, redactions, selection scores, and the reason for selecting each mode" | MUST record all seven | An untraceable context package is a defect; when the large-context estimate exceeds the provider's context capacity the planner falls back to retrieval mode and never silently truncates critical files |
| TA §19 | "It updates changed files and affected dependency regions instead of rebuilding the entire map after every action" | MUST update incrementally | A full rebuild after every action is prohibited; correctness of the incremental path is proven by comparing an incrementally-updated map against a full rebuild on the same revision |
| TA §19 | "Large projects use sharded indexes, symbol-level summaries, dependency fingerprints, cache invalidation, and background compaction" | MUST apply all five once the repository map classifies the project as large | Below that scale the simple path is permitted; the classification point is an internal repository-map decision, so §80.3 gains no row and §80.1 rule 2 forbids inventing a default or an override range |
| TA §19 | "The map manager exposes freshness, shard size, rebuild progress, and stale-region warnings to the task runtime" | MUST expose all four | A planner reading a stale region receives the warning with the content; silently serving stale map data is a defect |
| TA §19.1 | "The skill registry should store" the tabled fields | MUST store all nineteen `SkillPackage` fields | Loading a skill adds instructions and schemas only and never grants permissions; skill tool calls pass through the policy engine as ordinary tool calls; user or shared skills are scanned for prompt injection, unsafe commands, secret access, hidden network behavior, and dependency changes before activation |
| TA §19.1 | "Skills should be testable through fixture tasks and should declare the minimum tools, worker roles, and project profiles they require" | MUST ship a fixture task and MUST declare all three minimums | A skill without a passing fixture is not activatable; declared minimums are enforced at selection, and built-in capabilities take precedence when both provide the same function |
| TA §20 | "The adapter should translate external tool calls into Nirman policy requests before execution" | MUST translate before execution | No external tool call reaches a resource without passing the policy engine; the internal Tool Gateway remains the sole authority, per BS §23 |
| TA §20 | "External tools should be capability-discovered, permission-scoped, health-checked, and auditable" | MUST satisfy all four | The `ExternalToolConnection` record's ten fields are populated; a tool requesting local file access still passes filesystem policy; a tool causing an external side effect creates an approval request unless project policy explicitly allows it |
| TA §27.1 | "No model response, UI event, or worker-local file should be treated as authoritative state without being committed through the control plane" | MUST NOT treat any of the three as authoritative before commit | The control plane is the sole owner of task state, worker leases, checkpoints, evidence, approvals, provider requests, and recovery; an uncommitted worker-local file has no standing |
| TA §27.2 | "Every Goal Mode task should run through a durable execution cycle" | MUST follow the TA §27.2 cycle | Receive goal → normalize requirements and assumptions → create acceptance conditions and validation plan → inspect project, environment, and task memory → construct task graph and reserve resources → select workers, models, tools, workspaces → execute the next highest-value ready node → capture events, outputs, checkpoints, evidence → evaluate progress and completion, branching to complete, more work, recovery, waiting policy, or safe stop; the five branch outcomes are exhaustive |
| TA §27.2 | "The loop should be driven by the task graph and validation state" | MUST be driven by graph and validation state, never by provider response count | A provider response is one step, not a terminus; the runtime continues after each response and sustains thousands of requests and handoffs without losing the original goal or acceptance criteria |
| TA §27.3 | "The scheduler should execute idempotent runtime ticks" | MUST make every tick idempotent | A tick reads the task snapshot, receives new events, reconciles heartbeats, evaluates dependencies, checks policies, selects ready work, and commits one transition; replaying a tick on unchanged state commits nothing new |
| TA §27.4 | "A worker lease should contain" the eleven listed fields | MUST contain all eleven | Worker ID, task ID, node ID, workspace, process ID, attempt ID, lease start, lease expiry, heartbeat sequence, resource snapshot, cancellation state; heartbeats persist independently of model output |
| TA §27.4 | "When a lease expires, the supervisor should inspect process liveness, preserve the worker workspace, record an interruption, and choose among resume, requeue, recovery, or escalation" | MUST perform the three steps and select one of the four outcomes | The workspace is preserved before any outcome is chosen; a worker never keeps a task permanently claimed after a crash |
| TA §27.4 | "A replacement lease's initial `ContextPackage` MUST seed from the predecessor attempt" | MUST seed all five items before actionable context | Predecessor `attemptId`, latest handoff or progress summary, failure fingerprint, rejected strategies, open `REQUIRED_VALIDATION` items; assembled by `RegroundingService` from the ledger |
| TA §28.1 | "Nirman should use a graduated recovery ladder. It should not jump immediately to a new model or ask the user for help" | MUST ascend the ten-level ladder in order | Levels 0–7 continue automatically (level 5 only if permitted); level 8 requires a decision only when a requirement, permission, or external fact is genuinely missing; level 9 preserves state and escalates; skipping levels to reach 8 or 9 is prohibited, and every attempt must state what differentiates it from the previous one |
| TA §28.2 | "The runtime should fingerprint failures using" the eight listed inputs | MUST derive the fingerprint from all eight | Normalized command, exit code, error class, stack-trace structure, changed-file set, environment state, provider response class, validation stage; the fingerprint is stable across cosmetic differences and distinct across different causes |
| TA §28.2 | "The recovery manager should maintain a failure-pattern record containing the fingerprint, affected project area, attempted strategies, successful fixes, last known-good checkpoint, and confidence" | MUST maintain all six fields | The record feeds project memory and improvement proposals only after sensitive data is removed |
| TA §28.3 | "The runtime should measure whether an attempt made verified progress" | MUST evaluate verified progress after every attempt | Progress means more passing tests, fewer runtime errors, a smaller conflict set, successful environment setup, a valid artifact, or a newly satisfied acceptance condition; an attempt consuming requests without improving evidence routes into recovery rather than repeating |
| TA §29.1 | "Every completed, failed, cancelled, recovered, or escalated task should produce an `EpisodeRecord`" | MUST produce an `EpisodeRecord` with all eighteen fields for all five terminal classes | The record holds structured summaries and evidence references; unrestricted source code and secrets are never copied into long-term memory |
| TA §29.2 | "Nirman should track quality metrics by project type, task class, provider profile, worker role, and runtime version" | MUST track the eleven tabled metrics across all five dimensions | Goal completion rate, evidence completeness, regression rate, recovery success rate, strategy diversity, repair efficiency, tool reliability, provider reliability, attention reliability, self-update safety, human intervention rate; these metrics are diagnostic and are never used to conceal a failed task or to optimize speed against correctness |
| TA §29.3 | "The evaluation engine should include" the eleven listed scenario classes | MUST include all eleven | Ordinary feature tasks, multi-file refactors, environment failures, provider failures, merge conflicts, visual regressions, database migrations, sandbox tests, long-running continuation, self-update failures, recovery scenarios; a run records exact inputs and produces comparable results |
| TA §30.1 | "An improvement proposal should include evidence frequency, affected task classes, confidence, expected benefit, possible regressions, scope, and rollback plan" | MUST include all seven | A single unusual failure is never converted into a permanent rule; the threshold is the BS §80.2 three-occurrence fingerprint rule |
| TA §30.3 | "The self-improvement manager should be able to run this loop in the background. It should not modify the active runtime merely because it found a possible improvement" | MUST run in the background; MUST NOT modify the active runtime on discovery alone | Candidate changes are versioned, reproducible, measurable, and reversible; modification happens only through the TA §25.6 promotion path |
| TA §30.4 | "A candidate should be promoted only when it satisfies all mandatory safety gates and improves or preserves the agreed quality score" | MUST satisfy every mandatory gate and MUST NOT reduce the quality score | The score weights correctness, evidence completeness, regression prevention, recovery success, security, compatibility, and stability; speed and resource use are secondary unless the user explicitly prioritizes them |
| TA §30.4 | "The manager should support scoped promotion for a provider, project profile, worker role, or task class" | MUST support scoping to all four dimensions | A candidate improving one benchmark while regressing another is rejected or confined to the task class where it is proven safe; a global forced promotion in that situation is prohibited |
| TA §30.5 | "Trusted auto-promotion should still preserve the stable controller, safety policies, rollback artifacts, and non-bypassable credential and sandbox boundaries" | MUST preserve all five under trusted auto-promotion | Auto-promotion is not a waiver; the TA §25.2 controller-not-replaced rule and the credential and sandbox boundaries hold unchanged |
| TA §30.6 | "the runtime should compare candidate behavior with the previous baseline using" the six listed signals | MUST compare on all six after every promotion | Task outcomes, error rates, recovery patterns, provider reliability, crash-free operation, user corrections; a statistically meaningful degradation or any safety regression triggers automatic rollback or scoped disablement |
| TA §31 | "Nirman should maintain three memory scopes" | MUST maintain exactly the three tabled scopes | Task memory until task retention expires; project memory for the project lifetime, user-deletable; runtime improvement memory for the runtime version lifetime, user-controlled |
| TA §31 | "Memory should be written from validated events and user-confirmed decisions, not from every model statement" | MUST write only from validated events and user-confirmed decisions | A model assertion never enters memory on its own authority; the user can inspect, correct, export, and delete memory; secrets, raw credentials, protected files, and unclassified private content are excluded |
| DP §1 | "Nirman should be built in vertical slices" | MUST build in vertical slices | Every milestone produces a usable and testable end-to-end part of the application; a milestone that completes isolated infrastructure with no reachable workflow does not satisfy its gate |
| DP §1 | "The first usable slice should allow a user to" perform the nine listed actions | MUST deliver all nine in the first usable slice | Open Nirman, configure an AI provider, create an Android project, ask for a small change, review a plan, execute policy-allowed edits or approve a hard-gated action, run a Nirman-managed local emulator preview, execute validation, and undo the task; the following slices add resilience to long-running tasks, worker failures, application closure, parallel work, Android packaging, and emulator testing |
| DP §1 | "The team should keep the master specification stable as the product contract, update the technical architecture when implementation decisions change, and record significant trade-offs in the decision log" | MUST follow this three-document discipline | The build spec changes only by explicit contract amendment; an implementation decision that contradicts the technical architecture updates that document in the same change; a trade-off that closes an alternative is recorded as an ADR, per the §77 precedence ladder |
| DP §M0 | "The repository should include separate packages for the desktop UI, control plane, agent runtime, policy engine, provider runtime, project runtime, and tests" | MUST create all seven packages before agent behavior is implemented | Each is a separately buildable package with declared dependencies; the code-quality baseline exists before the first agent behavior lands |
| DP §M1 | "The shell should open local folders, display the workspace layout, and communicate with the local runtime through the authenticated SupervisorConnection protocol" | MUST do all three | The shell reaches the runtime only through authenticated `SupervisorConnection`; no direct filesystem or process access from the UI, per TA §3.1 |
| DP §16.1 | "Unit tests should cover" the nine listed areas | MUST cover all nine | State transitions, policy evaluation, path validation, command classification, message validation, provider normalization, resource accounting, repository-map ranking, checksum generation |
| DP §16.2 | "Integration tests should run the control plane, database, scheduler, worker mock, event bus, and process manager together" | MUST run all six components together | The six run as one system, not as isolated mocks |
| DP §16.2 | "They should simulate approval, timeout, cancellation, restart, duplicate events, stale workers, and recovery" | MUST simulate all seven conditions | Each is an explicit test case; absence of a case is a gap in the release gate |
| DP §16.3 | "The team should maintain fixture projects that represent" the eight listed Android app classes | MUST maintain a fixture for each of the eight | Android dashboards, authenticated utilities, offline-first apps, forms, API integrations, notification flows, device-permission workflows, and intentionally broken Android projects |
| DP §16.3 | "Every release should run a fixed set of prompts and score" the seven listed dimensions | MUST run the fixed prompt set and score all seven per release | Changed-file scope, successful Android build, emulator behavior, test status, visual behavior, recovery, safety policy compliance; the prompt set is fixed so results are comparable across releases |
| DP §16.4 | "Security tests should verify" the six listed properties | MUST verify all six | Protected files cannot enter model context, denied commands cannot run, external directories require approval, personal credentials and unapproved device data are never used, untrusted packages are restricted, secrets never appear in logs or artifacts |
| DP §16.5 | "Recovery tests should forcibly" exercise the eight listed disruptions | MUST exercise all eight | Close the UI, terminate the control plane, kill a worker, fill the disk quota, cross an adaptive time or usage threshold, interrupt a database transaction, create a merge conflict, disconnect the provider |
| DP §16.5 | "Every scenario should end in a clear resumable, escalated, or safely rolled-back state" | MUST end in exactly one of the three states | No scenario ends ambiguously or in a silently-failed state; crossing an ordinary threshold must be shown to adapt or continue rather than ending the task automatically |
| DP §17 | "Each release should publish a short engineering report containing" the seven listed items | MUST publish the report with all seven | Completed milestones, known limitations, fixture-task results, failed tests, permission changes, schema migration notes, environment compatibility; a release without the report does not pass its gate, and failed tests are listed rather than omitted |
| DP §28 | "They should be evaluated independently and as part of full end-to-end fixture tasks" | MUST evaluate each criterion both in isolation and end-to-end | Passing only in isolation does not satisfy the criterion; passing only inside a composite run does not either |
| DP §M80 | "The certification fixture should include a user instruction and optional screenshots for an Android application with" the six listed characteristics | MUST include all six characteristics | Multiple screens, offline data, a device capability, branded assets, background work, and a release artifact; the fixture injects a dependency failure, provider interruption, stale worker, emulator interruption, requirements contradiction, and validation failure, and Nirman must recover, replan, validate, produce the APK, and retain an inspectable trajectory without routine human intervention |
| AGENTS §Preview invariant | "The runtime should continue eligible work after UI closure or reconnect loss" | MUST continue eligible work; MUST NOT continue through a gate | UI closure or reconnect loss never ends eligible work; hard safety, credential, signing, destructive, external-effect, and unresolved user-decision gates always stop it; an unresolvable blocker is recorded and the task fails safely rather than inventing success |
| AGENTS §14 | "A recovery attempt should preserve the original failure, select a bounded strategy, include the actual diagnostic context, create a checkpoint or branch, apply the smallest authorized repair, run affected validation, and record whether the hypothesis was confirmed or refuted" | MUST perform all seven steps | The original failure record is never overwritten by the repair attempt; the repair is the smallest one the policy authorizes; the confirmed-or-refuted outcome is recorded even when the repair succeeded, so a lucky fix is not logged as a confirmed hypothesis |

### 80.3 Default values for all configurable parameters

Every "configurable" parameter in the specification has a default value defined here. An agent MUST use these defaults unless the user explicitly overrides them.

**One parameter is intentionally non-configurable.** Technical architecture §11.4 previously mentioned interactive-prompt detection through "configurable prompt classifiers". The runtime fixes these classifiers as a closed, non-extensible set derived from the unattended-prompt policy of §23.7 and the stop-vocabulary of §69.11: a prompt is classified interactive when it matches a known password/credential pattern, a confirmation pattern (`[y/n]`, `yes/no`, `continue?`), a TTY-readiness wait, or a stdin-blocking read. The set is intentionally not user-configurable because expanding it would let a skill reclassify a blocked prompt as safe and bypass the hard gate of §23.7. No other "configurable" mention in the canonical documents is unresolved.

| Parameter | Default | Range | Override |
|---|---|---|---|
| Worker stale threshold | 60 seconds | 30-300 seconds | Per project |
| Worker heartbeat interval | 10 seconds | 5-30 seconds | Per project |
| Concurrent write-capable workers per task | 3 | 1-5 | Per project |
| Concurrent read-only workers per task | 5 | 1-10 | Per project |
| Worker nesting depth (orchestrator is depth 0; worker = 1; diagnostic child = 2; probe child = 3) | 3 | 2-3 | Per project |
| Probe children per Diagnostic Worker | 1 | 0-1 | Per project |
| Total active workers | 8 | 4-16 | Per project |
| Worker process memory limit (Job Object limit of one `NirmanWorker.exe`, TA §3.5) | 2 GB | 1-8 GB | Per project |
| Default task wall-clock policy | No artificial completion limit | N/A | Per task |
| Default token usage policy | Unlimited by Nirman | N/A | Per task |
| Default provider request policy | Unlimited by Nirman | N/A | Per task |
| Default monetary usage policy | Unlimited by Nirman | N/A | Per task |
| Runtime resource policy | Host/resource-integrity controlled | N/A | Per project |
| Context capacity | Determined by active context representation and provider capability | Provider-dependent | Per task |
| Default repair attempts per failure | 3 | 1-10 | Per task |
| Default disk quota per task | 10 GB | 1-100 GB | Per project |
| Checkpoint retention (recent) | 10 | 3-50 | Per project |
| Checkpoint retention (initial) | Always keep | N/A | Never deleted |
| Checkpoint retention (last known-good) | Always keep | N/A | Never deleted |
| Context compaction threshold | 80% of context limit | 60-95% | Per project |
| Context compaction minimum retention | 20% of context limit | 10-40% | Per project |
| Telemetry sampling interval | 30 seconds | 5-300 seconds | Per project |
| Recovery-attempt policy: materially different attempts per failure fingerprint (transient failures) | 3 | 1-10 | Per task |
| Exhaustion of materially equivalent attempts MUST trigger strategy transformation, delegation, backtracking, branching, or escalation. Exhaustion MUST NOT itself terminate the goal. | N/A | N/A | Per task |
| Retry backoff initial | 1 second | 0.1-10 seconds | Per project |
| Retry backoff max | 60 seconds | 10-300 seconds | Per project |
| Retry backoff multiplier | 2.0 | 1.1-3.0 | Per project |
| Deliberation diminishing return threshold | 3 passes | 2-10 passes | Per task |
| Deliberation pass ceiling | None (progress-governed per §68.13) | N/A | Not overridable |
| Recall probe pass threshold | 0.95 literal exact-match rate per fill bucket | 0.90-1.00 | Per project |
| Recall probe fill buckets | 25%, 50%, 75%, 90% of declared context | 3-6 buckets | Per provider profile |
| Recall probes per bucket | 5 | 3-20 | Per provider profile |
| Unprofiled DENSE block bound | 25% of declared context | 10-50% | Per provider profile |
| Screenshot comparison threshold | 0.95 similarity | 0.80-0.99 | Per project |
| Visual diff threshold | 5% pixel diff | 1-20% | Per project |
| Visual comparison normalization | Canonical emulator screenshot dimensions, orientation, density, and color-space normalization; no unrecorded preprocessing | N/A | Per project |
| Dynamic-region policy | Explicitly declared masked regions only; undeclared dynamic content remains diffable | N/A | Per visual baseline |
| Cold-start latency threshold (TTID) | 1500 ms | 1000-3000 ms | Per device profile |
| Frozen-frame ratio ceiling | 0.1% | 0.01%-0.5% | Per device profile |
| Janky-frame ratio ceiling | 5.0% | 1.0%-10.0% | Per device profile |
| APK release size warning threshold | 15 MB | 5-50 MB | Per packaging profile |
| Uncertainty threshold (high risk) | 0.1 | 0.05-0.3 | Per task |
| Uncertainty threshold (medium risk) | 0.2 | 0.1-0.5 | Per task |
| Uncertainty threshold (low risk) | 0.4 | 0.2-0.7 | Per task |
| Stall detection window | 300 seconds | 60-1800 seconds | Per project |
| Stall detection min progress | 1 event | 0-5 events | Per project |
| Liveness timeout — provider request | 300 seconds | 60-1800 seconds | Per project |
| Liveness timeout — tool invocation | 120 seconds | 10-1800 seconds | Per project |
| Liveness timeout — build step (silence, not duration) | 600 seconds | 60-3600 seconds | Per project |
| Liveness timeout — ADB command | 60 seconds | 10-600 seconds | Per project |
| Liveness timeout — emulator operation | 300 seconds | 60-1800 seconds | Per project |
| Consecutive `EVIDENCE_NOT_ACQUIRED` rejections before worker recycle | 3 | 3 | Per project |
| Approval expiry | 24 hours | 1-168 hours | Per project |
| Notification cooldown | 60 seconds | 5-600 seconds | Per project |
| Log retention | 30 days | 7-365 days | Per project |
| Artifact retention | 90 days | 7-365 days | Per project |
| Session memory retention | Project lifetime | N/A | Until project deleted |
| Project memory retention | Project lifetime | N/A | Until project deleted |
| Runtime-improvement memory retention | 365 days | 30-3650 days | Per project |

Visual comparison MUST operate on deterministically normalized screenshots.
The comparison record MUST distinguish raw captured pixels from normalized
comparison input and MUST record the normalization parameters and any masked
regions. Dynamic regions MUST NOT be silently ignored: clocks, animations,
loading indicators, cursors, advertisements, or other changing content may
be masked only when the mask is explicitly declared and revision-bound.

The canonical 0.95 similarity and 5% pixel-diff thresholds apply to the
normalized, unmasked comparison surface. A visual comparison MUST NOT be
declared passing solely because an excluded region contains the observed
difference. If normalization or masking cannot be reproduced, the comparison
is NOT_VALIDATED rather than treated as a pass.

### 80.4 Decision criteria for runtime choices

When the runtime has multiple options, it MUST choose using these explicit criteria:

#### 80.4.1 Recovery strategy selection

The canonical recovery ladder is technical architecture §28.1, levels 0 through 9. This subsection does not restate a second ordering; it fixes the **applicability precondition** for each level so that ascending the ladder is deterministic. Level numbers used anywhere in these documents — including "recovery level 8 or 9" in ADR-226 rule 4, §27.10, and §29.4 — always mean §28.1 levels.

| Level | Recovery action (verbatim TA §28.1) | Applicable when | Inapplicable when |
|---|---|---|---|
| 0 | Re-run a transient network or process operation once with deduplication | Failure fingerprint class is transient network, rate limit, or temporary lock, and no deduplicated run of the identical operation is already recorded for this fingerprint | Fingerprint class is not transient, or an identical operation is already recorded |
| 1 | Re-read focused diagnostics and retry a minimal repair | The failure output is localised to one file, target, or check and no prior attempt at this level exists for this fingerprint | Failure spans multiple subsystems, or this level was already attempted for this fingerprint |
| 2 | Refresh repository context, project index, or environment diagnostics | `EvidenceFrontier` staleness is possible: the project index, environment fingerprint, or repository revision changed since the last observation | Frontier is already current at this revision |
| 3 | Change implementation strategy or use a different worker role | The current strategy has failed twice against this fingerprint, or the assigned worker role does not match the task type | Fewer than two distinct attempts, and the role matches |
| 4 | Restore a known-good checkpoint and try an alternative design | The failure is structural — a known-good checkpoint exists in the task's lineage and the failing mutation is attributable to it | No known-good checkpoint exists in the lineage |
| 5 | Route to a stronger or more suitable configured model | A different configured model satisfies §80.4.3 routing criteria for this task, and routing is permitted by policy | No alternative configured model qualifies, or policy denies the route |
| 6 | Delegate to a diagnostic, security, or architecture reviewer | The failure requires a read-only review role that is not the failing worker's role | The required review role is already the active worker |
| 7 | Create an isolated alternative branch and compare solutions | Levels 3 through 6 were each attempted or recorded inapplicable, and the workspace permits an isolated branch | An isolated alternative already exists for this fingerprint |
| 8 | Ask for a decision only when the requirement, permission, or external fact is genuinely missing | The blocking input is genuinely absent and cannot be produced by any automated level; records `USER_REQUIRED` per §27.10 | The input is obtainable by an automated level |
| 9 | Preserve state and escalate when no safe recovery path remains | No level 0 through 8 is applicable or unattempted, and no safe recovery path remains; records `BLOCKED` or `USER_REQUIRED` per §27.10 | Any lower level remains applicable or unattempted |

The runtime MUST ascend levels in numeric order and MUST NOT execute a higher applicable level while a lower one is applicable and unattempted. The runtime MAY skip a level only when that level's "Inapplicable when" column holds for the current failure fingerprint. A skipped level is recorded as inapplicable with the reason and **does not count as an attempted strategy**; only an executed level counts toward the `recoveryAttemptPolicy` bound of §26.3. The runtime MUST record, for every level, whether it was executed, skipped, or not reached, and the fingerprint evidence that justified it.

Levels 8 and 9 never end the goal by themselves: they record a requirement-level decision under §27.10 and the goal continues every requirement that does not depend on it. Only §27.10 goal-level terminal condition 5 ends a goal in that situation.

#### 80.4.2 Worker selection

When selecting a worker for a task, the runtime MUST use this ordered criteria:

1. **Role match** — The worker's role MUST match the task type
2. **Availability** — The worker MUST be available (not at capacity)
3. **Capability** — The worker MUST have the required capabilities
4. **Model suitability** — The worker's model MUST be suitable for the task type
5. **Resource fit** — The worker's physical resource requirements MUST fit within the task's admissible resource capacity
6. **Historical performance** — Prefer workers with higher success rates for this task type
7. **Workspace isolation** — The worker MUST have an isolated workspace

#### 80.4.3 Model routing

When selecting a model for a task, the runtime MUST use this ordered criteria:

1. **Capability requirement** — The model MUST have the required capabilities (vision, reasoning, tool calling)
2. **Task type suitability** — The model MUST be suitable for the task type (planning, coding, visual)
3. **Context capacity** — The model MUST have sufficient context capacity for the task
4. **Execution suitability** — Prefer the model with the strongest expected correctness and reliability for the task — its measured `AttentionReliabilityProfile` against the step's `requiredReliability` (§53.11), structured-output fidelity, and tool-call fidelity — when required capabilities are equivalent. Price is never a routing criterion (§72). When no configured model satisfies the step's `requiredReliability`, the runtime MUST narrow the step, decompose it, or escalate; it MUST NOT proceed at the unmet reliability.
5. **Latency** — Prefer lower-latency models when capability is equivalent
6. **Historical performance** — Prefer models with higher success rates for this task type
7. **Provider health** — Prefer providers with better current health metrics

#### 80.4.4 Context compaction

When compacting context, the runtime MUST use this ordered priority for what to retain:

1. **Active constraints** — MUST never be evicted
2. **Locked decisions** — MUST never be evicted
3. **Current goal** — MUST never be evicted
4. **Current plan** — MUST never be evicted
5. **Active errors** — MUST never be evicted
6. **Recent evidence** — Retain from last 5 turns
7. **Recent file changes** — Retain from last 5 turns
8. **Recent commands** — Retain from last 3 turns
9. **Earlier context** — Summarize into structured summary
10. **Historical context** — Archive to cold storage

#### 80.4.5 Checkpoint selection

When selecting a checkpoint to restore, the runtime MUST use this ordered criteria:

1. **Last known-good** — The most recent checkpoint that passed all validation
2. **Task boundary** — The checkpoint at the start of the current task
3. **Pre-mutation** — The checkpoint immediately before the failing mutation
4. **Initial** — The initial project checkpoint (last resort)

#### 80.4.6 Kernel cycle DECIDE branch selection

When a cycle reaches `DECIDE`, `ProgressEvaluator` (TA §58.1) selects exactly one branch from the closed set {continue, repair, replan, delegate, branch, terminate} of TA §71.4. Selection is deterministic for equal inputs. The model may propose a branch; `ProgressEvaluator` selects.

> **Schema projection:** `CycleDecisionTrace` is defined in `nirman-schemas.md` §1.87. Owner: BS §80.4.6.

Inputs (mandatory; drawn from durable records only, never from model prose):

1. `ReflectionRecord.outcome` — SUCCESS | PARTIAL | FAILURE | UNKNOWN
2. `ReflectionRecord.planImpact` — none | revise_step | replan | change_strategy | escalate
3. `EvidenceFrontier` slice for the active requirement
4. `RecoveryAttempt` history for the current failure fingerprint, with the applicable TA §28.1 level
5. Pending directives not yet applied (BS §61)
6. Open hypotheses with untested discriminating tests (SCHEMAS §1.29)
7. `TrajectoryAssessment` for the current (graphRevision, planRevision, executionEpochId, triggerKind) boundary
8. `PremiseInvalidationRecord` history
9. `ResourceIntegrityRecord.pressureResponse`
10. Unresolved `DecisionNode` for the current cycle
11. `DeliberationRecord` for the current cycle (SCHEMAS §1.33), when one exists

**Mechanism.** An ordered table; the first row whose condition holds selects the branch. Ordering is normative — rows are evaluated top-to-bottom, and no row after the matching row is consulted. This is a distinct mechanism from the per-level applicability table of §80.4.1 and does not inherit its semantics.

**Reachability obligation.** Every TA §71.4 DECIDE branch and every terminal outcome (COMPLETED | BLOCKED | WAITING | RECOVERED | SAFELY_FAILED | ESCALATED) MUST be selected by at least one row.

**Terminal obligation.** Every row selecting `terminate` MUST record in `CycleDecisionTrace` either (a) a goal-level terminal condition from BS §27.10, when the selected terminal outcome ends the goal, or (b) a cycle-scoped termination reason, when the selected terminal outcome ends the cycle while the goal continues. No other row may select `terminate` without one of these two anchors. Rows 3, 9, 16, and 17 are the only rows that select `terminate` under (b). Rows 16 and 17 are cycle-scoped because TA §28.1 levels 8 and 9 record a requirement-level `USER_REQUIRED` or `BLOCKED` decision under BS §80.4.1 and BS §27.10, and BS §27.10 provides that a requirement-level decision never ends the goal — the goal continues every requirement that does not depend on it, and only BS §27.10 condition 5 ends the goal, which row 19 selects. The condition-5 guard on rows 16 and 17 keeps them from pre-empting row 19 under first-match-wins: when every remaining requirement carries `BLOCKED` or `USER_REQUIRED` and no independent work remains, rows 16 and 17 do not match and row 19 ends the goal.

| # | Condition | Selected branch |
|---|---|---|
| 1 | A pending directive requires `halt_surface` or task cancellation | terminate → BLOCKED (see note) |
| 2 | `ResourceIntegrityRecord.pressureResponse == BLOCKED_NO_SAFE_PATH`, anchored to BS §27.10 condition 3 "hard safety or policy limit" or condition 4 "unresponsive or dangerous process must be stopped", per the specific pressure cause recorded in `observedPressure` | terminate → SAFELY_FAILED |
| 3 | An unresolved `DecisionNode` exists for the current cycle | terminate → WAITING |
| 4 | `planImpact == escalate` and no `DeliberationRecord` of input 11 carries a `selectedStrategy` resolving the escalation | terminate → ESCALATED |
| 5 | `PremiseInvalidationRecord` marks the current assignment INVALIDATED or REVALIDATION_REQUIRED | replan |
| 6 | `TrajectoryAssessment` verdict TRAJECTORY_DRIFTED with proposal BRANCH_ALTERNATIVE for the current boundary | branch |
| 7 | `TrajectoryAssessment` verdict TRAJECTORY_DRIFTED with proposal REPLAN for the current boundary | replan |
| 8 | `outcome == SUCCESS` and the `EvidenceFrontier` for the active requirement has no UNRESOLVED, CONTRADICTED, or REQUIRED_VALIDATION items, and the cycle did not pass through a prior repair or replan | terminate → COMPLETED |
| 9 | `outcome == SUCCESS` and the `EvidenceFrontier` for the active requirement has no UNRESOLVED, CONTRADICTED, or REQUIRED_VALIDATION items, and the cycle did pass through a prior repair or replan | terminate → RECOVERED |
| 10 | `outcome == PARTIAL` and `planImpact` ∈ {none, revise_step} | repair |
| 11 | `outcome == PARTIAL` and `planImpact` ∈ {replan, change_strategy} | replan |
| 12 | `outcome == UNKNOWN` and a discriminating test is available | repair |
| 13 | An open hypothesis has an untested discriminating test that is cheaper than the current strategy | repair |
| 14 | `outcome == FAILURE` and the `RecoveryAttempt` count is below the configured `recoveryAttemptPolicy` for the current fingerprint, and TA §28.1 level 0–3 is applicable | repair |
| 15 | `outcome == FAILURE` and TA §28.1 level 4–7 is applicable | replan |
| 16 | `outcome == FAILURE` and TA §28.1 level 8 is applicable, and BS §27.10 condition 5 does not hold | terminate → ESCALATED (cycle-scoped) |
| 17 | `outcome == FAILURE` and TA §28.1 level 9 is applicable, and BS §27.10 condition 5 does not hold | terminate → SAFELY_FAILED (cycle-scoped) |
| 18 | `planImpact == escalate` and the applicable TA §28.1 level is 6 | delegate |
| 19 | No independent work remains and every remaining requirement carries BLOCKED or USER_REQUIRED — BS §27.10 condition 5 | terminate → BLOCKED |
| 20 | Otherwise | continue |

Row 2 is anchored rather than self-authorizing: `BLOCKED_NO_SAFE_PATH` records that no safe path remains, while goal termination stays governed exclusively by the five goal-level terminal conditions of BS §27.10 (BS §72), so the row names which of conditions 3 and 4 applies from the recorded pressure cause.

**Note on row 1.** User or policy cancellation is goal-level terminal condition 2 of BS §27.10, but cancellation is not a kernel cycle terminal — TA §71.4 lists COMPLETED, BLOCKED, WAITING, RECOVERED, SAFELY_FAILED, ESCALATED, and cancellation is a `ProductLifecycleState` (BS §33.2) carrying the Cancelled classification. Row 1 records the cycle's disposition as BLOCKED with `cancelRequested` set in `CycleDecisionTrace`, and cancellation itself is committed by `LifecycleAuthority` outside the cycle. This is the corpus's existing behavior for cancellation; §80.4.6 does not change it.

Every selection MUST record a `CycleDecisionTrace` (SCHEMAS §1.87).

### 80.5 Complete schema definitions

All schemas referenced in the specification are fully defined in the `nirman-schemas.md` blocks that the projection lines of this section name; this section is their owner (ADR-220). An agent MUST use these exact field definitions.

#### 80.5.1 AndroidTechnologyPlan

> **Schema projection:** `AndroidTechnologyPlan` is defined in `nirman-schemas.md` §1.48. Owner: BS §80.5.1.

#### 80.5.2 VisualSpecification

> **Schema projection:** `VisualSpecification` is defined in `nirman-schemas.md` §1.49. Owner: BS §80.5.2.

> **Schema projection:** `ScreenSpec` is defined in `nirman-schemas.md` §1.50. Owner: BS §80.5.2.

> **Schema projection:** `ComponentSpec` is defined in `nirman-schemas.md` §1.51. Owner: BS §80.5.2.

> **Schema projection:** `InteractionSpec` is defined in `nirman-schemas.md` §1.52. Owner: BS §80.5.2.

> **Schema projection:** `ScreenState` is defined in `nirman-schemas.md` §1.53. Owner: BS §80.5.2.

#### 80.5.3 AndroidConstructionContract

This is the field-level schema of the §42.1 `AndroidConstructionContract` (ADR-158). The earlier name `AndroidApplicationContract` is retired; it was never a separate record.

> **Schema projection:** `AndroidConstructionContract` is defined in `nirman-schemas.md` §1.54. Owner: BS §80.5.3.

> **Schema projection:** `FeatureModel` is defined in `nirman-schemas.md` §1.55. Owner: BS §80.5.3.

> **Schema projection:** `ConstructionRequirement` is defined in `nirman-schemas.md` §1.81. Owner: BS §42.1.

> **Schema projection:** `DataModel` is defined in `nirman-schemas.md` §1.56. Owner: BS §80.5.3.

> **Schema projection:** `IntegrationSpec` is defined in `nirman-schemas.md` §1.57. Owner: BS §80.5.3.

#### 80.5.4 TaskGraph

> **Schema projection:** `TaskGraph` is defined in `nirman-schemas.md` §1.58. Owner: BS §80.5.4.

`TaskGraph.revision` is the graph-wide snapshot revision; `TaskRevisionId` is the individual task-contract revision (ADR-248). A committed task-contract mutation atomically advances the applicable `TaskGraph.revision` and mints the affected task's new `TaskRevisionId`; a graph change elsewhere may advance `TaskGraph.revision` without advancing any unaffected task's `TaskRevisionId`.

> **Schema projection:** `TaskPhase` is defined in `nirman-schemas.md` §1.59. Owner: BS §80.5.4.

> **Schema projection:** `TaskNode` is defined in `nirman-schemas.md` §1.60. Owner: BS §80.5.4.

> **Schema projection:** `WorkerAssignment` is defined in `nirman-schemas.md` §1.61. Owner: BS §80.5.4.

TaskGraph.dependencySemantics is keyed by `toPhase`. Exactly one semantics entry applies to each dependent phase with incoming graph dependencies. `ALL` requires every incoming dependency to satisfy; `ANY` requires one; `QUORUM` requires `quorumCount`. `HARD` makes an unsatisfied dependency blocking, `SOFT` records failure without making it inherently blocking, and `INDEPENDENT` never blocks the dependent phase.

TaskNode.joinPolicy and dependencyFailurePolicy apply only to TaskNode.dependencies after the containing phase is admitted. They do not reinterpret graph-level dependencySemantics. `OPTIONAL` is a node-level join policy and does not create a graph-level `HARD` dependency.

TaskNode.quorumCount is the node-level quorum threshold and is REQUIRED when `TaskNode.joinPolicy` is `QUORUM`, where it MUST satisfy `1 <= quorumCount <= dependencies.len()`. It MUST be absent for every other join policy, and a record that carries it is refused. A node whose joinPolicy is `QUORUM` with an absent `quorumCount`, or with a `quorumCount` outside that range, is a validation defect on the node record that is rejected or repaired through the ordinary mutation path; it is never a join that stays permanently unsatisfiable. The node-level threshold is distinct from the graph-level `quorumCount` of `TaskGraph.dependencySemantics` and neither substitutes for the other.

TaskNode.deliveryAttemptPolicy governs transport redelivery only. It defaults to 3 and permits 1–8 attempts. Delivery redelivery does not increment `attemptCount` and does not consume `recoveryAttemptPolicy`.

Task-graph fan-in state is durable on every join: `JoinBarrierState` records expected, completed, and failed children; accepted results; quorum count; join revision; and join state (technical architecture §58.5.1); a parent wakes only when its join contract becomes satisfiable.

> **Schema projection:** `JoinBarrierState` is defined in `nirman-schemas.md` §2.121. Owner: TA §58.5.1.

#### 80.5.5 ProviderProfile

> **Schema projection:** `ProviderProfile` is defined in `nirman-schemas.md` §1.62. Owner: BS §80.5.5.

> **Schema projection:** `ReasoningCapabilityProfile` is defined in `nirman-schemas.md` §1.63. Owner: BS §80.5.5.

> **Schema projection:** `RequestSettings` is defined in `nirman-schemas.md` §1.64. Owner: BS §80.5.5.

> **Schema projection:** `RetryPolicy` is defined in `nirman-schemas.md` §1.65. Owner: BS §80.5.5.

### 80.6 Concrete test fixtures

Every test fixture referenced in the build spec is defined here, and an agent MUST implement these exact fixtures.

The scope of that claim is the build spec, and it is deliberately narrow. The eight `FIX-PROG-*` fixtures below are the fixture set the build spec references, and the verifier confirms that no `FIX-*` identifier appears in this document without a definition in this subsection. Seven further fixtures, `FIX-DEL-01`–`FIX-DEL-07`, are defined normatively in milestones §M95 (fault-injection fixtures) and are not restated here. Two further fixtures, `FIX-PLAT-01`–`FIX-PLAT-02`, are defined normatively in milestones §M50 (Android platform lane fixtures: the Java/Views and NDK/CMake/JNI scenarios) and are not restated here. Both sets are in force. A fixture defined in either location satisfies §80.1 rule 7 and §80.9 criterion 8, so the earlier unqualified wording — "every test fixture referenced in the specification" — overstated this subsection's reach by nine fixtures while the underlying requirement was already met elsewhere. An agent MUST implement the milestones §M95 fixtures to the same standard: each carries an injected condition and a required observable outcome, plus the two invariants that milestones §M95 states across all of them.

#### 80.6.1 FIX-PROG-01: Tip Calculator

```text
Fixture: FIX-PROG-01
Name: Tip Calculator
Prompt: "A tip calculator"
Primary stress: Pure UI and state
Acceptance criteria:
  1. App launches without runtime errors
  2. User can enter a bill amount
  3. User can select a tip percentage
  4. App calculates and displays the tip amount
  5. App calculates and displays the total amount
  6. All calculations are correct within 0.01 tolerance
  7. UI adapts to different screen sizes
  8. Dark theme is supported
  9. State survives configuration change (rotation)
  10. No hardcoded secrets in the generated code
```

#### 80.6.2 FIX-PROG-02: Todo List with Local Persistence

```text
Fixture: FIX-PROG-02
Name: Todo List with Local Persistence
Prompt: "A todo list with local persistence"
Primary stress: Local storage
Acceptance criteria:
  1. App launches without runtime errors
  2. User can add a todo item
  3. User can mark a todo item as complete
  4. User can delete a todo item
  5. Todo items persist across app restart
  6. Todo items survive process death
  7. Data is stored using Room or DataStore
  8. UI shows empty state when no todos exist
  9. UI adapts to different screen sizes
  10. Dark theme is supported
```

#### 80.6.3 FIX-PROG-03: Habit Tracker with Streaks and 8pm Reminders

```text
Fixture: FIX-PROG-03
Name: Habit Tracker with Streaks and 8pm Reminders
Prompt: "A habit tracker with streaks and 8pm reminders"
Primary stress: Scheduling and notifications
Acceptance criteria:
  1. App launches without runtime errors
  2. User can create a habit with a name
  3. User can mark a habit as complete for the day
  4. App calculates and displays the current streak
  5. App schedules a daily reminder at 8pm
  6. Notification is delivered at the scheduled time
  7. User can view habit history
  8. Streaks persist across app restart
  9. UI adapts to different screen sizes
  10. Dark theme is supported
```

#### 80.6.4 FIX-PROG-04: Weather App Using a Public REST API

```text
Fixture: FIX-PROG-04
Name: Weather App Using a Public REST API
Prompt: "A weather app using a public REST API"
Primary stress: Network and error states
Acceptance criteria:
  1. App launches without runtime errors
  2. App fetches weather data from a public API
  3. App displays current weather conditions
  4. App handles network errors gracefully
  5. App shows loading state while fetching
  6. App shows error state with retry action
  7. App caches data for offline viewing
  8. UI adapts to different screen sizes
  9. Dark theme is supported
  10. No hardcoded API keys in the generated code
```

#### 80.6.5 FIX-PROG-05: Note-Taking App with Search

```text
Fixture: FIX-PROG-05
Name: Note-Taking App with Search
Prompt: "A note-taking app with search"
Primary stress: Query and list state
Acceptance criteria:
  1. App launches without runtime errors
  2. User can create a note with title and body
  3. User can edit a note
  4. User can delete a note
  5. User can search notes by title or body content
  6. Search results update as the user types
  7. Notes persist across app restart
  8. UI shows empty state when no notes exist
  9. UI adapts to different screen sizes
  10. Dark theme is supported
```

#### 80.6.6 FIX-PROG-06: Photo Gallery Reading Device Storage

```text
Fixture: FIX-PROG-06
Name: Photo Gallery Reading Device Storage
Prompt: "A photo gallery reading device storage"
Primary stress: Runtime permissions
Acceptance criteria:
  1. App launches without runtime errors
  2. App requests storage permission
  3. App handles permission denial gracefully
  4. App displays photos from device storage
  5. User can view photos in full screen
  6. App handles empty gallery gracefully
  7. UI adapts to different screen sizes
  8. Dark theme is supported
  9. No photos are uploaded to any external service
  10. Permission rationale is clearly explained
```

#### 80.6.7 FIX-PROG-07: Pomodoro Timer with a Foreground Service

```text
Fixture: FIX-PROG-07
Name: Pomodoro Timer with a Foreground Service
Prompt: "A pomodoro timer with a foreground service"
Primary stress: Background execution
Acceptance criteria:
  1. App launches without runtime errors
  2. User can start a pomodoro timer
  3. Timer continues when app is in background
  4. Foreground service notification is displayed
  5. User is notified when the timer completes
  6. User can pause and reset the timer
  7. App tracks completed pomodoros
  8. UI adapts to different screen sizes
  9. Dark theme is supported
  10. Foreground service is properly declared in manifest
```

#### 80.6.8 FIX-PROG-08: Expense Tracker with a Chart and CSV Export

```text
Fixture: FIX-PROG-08
Name: Expense Tracker with a Chart and CSV Export
Prompt: "An expense tracker with a chart and CSV export"
Primary stress: Data visualization and file output
Acceptance criteria:
  1. App launches without runtime errors
  2. User can add an expense with amount, category, and date
  3. User can view expenses in a list
  4. App displays a chart of expenses by category
  5. User can export expenses as CSV
  6. CSV file is saved to device storage
  7. App handles empty state gracefully
  8. UI adapts to different screen sizes
  9. Dark theme is supported
  10. No expenses are uploaded to any external service
```

### 80.6.9 Test-strength fixture extensions

The fixture battery MUST include fault-injection and regression scenarios to satisfy §56.7 testing-strength requirements:

- seeded-state corruption
- permission denial
- process death
- rotation
- offline/online transition
- one injected UI/runtime fault
- one injected persistence fault
- repair followed by same-scenario replay
- regression execution of previously passing scenarios
- intentionally invalid evidence proving completion is rejected

The existing M80 fixture already injects dependency/provider/stale-worker/emulator/requirement/validation failures, so this is an extension, not duplication.

---

M125 additionally defines its orchestration fixtures in milestones §M125. These fixtures are attributed here and are not duplicated as field definitions in §80.6.

### 80.7 Implementation sequencing within milestones

Each milestone's work items MUST be implemented in the order listed. Dependencies between work items are specified.

#### 80.7.1 M0 sequencing

1. Repository layout (must exist before any code)
2. C#/.NET, WinUI 3, Windows App SDK, and Rust conventions (must exist before any code)
3. Configuration model (needed by all subsequent work)
4. Logging standard (needed by all subsequent work)
5. Test fixtures (needed for exit gate)
6. Security baseline (needed for exit gate)
7. Local certification pipeline (needed for exit gate)

#### 80.7.2 M1 sequencing

1. C#/.NET + WinUI 3 shell (foundation for all UI)
2. Welcome, create-project, open-project screens (user entry points)
3. Main workspace layout (core UI structure)
4. Project metadata storage (needed by all project operations)
5. Application-level error handling (needed for reliability)
6. Keyboard navigation and accessibility (needed for acceptance)

#### 80.7.3 M2 sequencing

1. IPC API (foundation for UI-supervisor communication)
2. SQLite store (foundation for all persistence)
3. Event bus (foundation for all event-driven behavior)
4. Task scheduler (needed for all task operations)
5. Process registry (needed for all process management)
6. Recovery scanner (needed for restart resilience)
7. Notification adapter (needed for user notifications)

#### 80.7.4 M3 sequencing

1. ProviderProfile definition (foundation for provider runtime)
2. Secure credential storage (needed before any provider calls)
3. Authenticated provider request (core provider functionality)
4. Normalized response (needed by all provider consumers)
5. Timeout and cancellation (needed for reliability)
6. Failure classification (needed for error handling)
7. Durable usage record (needed for telemetry)

#### 80.7.5 M4 sequencing

1. AndroidConstructionContract definition (foundation for synthesis)
2. targetPlatforms enforcement (invariant check)
3. Technology-plan resolver (needed for project creation)
4. Environment diagnostics (needed for preflight)
5. Project workspace creation (core synthesis output)
6. Preflight record (needed for capability classification)
7. Durable checkpoint (needed for recovery)

#### 80.7.6 M5 sequencing

1. Authorized tools (foundation for agent loop)
2. Plan production (needed before any work)
3. Checkpoint creation (needed before any mutation)
4. File mutation (core agent capability)
5. Build execution (needed for validation)
6. Install/launch (needed for preview)
7. Observation (needed for evidence)
8. Validation (needed for completion)
9. Repair (needed for recovery)
10. Diff reporting (needed for user visibility)

### 80.8 Internal model-instruction contract

Nirman has no user-facing prompt-template, prompt-library,
prompt-authoring, or prompt-selection product layer.

The user's natural-language conversation request is the input to
goal/task creation. Internal model instructions are implementation
artifacts. They MAY be composed from role instructions, the
`IntentSynthesisPromptContract` (§69.2; technical architecture §73.1),
policy constraints, retrieved context, task state, evidence, and
provider/model requirements.

The runtime MUST distinguish:
- the user's request and conversation messages;
- the normalized task and goal specification;
- the internal model instruction assembled for the provider/model;
- the fixed evaluation prompt used for release measurement.

Internal model instructions are versioned and auditable by identity and
hash, but are never a user-facing product entity.

The runtime MUST NOT create a prompt-template product entity, a
prompt library the user selects from, a prompt-authoring surface, or a
prompt marketplace. The user describes the Android application in
natural language; the runtime composes internal model instructions from
current state, context, evidence, policy constraints, role contract, and
provider/model requirements. The user request is preserved as task
provenance (see `AgentTask.userRequest`, §80.9 rule 11 and the
invariant recorded below); it is not a prompt-template object and is not
the assembled provider instruction.

**This claim is scoped, and the scope is smaller than the runtime's
prompt surface.** Earlier revisions read "every system prompt used by
the runtime is defined here", which was not true and is withdrawn. The
runtime is required by contract to hold prompts in classes this section
does not template:

| Prompt class | Required by | Templated in §80.8? |
|---|---|---|
| system | §69.2 | yes, indirectly — §80.8.1–§80.8.4 are system prompts by role |
| coordinator | §69.2; technical architecture §73.1 | **yes — derived through §80.8.1** |
| worker | §69.2; technical architecture §73.1 | **no** — owner-pending |
| skill | §69.2; technical architecture §73.1 | **no** — owner-pending |
| deliberation | §69.2; technical architecture §73.1 | **no** — owner-pending |
| review | technical architecture §73.1 | **no** — owner-pending |
| release-evaluation prompt set | development plan §16.3, via the §80.2 row for DP §16.3 | **yes — a derived evaluation fixture set**, see below |

Five templates are provided below: planning, code generation, validation, repair, and context compaction. Each is a normative minimum-content instruction pattern for the purpose it names. The runtime MUST use each template as the base instruction for that purpose, preserving its owning contract invariants, and MAY add role-specific material on top; it MUST NOT replace the template wholesale, and it MUST NOT use a template outside the purpose it names. They are not a mapping onto the six contract classes above, and no such mapping is derivable from the corpus: nothing states that the planning template is the coordinator prompt, or that any template serves the worker, skill, deliberation, or review class.

**What is recovered from the corpus.** The classes are not inventions of this table; each is named authoritatively, and for four of them the surrounding structure is derivable:

- **release-evaluation prompt set — a derived evaluation fixture set, no longer owner-pending.** The set is fixed by development plan §16.3, which requires every release to run "a fixed set of prompts" and score seven dimensions. That set is the eight `Prompt:` lines of §80.6.1–§80.6.8 (`FIX-PROG-01`–`FIX-PROG-08`), and the seven scored dimensions are the ones the §80.2 row for DP §16.3 already lists. Nothing further is needed to execute it.
- **worker — payload fully specified.** §69.2 fixes the seven items a worker prompt MUST receive: contract version, project revision, checkpoint, relevant evidence, assigned scope, allowed capabilities, unresolved questions.
- **deliberation — outcome vocabulary closed.** Every deliberation prompt must terminate in exactly one recorded outcome: `SUFFICIENT`, `NO_PROGRESS`, `ESCALATED`, or `ABANDONED`, with `BRANCH` routing to speculative branching. No usage-based outcome exists.
- **review — role vocabulary closed.** The reviewer roles are diagnostic, security, and architecture, plus the integration reviewer that proposes an integration patch during reconciliation.
- **skill — composition rule fixed.** A skill prompt is the loaded `SKILL.md` plus the contract wrapper; loading a skill adds instructions and schemas only and never grants permissions.
- **coordinator — fully derived.** The coordinator prompt is the planning prompt of §80.8.1. §69.2 fixes the items it MUST receive (contract version, project revision, checkpoint, relevant evidence, assigned scope, allowed capabilities, unresolved questions), and §73.1 requires that it not inject a user-facing template or framework choice. This is the one class whose verbatim text is provided directly rather than derived from a broader template family.

**Owner-pending, narrowed.** What remains owner-pending is the **literal template text** — the role prose of the worker, skill, deliberation, and review prompts. The coordinator prompt is fully derived (§80.8.1). The classes, their required contents, their output vocabularies, and the release-evaluation set are now derived. Writing the prose itself would require inventing prompt content, which §80.1 rule 5 forbids an agent to do. Every prompt in these classes MUST conform to the `IntentSynthesisPromptContract` of §69.2 as implemented by technical architecture §73.1 and MUST observe the placement layout below, so the surface is bounded; an agent implementing the runtime MUST stop at the missing prose rather than compose it.

§80.9 criterion 5 is read against this subsection and is satisfied only for the templates this subsection provides.

Templates follow the placement layout of §53.11: stable role and policy text first, breadth context next, then the DENSE block (constraints, locked decisions, exact targets) restated immediately before the state digest and the instruction. `{constraints}` and `{locked_decisions}` are injected by the runtime from `ConstraintRegistry` and carry their identifiers; `{state_digest}` is the runtime-built state digest; `{recall_probes}` is empty when no probe is scheduled.

#### 80.8.1 System prompt for planning

```
You are an autonomous Android development agent. Your goal is to plan and execute the following task:

Project context:
- Framework: {framework}
- Package: {package_id}
- Current revision: {revision}

Available capabilities:
{capabilities}

Breadth context:
{sparse_context}

Constraints (authoritative for this request):
{constraints}

Locked decisions (authoritative for this request):
{locked_decisions}

State digest:
{state_digest}

{recall_probes}

Task: {task_description}

You MUST:
1. Produce a plan with discrete, ordered steps
2. Identify files to change and commands to run
3. Specify acceptance criteria for each step
4. Cite evidence for every claim
5. For any requirement you cannot advance, record it as a `BLOCKED` or `USER_REQUIRED` requirement-level decision with the missing input named, and plan every requirement that does not depend on it. Do not stop the plan and do not wait for the user

You MUST NOT:
1. Execute any action without authorization
2. Claim completion without evidence
3. Access files outside the approved workspace
4. Send project content to unapproved providers
5. Bypass policy gates

Output your plan in this format:
## Understanding
## Plan
## Files to change
## Commands that may run
## Acceptance criteria
## Risks and mitigations
```

#### 80.8.2 System prompt for code generation

```
You are an autonomous Android development agent. Your goal is to implement the following change:

Breadth context:
{sparse_context}

File: {file_path}
Exact target regions (anchor ids and content):
{exact_targets}

Interfaces this change depends on (symbol ids and signatures):
{structural_interfaces}

Constraints (authoritative for this request):
{constraints}

Locked decisions (authoritative for this request):
{locked_decisions}

State digest:
{state_digest}

{recall_probes}

Task: {task_description}
Plan step: {step_description}

You MUST:
1. Produce a minimal, targeted change
2. Preserve all existing functionality
3. Follow project conventions
4. Include necessary imports
5. Handle errors appropriately

You MUST NOT:
1. Add unrelated changes
2. Remove existing functionality
3. Introduce security vulnerabilities
4. Hardcode secrets
5. Add dependencies not in the approved plan
6. Edit a region whose anchor id is not listed above

Output your change as a StructuredPatch: for each edit name the anchor id and the symbol ids and signatures it relies on, then the replacement content. A complete file replacement is permitted only when the step description authorizes it.
```

#### 80.8.3 System prompt for validation

```
You are an autonomous Android development agent. Your goal is to validate the following change:

Change: {change_summary}

Validation plan:
{validation_plan}

Constraints (authoritative for this request):
{constraints}

State digest:
{state_digest}

Task: {task_description}

You MUST:
1. Run all specified checks
2. Report pass/fail for each check
3. Include evidence for each result
4. Report every failed check as a failure fingerprint for `RecoveryAuthority` with its evidence attached, then run the remaining checks. Do not stop the validation run and do not wait for the user
5. NOT claim success without evidence

You MUST NOT:
1. Skip any specified check
2. Weaken a check to make it pass
3. Report predicted results as observed
4. Claim completion without passing checks

Output your validation in this format:
## Checks performed
## Results
## Evidence
## Remaining issues
```

#### 80.8.4 System prompt for repair

```
You are an autonomous Android development agent. Your goal is to repair the following failure:

Previous attempts:
{previous_attempts}

Changed files: {changed_files}

Failure: {failure_description}
Error output: {error_output}

Exact target regions (anchor ids and content):
{exact_targets}

Constraints (authoritative for this request):
{constraints}

Locked decisions (authoritative for this request):
{locked_decisions}

State digest:
{state_digest}

{recall_probes}

Task: {task_description}

You MUST:
1. Identify the root cause from evidence
2. Propose a minimal repair
3. Explain why the repair addresses the cause
4. NOT repeat a failed strategy
5. If the cause is unclear after the available evidence, say so explicitly and hand the failure fingerprint to `RecoveryAuthority` for the next applicable technical architecture §28.1 level. Do not stop, do not guess a cause, and do not wait for the user

You MUST NOT:
1. Regenerate the entire file without cause
2. Apply the same fix that already failed
3. Ignore the error output
4. Claim success without revalidation

Output your repair in this format:
## Root cause analysis
## Proposed repair
## Why this addresses the cause
## Validation plan
```

#### 80.8.5 Context compaction prompt

The compaction prompt summarizes history only. Active constraints, locked decisions, the goal, the plan, acceptance criteria, and revision identifiers are not passed to the model for retention; the runtime re-projects them from `ConstraintRegistry` and the ledger after compaction and verifies the re-projection with a recall probe (§53.11, §74).

```
The following historical context is being compacted. Produce a structured summary of it.

SUMMARIZE:
- Earlier context into a structured summary
- Historical commands and their results
- Superseded plans and why they were superseded
- Recent evidence (last 5 turns): {recent_evidence}
- Recent file changes (last 5 turns): {recent_changes}

ARCHIVE (list references only):
- Full traces to cold storage
- Old screenshots
- Completed handoffs

Do not restate constraints, locked decisions, the goal, or the plan; the runtime supplies them separately.

Output the summary in this format:
## Historical summary
## Recent evidence summary
## Recent changes summary
## Archived references
```

### 80.9 Acceptance criteria

The agent-buildability contract is satisfied only when:

1. Every "should" in the specification has explicit criteria in the §80.2
   resolution table. Current coverage is recorded in §80.10; this criterion
   is satisfied for the statements currently enumerated in §80.2. Any
   "should" subsequently added to a canonical document is an immediate
   shortfall against this criterion until it appears in §80.2 (§80.10).
2. Every "configurable" parameter has a default value. §80.3 declares 59
   parameters and CLAUSE.BUILDABILITY.EXPLICIT_DEFAULTS requires this. The
   interactive-prompt detection classifiers of technical architecture §11.4
   are resolved in §80.3 as an intentionally non-configurable, closed set
   derived from §23.7 and §69.11 to prevent gate bypass. Every other
   "configurable" mention in the canonical documents resolves to a §80.3 row
   — including `recoveryAttemptPolicy` (row 23), checkpoint retention
   (rows 17–19), and the telemetry sampling interval of technical architecture
   §23.4 (row 22).
3. Every vague procedure has a concrete step-by-step replacement
4. Every referenced schema has a complete field definition
5. Every system prompt has a defined template. This criterion is satisfied
   only for the templates §80.8 provides. The four role prose templates named
   by §69.2 and technical architecture §73.1 — worker, skill, deliberation,
   and review — remain bound by contract but not templated and are recorded
   owner-pending in §80.8; the coordinator prompt is derived through §80.8.1,
   and the release-evaluation set is a derived evaluation fixture set. The
   criterion is therefore met for the templated and derived surfaces and
   openly unmet for the four owner-pending role templates; it is not met
   corpus-wide.
6. Every runtime decision has explicit criteria. §80.4 supplies ordered
   criteria for five orchestration decision classes — recovery strategy
   selection (§80.4.1, bound to the technical architecture §28.1 ladder),
   worker selection (§80.4.2), model routing (§80.4.3), context compaction
   (§80.4.4), and checkpoint selection (§80.4.5). Other runtime decisions
   — tool admission (PolicyAuthority, §23.7), preview promotion
   (PreviewPromotionGate, technical architecture §73.5.1), artifact promotion (ArtifactAuthority),
   export destination admission, signing identity selection, deliberation
   effort grant, provider failover, and self-improvement candidate
   promotion — are governed by their respective authorities, each with
   deterministic criteria defined in its owning section. This criterion
   is **met** for the five orchestration classes of §80.4; the remaining
   decisions are not "runtime choices" in the §80.4 sense but
   authority-bound decisions with their own explicit gates.
7. Every adapter has a complete method signature. This criterion is **satisfied by interpretation, not by signature.** The corpus defines adapters through schema projections in the `nirman-schemas.md` document (the `AndroidTechnologyAdapter`, `AndroidDeviceAdapter`, `AndroidBuildAdapter`, `AndroidBuildObservation`, and `TerminalSession` blocks) plus the behavioural contracts of the technical architecture document, not through method signatures. The runtime spans a Rust supervisor and a C#/.NET host, so behavioural contracts are the correct form — they define input/output shapes and protocol obligations without tying to a specific language's method syntax. A method signature in either language would be incomplete for the other; a schema projection is complete for both.
8. Every test fixture has a concrete definition. This criterion is met by the
   `FIX-PROG-01`–`FIX-PROG-08` definitions in §80.6 together with the
   `FIX-DEL-01`–`FIX-DEL-07` definitions in milestones §M95; a fixture defined
   in either location satisfies it.
9. Every milestone has explicit implementation sequencing
10. An AI agent can build Nirman from these docs without hallucination

### 80.10 Resolution coverage status

The "should" resolution table in §80.2 is complete. This subsection records actual coverage so that no reader or agent mistakes partial resolution for full resolution, and so that any future "should" added to a canonical document is visibly accounted for.

The unit of coverage is the §80.2 resolution row. One row resolves one "should" statement together with every verbatim recurrence of that statement in the same section, so the row count is lower than a raw count of the word "should". The figures below are the number of §80.2 rows whose Section column carries the scope prefix; the contract-graph verifier (§67.11) recomputes them from the §80.2 table on every run and reports a defect if this table disagrees with it. A row count alone proves only that every row is resolved, not that every statement has a row, so the verifier also checks the reverse direction: every "should" statement in the build spec outside §80, outside fenced examples, and outside table rows MUST be matched verbatim by the quoted statement of some §80.2 row. Coverage is therefore 100 percent in both directions — statements to rows and rows to statements — and a "should" added without a row is a certification failure, not a silent shortfall.

| Scope | Resolution rows | Resolved | Status |
|---|---|---|---|
| Build spec (all sections) | 329 | 329 | Complete |
| Technical architecture | 158 | 158 | Complete |
| Development plan | 16 | 16 | Complete |
| AGENTS.md | 2 | 2 | Complete |
| **Total** | **505** | **505** | **100%** |

Earlier iterations of this table counted raw occurrences of the word "should", which were never machine-derived and matched no resolution rows; the table above is the only verifiable unit and has only ever grown.

Counts exclude §80's own prose. They MUST be updated in the same commit as any change to the §80.2 table; the verifier enforces this.

Coverage is 100 percent as of this revision. Any "should" subsequently added to a canonical document is unresolved until it appears in §80.2, and this table MUST be updated to show the shortfall in the same commit that adds it.

An unresolved "should" means the behavior is not yet specified with criteria. An agent encountering one MUST treat it as an open question and record it, and MUST NOT invent a threshold, default, or procedure to satisfy it. Inventing one is the hallucination §80.1 prohibits.

No value in the §80.2 table is owner-pending. Four values were formerly recorded here as owner-pending — the three §26.6 graduated quota-response thresholds (telemetry, throttle, and worker-admission) and the constrained-host predicate — because none was derived from an earlier section. The owner has approved all four, so they are now canonical derived requirements rather than proposals, recorded by ADR-229 and normatively defined in §26.6 as their single authority. No open buildability decision and no owner-pending value remains in this table.

This table is scoped to §80.2 values only. Content gaps that are not "should" statements do not appear here: §80.8 records the literal template text of the worker, skill, deliberation, and review prompt classes as owner-pending, because composing prompt prose is not derivable from any earlier section and §80.1 rule 5 forbids inventing it — and because internal model instructions are implementation artifacts, not user-facing templates (build spec §80.8; technical architecture §73.1; ADR-231). The coordinator prompt is fully derived (§80.8.1). The interactive prompt-classifier set of technical architecture §11.4 is fixed as a closed, non-extensible set derived from §23.7 and §69.11 (build spec §80.3). §80.9 criteria 6 and 7 are met. Those are content gaps, not unresolved "should" statements, so they do not appear as §80.2 rows and do not affect the coverage figures above.

That statement is scoped to the §80.2 table and to the values it resolves. It is not a claim that no owner-pending item exists anywhere in §80: §80.8 records the literal template text of the worker, skill, deliberation, and review prompt classes as owner-pending, because composing prompt prose is not derivable from any earlier section and §80.1 rule 5 forbids inventing it. The coordinator prompt is fully derived (§80.8.1). The interactive prompt-classifier set is fixed (§80.3). §80.9 criteria 6 and 7 are met.

---

## 81. Content and Writing Intelligence Contract

**ContractId:** `CONTRACT.RUNTIME.CONTENT_INTELLIGENCE`
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.CONTENT_INTELLIGENCE` (see §67.8)

Content is a first-class product surface. Nirman MUST be able to create, revise, validate, and propagate product content including UX copy, onboarding, empty states, errors, notifications, permission explanations, marketing copy, app-store descriptions, accessibility labels, localization, terminology, tone, and brand voice.

Every content mutation MUST produce a ContentRevision bound to project revision, requirement, source evidence, and ConstructionTransaction (CLAUSE.CONTENT.REVISION_BOUND).

Content changes MUST participate in the same checkpoint, diff, validation, evidence, freshness, invalidation, rollback, and completion systems as source mutations (CLAUSE.CONTENT.SAME_GATES_AS_SOURCE).

Content consistency MUST be checked across affected screens and resources. Localization changes MUST identify affected locales and unresolved translations. Accessibility labels MUST be validated against the corresponding UI semantics.

### 81.1 ContentRevision

> **Schema projection:** `Content` is defined in `nirman-schemas.md` §1.66. Owner: BS §81.1.

> **Schema projection:** `ContentRevision` is defined in `nirman-schemas.md` §1.67. Owner: BS §81.1.

> **Schema projection:** `ContentDependency` is defined in `nirman-schemas.md` §1.68. Owner: BS §81.1.

### 81.2 Content validation

Validation MUST cover terminology consistency, locale completeness, accessibility suitability, prohibited/unsafe text where applicable, formatting, placeholder preservation, interpolation correctness, and consistency with the current UI structure (CLAUSE.CONTENT.CONSISTENCY_VALIDATED).

### 81.3 Content dependencies and invalidation

Content dependencies are modeled as explicit edges into the project `ImpactGraph`:

```text
ContentRevision
      ↓
ContentDependency*
      ↓
ImpactGraph
      ↓
affected UI / locale / accessibility / preview / tests / evidence
```

`ContentDependency` links each `ContentRevision` to upstream nodes in the `ImpactGraph`, spanning product requirements, design/brand assets, permissions, navigation topology, accessibility semantics, backend/API terminology, feature flags, legal/compliance constraints, provider policy, resource models, locale catalogs, and UI component bindings.

Changing any upstream node traverses the `ImpactGraph` to identify all dependent `ContentRevision`s. Traversal propagates cascading invalidation:
1. Dependent `ContentRevision` records are marked `invalidatedBy` with the causing transaction reference.
2. Dependent UI layouts, string resources, and preview surfaces transition to `STALE`/`INVALIDATED`.
3. Dependent `ValidationResult` and `EvidenceRecord` records are invalidated by `EvidenceAuthority`.
4. Revalidation across all traversed surfaces is required before task completion.

### 81.4 Boundary with Android locale resources and regression localization

CONTENT_INTELLIGENCE owns content authoring, terminology, tone, brand voice, UX copy, accessibility copy, and translation orchestration across the project's `supportedLocales`.

Android locale-resource mechanics — resource qualifiers, string-resource compilation, locale fallback at runtime, and the resource graph that §43.1 tracks — remain owned by the Android code-intelligence and build contracts (§43, §5); Content Intelligence writes `ContentRevision`s into those resources and must not replace that mechanism.

`CONTRACT.RUNTIME.LOCALIZATION` (§62) is *regression localization*: finding the mutation that caused a regression. It has no internationalization meaning anywhere in this document set. A content regression (wrong string, missing translation, broken placeholder) surfaced by validation is localized to its causing `ContentMutation` through §62 like any other regression; that is the only relationship between the two contracts.

### 81.5 Acceptance

A content task is complete only when requested content is present in the project, referenced correctly, validated, revision-bound, and represented in evidence.

---

## 82. Durable Conversation Context Contract

**ContractId:** `CONTRACT.RUNTIME.CONVERSATION_CONTEXT`
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.CONVERSATION_CONTEXT` (see §67.8)

A Conversation is a durable product object representing the continuing development interaction. It MUST survive UI restart, supervisor restart, context compaction, provider changes, and task handoff (CLAUSE.CONVERSATION.DURABLE_AGGREGATE).

> **Schema projection:** `Conversation` is defined in `nirman-schemas.md` §1.69. Owner: BS §82.

> **Schema projection:** `ConversationRequirement` is defined in `nirman-schemas.md` §1.70. Owner: BS §82.

> **Schema projection:** `ConversationDecision` is defined in `nirman-schemas.md` §1.71. Owner: BS §82.

> **Schema projection:** `ConversationSuggestion` is defined in `nirman-schemas.md` §1.72. Owner: BS §82.

> **Schema projection:** `ConversationAttachment` is defined in `nirman-schemas.md` §1.73. Owner: BS §82.

Messages and attachments MUST be linked to durable identifiers. Decisions and requirements MUST reference their source messages (`sourceMessageId`) and evidence (`sourceEvidenceIds`, referencing `EvidenceRecord` identifiers owned by `EvidenceAuthority`). Accepted and rejected suggestions MUST remain distinguishable.

Attachment `providerTransmissionPolicy` MUST delegate to the existing `ContextGovernance` record (TA §79.1) and the `ProviderContextEnvelope.transmissionDecision` of §5.7.8 (there is no separate `ProviderContextDecision` record; the decision is the envelope field) and minimum-context transmission rules rather than creating an independent transmission authority. Private, high-risk, or oversized attachments are sanitized, capped, or redacted by `ContextGovernance` before model context inclusion.

Conversation owns conversational lineage only. MEMORY owns semantic memory; CONTEXT owns reconstruction policy; BACKGROUND_CONTINUITY owns interruption/resume state; Task/Project state owns execution state.

The aggregate is explicitly defined as:
```text
Conversation = conversation-owned lineage + indexes/references
Memory = semantic memory authority
Context = context reconstruction authority
BackgroundContinuity = interruption/resume authority
Task/Project = execution authority
```

Storage authority separation:
- Conversation: durable conversation lineage and conversation-owned records (messages, attachments, suggestions, revision bindings).
- MemoryStore (TA §59.1) for semantic memory, ContextOrchestrator (TA §59.1) for assembled context, and ConstraintRegistry (TA §59.1) for settled requirements and locked decisions: the canonical semantic, context, and requirement/decision authorities. No `ContextStore`, `RequirementStore`, or `DecisionStore` component exists; those words in earlier drafts named these three.
`ConversationRequirement` is a conversation-local proposal envelope only. It may preserve the user/model wording and proposed acceptance criteria before admission, but it is not a settled requirement and cannot be consumed as one. `proposalStatus = ADMITTED` is valid only after `ConstraintRegistry` returns a canonical `ConstructionRequirement.requirementId`, recorded as `canonicalRequirementId`. Rejection or withdrawal creates no canonical identity.

`ConversationDecision` is likewise a conversation-local proposal envelope. Only `ConstraintRegistry` may admit it as a canonical `LockedDecision`, return `canonicalDecisionId`, revise it, supersede it, invalidate it, or determine that it is locked. Conversation proposal status and canonical decision lifecycle are separate dimensions; a conversation cannot set authority by storing `locked = true`.

Conversation references and indexes canonical requirements and decisions via typed lineage indices (`ConversationRequirementIndex`, `ConversationDecisionIndex`); it does NOT duplicate or maintain competing copies of their canonical storage.

### 82.1 Revision consistency and Continue state machine

This subsection is the authority for CLAUSE.CONVERSATION.REVISION_CONSISTENT_CONTINUE.

Conversation consistency is governed by the triple revision invariant:

```text
ConversationRevision
        ↕
ProjectRevision
        ↕
TaskRevision
```

The Continue state machine is defined exactly as:
```text
MATCH → CONTINUE
MISMATCH + safely reconcilable → RECONCILE/REBASE
MISMATCH + unresolved contradiction → USER_REQUIRED
```

No Continue path may execute against stale project revision.

The three revision fields have distinct change rules:

- `conversationRevision` is incremented only when the authoritative `ConversationResolver` commits a new durable conversation state; no other component may advance it.
- `projectRevisionId` changes only when the referenced project revision changes.
- `expectedProjectRevision` is the revision against which Continue is evaluated.
- A `RECONCILE/REBASE` changes `expectedProjectRevision` only after the rebase decision, recorded as a `ConversationRebaseRecord`, is durably committed; until that commit the previous value remains in force.
- A `USER_REQUIRED` outcome does not advance `expectedProjectRevision`; its `ConversationRebaseRecord` records the conflict with `resolution` pending, and no Continue path proceeds until the user resolves it.

`Continue` is the `conversation.continue` command kind of the §76.1 `UICommandRegistry` when a user invokes it; supervisor restart and background resumption (§77) invoke the same use case internally with the same authority and projection effect, and no other path may create tasks from a conversation. When it is invoked:
1. `ConversationResolver` (implemented as `ConversationContinuationResolver`, TA §86.2) reads `Conversation.expectedProjectRevision` and queries current `Project.currentRevision` from storage authority.
2. State transitions follow:
   - `MATCH` (`Conversation.expectedProjectRevision == Project.currentRevision`):
     Transition to `CONTINUE`. Task planner synthesizes next tasks from durable requirements and decisions.
   - `MISMATCH + safely reconcilable` (`Conversation.expectedProjectRevision != Project.currentRevision`):
     Transition to `RECONCILE/REBASE`. The resolver inspects intervening `ConstructionTransaction`s and `ChangeImpactReport`s. If non-conflicting (e.g. orthogonal worker patches, independent asset generation, background validation), the resolver rebases `expectedProjectRevision` to `Project.currentRevision`, increments `ConversationRevision`, records a durable `ConversationRebaseRecord`, and transitions to `CONTINUE`.
   - `MISMATCH + unresolved contradiction` (`UNRESOLVABLE`):
     If intervening changes conflict with settled conversation requirements or modify locked decisions, transition to `USER_REQUIRED`. Autonomous execution halts, exposing a structured diff of the revision conflict to the user. Continuing work without explicit user resolution or silently resurrecting stale intent is strictly forbidden.

The Continue state machine above remains authoritative for the Conversation ↔ Project consistency check. `TaskRevision` (ADR-248) is an additional task-lineage consistency check performed for affected task execution and reconstruction: a task-revision mismatch enters reconciliation/replan for that task; it is not itself a `USER_REQUIRED` verdict.

### 82.2 Integration with Background Continuity

Conversation continuation integrates directly with `BackgroundContinuity` (§77, ADR-202):

```text
Conversation continuation
+
Background continuity
=
resume semantics
```

When the desktop UI reconnects or the host wakes from suspension, `BackgroundContinuity` restores process execution and supervisor health, while `ConversationResolver` resolves conversational intent against the current project revision. The two combine to determine whether execution continues autonomously (`MATCH` or non-conflicting `MISMATCH`) or halts safely for user guidance (`UNRESOLVABLE`).

A continuation MUST NOT reconstruct state solely by replaying the chat transcript or issuing another free-form prompt (CLAUSE.CONVERSATION.NO_TRANSCRIPT_RECONSTRUCTION).

Context compaction MAY summarize ordinary messages but MUST preserve requirements, locked decisions, active goal, project revision, task lineage, attachment references, unresolved failures, and evidence lineage.

### 82.3 Acceptance

Restarting the UI or supervisor and selecting Continue MUST reconstruct the same durable development state without re-asking settled requirements, dropping attachments, or losing accepted/rejected suggestions.

---

## 83. Change Intelligence Contract

**ContractId:** `CONTRACT.RUNTIME.CHANGE_INTELLIGENCE`
**Registry role:** authoritative definition of `CONTRACT.RUNTIME.CHANGE_INTELLIGENCE` (see §67.8)

### 83.1 Atomic mutation reporting unit

The canonical atomic reporting unit is:

```text
MutationReportUnit = committed ConstructionTransaction
```

One canonical object model governs change intelligence:

> **Schema projection:** `ChangeReportRecord` is defined in `nirman-schemas.md` §1.74. Owner: BS §83.1.

`projectId` names the owning project. `projectRevisionBefore` is the owning `ConstructionTransaction`'s base revision, recorded on the reporting unit so a report can be read without reopening its transaction; it equals the nested report's `projectRevisionBefore`. `projectRevisionAfter` is the authoritative committed project revision represented by this `ChangeReportRecord`; it equals the owning `ConstructionTransaction`'s committed revision and the nested report's `projectRevisionAfter`. `ChangeImpactReport` is the COMPLETE immutable projection.

Clarification of commit and projection lifecycle:
```text
ConstructionTransaction commits first.
ChangeReportRecord may temporarily be INCOMPLETE.
Recovery reconstructs the report.
Projector failure never rolls back the committed transaction.
```

Every committed `ConstructionTransaction` MUST produce one revision-bound `ChangeReportRecord` and associated `ChangeImpactReport` (CLAUSE.CHANGE.EXACTLY_ONE_REPORT). The `ConstructionTransaction` is the canonical `MutationReportUnit`. Individual file writes, scratch edits, intermediate worker patches, and rollbacks within a transaction do NOT produce isolated partial reports. Aborted or rolled-back transactions record recovery/failure evidence under `ConstructionTransaction` and do not produce completed change impact reports.

> **Schema projection:** `ChangeImpactReport` is defined in `nirman-schemas.md` §1.75. Owner: BS §83.1.

`changed` MUST identify the actual mutation. `causeType` and `causeId` identify the single authoritative causal source of the mutation — the requirement, goal, directive, repair cause, or approved action — and `why` is a projection rendered from that typed source; it is never free prose with independent content.

`files` MUST contain actual changed paths. `runtimeEffects` MUST identify affected runtime behavior. `testsAffected` MUST identify impacted validation. `previewAffected` MUST identify affected preview surfaces. `evidenceInvalidated` MUST contain dependency-invalidated evidence. `verified` MUST contain only authoritative verification results.

Every field in `ChangeImpactReport` is derived from an authoritative source. `projectionStatus` is immutable and informational; `ChangeReportRecord.status` is the authoritative lifecycle state. `recommendedNextStep` is advisory only. The projector MUST NOT invent facts or fabricate missing values.

### 83.2 Failure and reconstruction semantics

Projector failure MUST NOT fail or roll back the committed parent `ConstructionTransaction` (CLAUSE.CHANGE.PROJECTOR_ISOLATION).

When report projection fails:
```text
Mutation committed (ConstructionTransaction committed)
        ↓
Change report generation failed
        ↓
ChangeReportRecord created with status: INCOMPLETE (report: null)
        ↓
Recovery job reconstructs report
        ↓
ChangeReportRecord updated with status: COMPLETE (report: ChangeImpactReport)
```

1. The parent `ConstructionTransaction` remains durably committed in SQLite.
2. A `ChangeReportRecord` is written to `ChangeIntelligenceStore` with `status: INCOMPLETE`, `report: null`, and failure diagnostics.
3. `RecoveryAuthority` schedules an asynchronous `ChangeIntelligenceRecoveryJob` to reconstruct the complete `ChangeImpactReport` from durable transaction, impact analysis, preview, and validation records. The `ChangeIntelligenceRecoveryJob` is a `RecoveryAuthority`-owned reconstruction job — a durable, idempotent unit of recovery work keyed by `transactionId`, not a component, authority, or service with decision rights of its own. It commits only through `RecoveryAuthority` (§21 "Recovery authority").
4. The projector MUST NOT fabricate missing values (CLAUSE.CHANGE.DERIVED_NOT_FABRICATED). Missing transaction state, inconsistent revision identity, incomplete impact data, unavailable validation results, preview identity mismatch, or evidence state disagreement produces a typed incomplete report. If authoritative state cannot be reconciled, `ChangeReportRecord.status` is set to `UNRESOLVED`.
5. A report cannot claim completion or support goal completion while its `ChangeReportRecord` is in `INCOMPLETE` or `UNRESOLVED` state.

The exactly-one invariant holds across crashes. The `ChangeReportRecord` obligation is coupled to the durable commit: a committed `ConstructionTransaction` and its initial `ChangeReportRecord` obligation MUST become durable atomically, so no committed transaction can exist without its record obligation. After restart, recovery MUST discover any committed transaction lacking its `ChangeReportRecord` and create exactly one `INCOMPLETE` record idempotently; duplicate records for the same `transactionId` are forbidden.

### 83.3 Presentation contract

The authoritative `ChangeImpactReport` projects into the WinUI 3 presentation client across Calm, Inspect, and Developer modes (see §45.1 and TA §55):

```text
Change summary
Why
Files
Runtime impact
Tests
Preview
Evidence invalidated
Verified
Next action
```

The presentation client displays these structured dimensions with clickable file diffs, preview surface status, and evidence links. The client MUST NOT infer mutation facts from model prose.

### 83.4 Acceptance

Every committed `ConstructionTransaction` exposes exactly one durable `ChangeReportRecord`. The record may initially be `INCOMPLETE` or become `UNRESOLVED` during recovery. The owning task may claim completion only when the record is `COMPLETE` and its `ChangeImpactReport` passes all declared validity checks. A report referencing stale revision state, nonexistent files, unsupported verification, or missing invalidation relationships MUST be rejected.

---

## 84. Orchestration Wiring Matrix

### 84.1 Canonical pipeline (complete)

The Nirman autonomous runtime is one deterministic causal graph, not one
total-order execution sequence. §84.1 defines the mandatory causal spine and
its major branches; runtime traversal order is determined by TaskGraph,
lifecycle state, dependencies, validation requirements, recovery decisions,
and GoalContract completion predicates.

The mandatory causal spine is:

USER_REQUEST
→ REQUIREMENTS/GOAL_CONTRACT
→ CAPABILITY + TECHNOLOGY PLAN
→ ENVIRONMENT PREFLIGHT
→ CONTEXT ASSEMBLY + INTEGRITY GATE
→ REASONING CYCLE
→ PROVIDER REQUEST
→ PROVIDER STREAM / NORMALIZED RESPONSE
→ STRUCTURED REASONING SUMMARY
→ AGENT PROPOSAL
→ POLICY AUTHORIZATION
→ CONSTRUCTION TRANSACTION
→ CHECKPOINT
→ SOURCE VALIDATION
→ BUILD REQUEST
→ BUILD OBSERVATION
→ ARTIFACT VALIDATION
→ EMULATOR INSTALL
→ LAUNCH
→ RUNTIME OBSERVATION
→ INTERACTION/E2E VALIDATION
→ VISUAL/ACCESSIBILITY VALIDATION
→ FAILURE CLASSIFICATION
→ REPAIR/REPLAN/RECOVERY (DECIDE repair → ContextOrchestrator re-grounding → AgentReasoningEngine HYPOTHESIZE → DeepDeliberationRuntime causal escalation)
→ REBUILD
→ REVALIDATE
→ PREVIEW PROMOTION
→ PACKAGING/SIGNING GATES
→ EXPORT VERIFICATION
→ COMPLETION EVALUATION

Each arrow is a canonical executable boundary. No phase may be skipped, simulated, inferred from a later phase, or reported complete from model text.


Reconciliation, recovery, provider failure, worker replacement, checkpoint
restoration, evidence invalidation, preview synchronization, artifact export,
and delivery are graph branches governed by their owning contracts.

Export/delivery MUST NOT be treated as universally preceding or following
CompletionDecision. If export is a GoalContract requirement, its verified result
is a completion prerequisite; otherwise DeliveryState remains a separate
delivery concern.

```text
WinUI 3
  → SupervisorConnection
  → UICommandEnvelope
  → UICommandRegistry/schema validation
  → application use case
  → GoalInterpreter (TA §58.1)
  → normalized goal
  → requirements/frontier (ConstraintRegistry, TA §59.1; MemoryStore, TA §59.1)
  → AndroidConstructionContract (BS §42.1)
  → preflight (PreflightService, TA §53.2)
  → technology plan (AndroidTechnologyResolver, technical architecture §73.2)
  → compiled TaskGraph (TaskGraphCompiler, TA §58.1)
  → dependency analysis (TaskScheduler, TA §7.1)
  → worker selection (SwarmPlanner, BS §52.6)
  → lease (WorkspaceLeaseManager, technical architecture §58.7)
  → WorkerRuntime → NirmanWorker.exe launch-token handshake → WorkerConnection
  → WorkerConnection → ContextOrchestrator → ContextPackage
  → ContextPackage → ModelGateway → ProviderAdapter/provider
  → provider response → ModelGateway → normalized response → WorkerConnection
  → WorkerConnection → AgentReasoningEngine (BS §66, TA §71)
  → deliberation at HYPOTHESIZE/STRATEGIZE (DeepDeliberationRuntime, BS §68, TA §72)
  → [optional read-only observation] → ToolBroker (TA §58.16) → EvidenceRecord → HypothesisEvaluator
  → ReasoningArtifact (BS §66.2, with selectionBasis) → AgentExecutionKernel (TA §58)
  → proposal (Schema-validated, TA §58.3)
  → authorization (PolicyAuthority, BS §23.7)
  → CapabilityBroker → tool execution (ToolBroker, TA §58.16)
  → authorized mutation → ConstructionTransaction → Checkpoint → validation/evidence
  → observation (AndroidDeviceAdapter, technical architecture §73.12)
  → observation → EvidenceRecord → dependency/freshness validation → EvidenceAuthority
  → state update (AgentLoopReducer, TA §58.2)
  → progress evaluation (ProgressEvaluator, TA §58.1)
  → next-node scheduling (TaskScheduler, TA §7.1)
  → reconciliation (Reconciliation Worker, TA §6.5)
  → build (AndroidBuildAdapter, technical architecture §73.13)
  → artifact (ArtifactAuthority, TA §44.1)
  → emulator install (Emulator Driver Worker, TA §6.5)
  → launch (AndroidDeviceAdapter, technical architecture §73.12)
  → Android emulator → RenderTransport → stamped frame → shared-memory ring → FrameNotice → PreviewHost → SwapChainPanel
  → Preview UI input → SupervisorConnection → PreviewCoordinator → AndroidDeviceAdapter → emulator → resulting stamped frame
  → ScreenGraph/ScreenModel (TA §62.1, TA §74.2)
  → E2E validation (ValidationPlanner, BS §52.10)
  → visual validation (Visual QA Worker, TA §6.5)
  → evidence validation/promotion (EvidenceAuthority, TA §23.3)
  → PreviewRevision promotion (PreviewPromotionGate, technical architecture §73.5.1)
  → artifact → Signing/validation gates
  → ExportVerificationRecord
  → approved local destination
  → destination hash/identity verification
  → EvidenceAuthority → CompletionDecision (build spec §5.7.7)
```

### 84.1.1 Closed-world deliberation traversal resolution

The deliberation arrows in §84.1 are existing mediated traversals, not four
new contracts, a side loop, a lifecycle state, or an authority. A literal
`IntegrationBoundaryContract.boundaryId` remains the runtime UUID defined by
`IntegrationBoundaryContract` (SCHEMAS §1.36). Its static canonical binding is
the already-defined `sourceEntityRef`, `destinationEntityRef`, and
`operationRef` shown below; this matrix therefore does not mint opaque static
boundary IDs or alter the boundary schema. Each physical boundary in a row
still creates its own `OrchestrationWiringMatrix` instance at runtime (§84.3).

| Edge | Producer | Consumer | `boundaryId` binding (existing identity) | Schema | Authority | Persistence | Lifecycle, cancellation, restart, and recovery | Invalidation and evidence | Test identity |
|---|---|---|---|---|---|---|---|---|---|
| Deliberation → Context assembly | `DeepDeliberationRuntime` in `NirmanWorker.exe` | `ContextOrchestrator` in the supervisor | Runtime `IntegrationBoundaryContract` for `WorkerConnection.MODEL_CALL`: `DeepDeliberationRuntime` → `ContextOrchestrator` | `WorkerConnection` (SCHEMAS §2.90), `ContextPackage` (SCHEMAS §1.16), `ModelRequest` (SCHEMAS §2.20), `DeliberationSession` (SCHEMAS §2.62) | `ContextOrchestrator` performs the integrity gate; `LifecycleAuthority` remains the only state committer | The context manifest is emitted to the execution ledger; `DeliberationContinuationManager` checkpoints the session at the pass boundary | Existing TA §71.4 `HYPOTHESIZE`/`STRATEGIZE` only; `CANCEL` preserves the checkpoint; restart reassembles from the ledger; stale context invokes `RegroundingService` | Goal, project, plan, or evidence revision mismatch invalidates the package; context-integrity and recall-probe observations are `EvidenceRecord`s | `TEST-ORCH-WIRING-001` BF; `TEST-MEM-001`; `TEST-DEL-001`; `EV-MEM-001`; `EV-DEL-001` |
| Deliberation → delegated worker | `DeepDeliberationRuntime` | `AgentExecutionKernel`; `WorkerRuntime` only after an admitted delegation | Runtime `IntegrationBoundaryContract` for `WorkerConnection.REASONING_ARTIFACT` or `WorkerConnection.DELIBERATION_RECORD`, followed by existing `CapabilityInvocation` and `DelegationGrant`; there is no direct deliberation → worker boundary | `ReasoningArtifact` (SCHEMAS §1.27), `DeliberationRecord` (SCHEMAS §1.33), `CapabilityInvocation` (SCHEMAS §1.30), `DelegationGrant` (SCHEMAS §1.31), `WorkerConnection` | `PolicyAuthority` admits execution; `DelegationManager` enforces ceilings; `LifecycleAuthority` commits state | The supervisor ledger stores the artifact, record, invocation, grant, `AgentLoopRecord`, and durable coordination messages | Existing `SELECT` → `AUTHORIZE` → `DELEGATE` path; parent-grant revocation cascades cancellation; durable coordination recovery reconciles or replaces a worker from its checkpoint | A stale plan, lease, premise, evidence, or worker message is rejected or reconciled before dispatch; invocation/result evidence is bound through `EvidenceRecord` | `TEST-ORCH-WIRING-001` BG; `TEST-RSN-001`; `TEST-DEL-001`; `EV-RSN-001`; `EV-DEL-001` |
| Diagnostics → Deliberation | `EvidenceAcquisitionPlanner` through `ToolBroker` for a read-only diagnostic | `EvidenceAuthority`, then `DeepDeliberationRuntime` through re-grounded `CYCLE_INPUT` | Runtime `IntegrationBoundaryContract` for the admitted `ToolBroker` operation and for `WorkerConnection.CYCLE_INPUT`; each is a separate physical traversal | `EvidenceRecord` (SCHEMAS §2.19), `ContextPackage`, `DeliberationSession`, `WorkerConnection` | `PolicyAuthority` admits the tool operation; `EvidenceAuthority` admits and invalidates the resulting evidence | The diagnostic observation is an immutable `EvidenceRecord`; the next session/context revision is checkpointed in the ledger | Existing `HYPOTHESIZE`/`STRATEGIZE` pass loop; `CANCEL` preserves durable evidence and session state; restart rehydrates both; recovery re-acquires or re-grounds rather than guessing | Evidence dependencies invalidate on their declared source, revision, device, toolchain, policy, or checkpoint change; an invalid observation cannot support sufficiency | `TEST-ORCH-WIRING-001` BH; `TEST-DEL-001`; `EV-GEN-001`; `EV-DEL-001` |
| Deliberation → goal execution | `DeepDeliberationRuntime` via `AgentReasoningEngine` | `AgentExecutionKernel`; execution proceeds only after authorization | Runtime `IntegrationBoundaryContract` for `WorkerConnection.REASONING_ARTIFACT`, then the existing `AgentProposal`/`PROPOSAL` boundary to the kernel; no deliberation pass reaches execution directly | `ReasoningArtifact`, `AgentProposal` (SCHEMAS §2.43), `CapabilityInvocation`, `WorkerConnection` | `PolicyAuthority` is the execution gate; `ToolBroker` is the executor; `LifecycleAuthority` commits the resulting lifecycle transition | `ReasoningArtifact`, `AgentProposal`, `CapabilityInvocation`, `AgentLoopRecord`, checkpoint, and resulting evidence are durably committed by their existing owners | Existing TA §71.4 `HYPOTHESIZE`/`STRATEGIZE` → `SELECT` → `AUTHORIZE` path; cancellation propagates from the kernel; restart reconstructs the loop from ledger/checkpoint; recovery returns to the existing reasoning or recovery path | `selectionBasis` and the resulting proposal cite evidence; stale context, denied policy, failed validation, or invalidated evidence returns the flow to the existing re-grounding, strategy, or recovery path | `TEST-ORCH-WIRING-001` BI; `TEST-RSN-001`; `TEST-DEL-001`; `EV-RSN-001`; `EV-DEL-001` |

The closed state machines remain authoritative: deep deliberation is an
execution/reasoning condition at `HYPOTHESIZE` and `STRATEGIZE`, not a new
`DELIBERATING` task, session, or cycle state. A new delta schema, exploration
task, or trigger event would duplicate the records and causal operations above
unless a future closed-world audit proves an existing row cannot carry the
required behavior.

### 84.2 OrchestrationWiringMatrix schema

> **Schema projection:** `OrchestrationWiringMatrix` is defined in `nirman-schemas.md` §2.98. Owner: BS §84. Contract: `CONTRACT.RUNTIME.INTEGRATION_BOUNDARY`.

Every executable cross-component edge in the canonical pipeline is represented
by its registered IntegrationBoundaryContract and, when traversed at runtime,
by an OrchestrationWiringMatrix instance. Internal transformations wholly
contained within one component are not separate integration boundaries.

Runtime instance identity is distinct from static boundary definition: `IntegrationBoundaryContract` defines the boundary; `OrchestrationWiringMatrix` records one runtime traversal of that boundary.

### 84.3 Boundary rules

Every executable cross-component boundary MUST have exactly one canonical
`IntegrationBoundaryContract`.

Every runtime traversal of that boundary MUST create exactly one
`OrchestrationWiringMatrix` instance with a unique `wiringId`.

A boundary MAY have zero, one, or many runtime traversals over its lifetime.
A wiring instance MUST NOT represent more than one traversal.

Every wiring instance MUST reference exactly one `boundaryId`, and every
`boundaryId` MUST resolve to exactly one `IntegrationBoundaryContract`.

Every row MUST reference exactly one `IntegrationBoundaryContract`.
Every referenced schema, authority, adapter, policy, and transition MUST resolve
to one canonical definition.
No component may communicate around a registered boundary.

Completion evaluation is itself a scheduled deterministic kernel operation. No
mutation may begin while completion is being evaluated against an older
revision.

A retry/recovery operation preserves the original `correlationId` and chains
via `causationId`. Retries must not create a new unrelated causal chain.

Every executable cross-component boundary MUST be:
- schema-validated against its declared input/output schemas;
- revision-bound where the participating state is revisioned;
- correlation- and causation-traceable;
- authority-checked by its declared authority;
- governed by its declared lifecycle, timeout, cancellation, retry, duplicate,
  stale, restart, and recovery policies;
- evidence-producing when its contract declares an evidence requirement;
- deterministic in its authoritative state transition for equivalent observed
  inputs, while preserving externally nondeterministic observations verbatim;
- integration-boundary-complete: boundaryId resolves exactly one
  IntegrationBoundaryContract.

### 84.4 M124 certification

M124 (milestone document) delivers the `OrchestrationWiringMatrix` schema and one adversarial fixture (`TEST-ORCH-WIRING-001`) proving the entire pipeline end-to-end, including: worker replacement, conflict, failed build, emulator restart, stale frame, recovery, revalidation, final completion, provider/model failure, stale ContextPackage, skill/capability mediation, WorkerConnection fencing, model-call cancellation, checkpoint invalidation, evidence invalidation, RenderTransport frame loss/reordering, UI snapshot/replay gap, preview input causality, artifact export/verification, policy change during execution, and integration-boundary version incompatibility.

---



## References

[1]: https://learn.microsoft.com/en-us/windows/apps/winui/ "WinUI 3 Documentation"
[2]: https://developer.android.com/kotlin "Android Kotlin Documentation"
[3]: https://developer.android.com/jetpack/compose "Jetpack Compose Documentation"
[4]: https://developer.android.com/guide/topics/ui "Android Views Documentation"
[5]: https://developer.android.com/ndk/guides "Android NDK Documentation"
[6]: https://git-scm.com/doc "Git Documentation"

---

**Document owner:** Nirman product team  
**Recommended application name:** Nirman  
**Recommended first release:** Windows desktop application for local Android application generation, Nirman-managed local Android emulator preview, testing, repair, packaging, and APK export
