# Nirman Glossary

> Reference only (ADR-220). Each entry is one sentence of orientation followed by the section that defines the term; the definition lives there, not here. This document holds no authority: it cannot create, weaken, or reinterpret a contract, and a conflict between an entry and its cited section is resolved by the section. Entries are alphabetical within each group. Citations use the repository's qualifiers: `BS §` = `nirman-build-spec.md`, `TA §` = `nirman-technical-architecture.md`, `SCHEMAS §` = `nirman-schemas.md`, `Mnn` = a milestone block in `nirman-milestones.md`, `ADR-nnn` = a record in `nirman-adrs.md`.

## 1. Product and scope

**Android-only target** — Every generated application targets Android alone; `Project.targetPlatforms` is invariantly `["android"]` and the rule is machine-checked. — BS §5; ADR-180.

**Embedded emulator preview** — The generated app renders inside Nirman's own window through a Nirman-managed local Android emulator (the Google Android Emulator, provisioned by Nirman on first launch, never bundled or built by Nirman); no physical device plays any role. — BS §69; TA §10; TA §49.4; ADR-221.

**Nirman** — A Windows desktop application that autonomously plans, builds, previews, tests, repairs, packages, and exports Android applications from product intent using external user-configured AI providers. — BS §1.

**Nirman.exe** — The C#/.NET WinUI 3 user-facing process; a presentation-only projection client of the control plane. — TA §57; ADR-108; ADR-201.

**NirmanSupervisor.exe** — The Rust/Tokio control-plane process that owns durable truth, process supervision, worker leases, checkpoints, recovery, evidence, and preview and artifact promotion. — TA §57; ADR-111.

**NirmanWorker.exe** — The Rust reasoning host the supervisor spawns once per worker lease: an AppContainer process in its own Job Object with no authority, credential, file, socket, or child, whose only input and output is its `WorkerConnection`. — TA §3.5; TA §57.11; ADR-222.

**SupervisorConnection** — The authenticated named-pipe channel through which `Nirman.exe` talks to `NirmanSupervisor.exe`. — TA §14; TA §57.3; SCHEMAS §2.135; ADR-117.

**ProviderRequestProvenance** — The durable metadata-only record for one logical provider request across attempts, with context, prompt-contract, model, adapter, response, retention, and validation lineage but no credentials, private reasoning, or unnecessary raw payload. — TA §24.4; SCHEMAS §2.130.

**ProviderRequestAttempt** — One externally issued attempt under a logical provider request, linked to its own `ExternalEffectRecord`, model events, provider IDs, and usage records. — TA §24.6; SCHEMAS §2.131.

**WorkerConnection** — The per-lease authenticated named pipe between the supervisor's `WorkerRuntime` and one `NirmanWorker.exe`, carrying the canonical eleven control kinds (`HEARTBEAT`, `CANCEL`, `CANCEL_ACK`, `PAUSE`, `RESUME`, `FENCE`, `REPLACE`, `PLAN_SUPERSEDED`, `RECONCILE`, `RECOVER`, `CLOSE`) plus `MODEL_CALL`, `PROPOSAL`, results, artifacts, and cancellation. Defines `workerMessageKinds`, `supervisorMessageKinds`, and `controlMessageKinds` enums. — TA §57.11; SCHEMAS §2.90; ADR-222; ADR-263.

## 2. Registries and document machinery

**ADR (architecture decision record)** — An accepted, numbered decision with rationale, consequences, and (from ADR-140) the contracts it locks; records live in `nirman-adrs.md`, the writing process in `nirman-decisions.md`. — ADR-220; `nirman-decisions.md`.

**CanonicalSchemaRegistry** — The single list of registered schema identities; owned by TA §36.1 and held as the list block at SCHEMAS §3.1. — TA §36.1; SCHEMAS §3.1; ADR-189.

**Capability registry** — The table of capability identifiers (`CAP.ANDROID.GENERATE` and its peers) with their required contracts, test identity, evidence identity, and status. — BS §5.7.

**ClauseId / Clause Registry** — A stable identifier for one normative clause, with its owning contract, authority section, value, and seal state. — BS §67.12.

**Component and authority registry** — The TA §57.12 table that gives every authority and every cross-document component name its kind, crate, owned decisions, committed records, and defining section; alias rows name the owner they stand for and carry no crate. — TA §57.12; ADR-223.

**ConstructionRequirement** — The canonical settled construction requirement admitted and stored by `ConstraintRegistry`, carrying stable identity, monotonic requirement revision, applicable contract revisions, source/derivation lineage, acceptance criteria, and supersession state. — BS §42.1; SCHEMAS §1.81.

**LockedDecision** — The canonical settled decision admitted, revisioned, superseded, and stored by `ConstraintRegistry`; conversation proposals and semantic-memory projections do not own its authority. — BS §42.1; TA §59.1; SCHEMAS §1.82.

**ConstraintRegistry** — The sole authority that admits and stores canonical construction requirements and settled locked decisions; consumers reference its identities rather than creating competing requirement records. — BS §42.1; TA §59.1.

**ContractId / Contract Authority Registry** — A stable identifier for one normative contract with exactly one authoritative section; every other section that addresses it is a declared extension. The `ContractId` values are registered in the BS §67.8 Contract Authority Registry, whose rules are stated in BS §67.7. — BS §67.7; BS §67.8.

**Documentation certification** — Retired with ADR-269 (the verifier is archived under `attic/`). Historically, the terminal status of `tools/verify_contract_graph.py`: `FAIL`, `DOCUMENTATION_CERTIFIED_WITH_RUNTIME_SOURCE_SKIPS`, or `DOCUMENTATION_CERTIFIED`; never a runtime or completion claim. — BS §67.6; BS §67.11; TA §74.5.

**ExtensionDeclaration** — The block a section carries when it adds clauses, schemas, components, or verification to a contract it does not own. — BS §67.7; BS §67.13; SCHEMAS §1.32.

**INDEX.md** — Navigation generated by the verifier (`--emit-index`) while that verifier was active (ADR-220); frozen generated reference since ADR-269, so it may lag the documents it indexes. It holds no authority. — ADR-220; ADR-269.

**Machine-answerable by default** — The ADR-225 presumption that every situation the autonomous emulator loop reaches is answered by the runtime — perception, scenario synthesis, device hygiene and dialogs, golden snapshots, answer-or-proceed, contract doubles, repair patterns, single-writer shared surfaces, and the preview device rule — so that a `USER_REQUIRED` decision must record the automatic paths that did not apply. — BS §69.10; BS §69.11; ADR-225.

**Owner line** — The `**Owner:** … · **Contract:** … · **Projected at:** …` line above every block in `nirman-schemas.md`; the block inherits the precedence of the owner section it names. — ADR-220; `nirman-schemas.md` introduction.

**Schema projection** — The block-quote line that stands where a schema fence used to be and names the schema, its `nirman-schemas.md` section, and its owner section. — ADR-220.

**ScreenModel / ScreenGraph** — The text-native perception channel of the autonomous loop: a normalized, fingerprinted element list derived from the running application's UI hierarchy, and the bounded exploration graph built from it, from which `ScenarioSynthesizer` derives scenarios so no validation waits for a human author. — TA §74.2; TA §62.1; ADR-225.

**Twelve-edge resolution table** — The per-capability traceability row resolving capability, requirement, build-spec contract, architecture, schema/state machine, authority, persistence, failure/recovery, ADR, milestone, acceptance test, and evidence in both traversal directions. — BS §67.4; BS §67.15.

## 3. Lifecycle and state vocabularies

**AssuranceState** — The observation-strength vocabulary (`UNKNOWN` … `VERIFIED` and beyond) kept separate from maturity and lifecycle. — BS §5.7.2.

**Capability status (BS §5.6)** — The explanatory glossary label for the derived capability status (`SUPPORTED`, `SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS`, `DEGRADED`, `USER_REQUIRED`, `UNAVAILABLE`, `PLANNED`) computed from maturity and operational inputs, never asserted directly. — BS §5.6; BS §5.7.1.

**CapabilityMaturity** — The explanatory name for the `SPECIFIED | IMPLEMENTED | VERIFIED | CERTIFIED | …` vocabulary; a capability is never promoted without runtime evidence. — BS §5.7.2.

**CompletionState / CompletionDecision** — The recorded outcome of the completion predicate, including `NOT_COMPLETE`; certification is not completion. — BS §5.7.2; BS §5.7.7; TA §36.4.

**DeliveryAttemptPolicy** — Node-owned transport redelivery bound (default 3, range 1–8) that governs `WorkerMessage` retry on the wire; independent of `recoveryAttemptPolicy` and does not increment `TaskNode.attemptCount`. Defined in `TaskNode` schema field `deliveryAttemptPolicy`. — SCHEMAS §1.60; ADR-263.

**DeliveryState** — The export lifecycle from `NOT_REQUESTED` to an exported, provenance-complete artifact. — BS §5.7.2.

**DependencySemantics** — The `TaskGraph` field keyed by `toPhase`; exactly one entry per dependent phase with incoming graph dependencies. Values: `ALL` (every incoming dependency must satisfy), `ANY` (one must satisfy), `QUORUM` (`quorumCount` must satisfy), each with `failurePolicy` of `HARD` (blocks), `SOFT` (records without blocking), or `INDEPENDENT` (never blocks). Graph-level semantics are not reinterpreted by node-level `joinPolicy`/`dependencyFailurePolicy`; `OPTIONAL` is node-level only. Defined in `TaskGraph` schema field `dependencySemantics`. — SCHEMAS §1.58; ADR-263.

**IntegrationState** — The operationality vocabulary of an external integration (`NOT_REQUIRED` … `BLOCKED`), aggregated in `IntegrationOperationality`. — BS §5.7.2; SCHEMAS §2.72.

**ProductLifecycleState** — The authoritative session lifecycle enum, mapped name by name to the TA §36.2 state machine. — BS §5.7.2; BS §33.2; TA §36.2.

**Retrieval modes** — The six normative retrieval modes of BS §19.1 — `EXACT`, `SEMANTIC`, `TEMPORAL`, `STRUCTURED_MEMORY`, `LARGE_CONTEXT`, `COMPACTED` — which are the *selection* axis, distinct from the TA §59.3 fidelity ladder (`EXACT → STRUCTURAL → SEMANTIC → SUMMARY`), which is the *representation* axis; `EXACT` and `SEMANTIC` name different things on the two axes, and lexical candidate discovery is a `ProjectIndex` substrate operation, never a seventh mode. — BS §19.1; TA §47.6.

**ReproducibilityLevel** — The vocabulary that grades how repeatable a build or validation is; named as its own field on the evidence contracts. — BS §5.7.2; TA §36.4.

**SessionProviderMode** — The vocabulary for the availability of Nirman's external provider-backed model path: `PLANNING_ONLY`, `PROVIDER_CONFIGURED`, `PROVIDER_VALIDATED`, `OFFLINE`; it has no local-model fallback. — BS §5.7.2; TA §41.

**SigningState** — The signing lifecycle of a build output, from `NOT_REQUIRED` and `UNSIGNED_DEBUG` upward. — BS §5.7.2.

## 4. Runtime records

**AndroidCapabilityProfile** — The internal capability-profile identity (`profileId`, toolchain lock, device matrix, evidence and fixture identities, derived status). — BS §5.7.1; SCHEMAS §1.1.

**AndroidArtifactInspectionRecord** — The canonical content-inspection evidence record binding package coordinates, signing identity, archive digests, native library and permission inventories, and security policy checks before artifact promotion or export. — TA §74.3; SCHEMAS §2.133; ADR-259.

**AndroidConstructionContract** — The canonical contract that binds a construction session's intent, technology plan, and acceptance to one revision. — BS §42; BS §80.5.3; SCHEMAS §1.54; ADR-158.

**AndroidTechnologyPlan** — The record that resolves a session to one technology composition and toolchain lock through exactly one registered `AndroidTechnologyAdapter`. — BS §80.5.1; TA §10.5; SCHEMAS §1.48.

**AttentionReliabilityProfile** — The per-model measurement of how reliably a provider attends to placed context (`reliableLiteralSpanTokens`, `attendabilityMap`, recall probes). — BS §53.11; TA §19.2; SCHEMAS §1.18; ADR-219.

**AutonomousAndroidSession** — The end-to-end session record from user goal to completion state and provider mode. — BS §29; TA §34; SCHEMAS §1.14.

**BackgroundContinuityRecord / ContinuityDimensions** — The canonical record of the background continuity state machine (`ACTIVE_BACKGROUND`, `UI_DISCONNECTED`, `HOST_SUSPENDED`, …). — BS §77; TA §82; SCHEMAS §1.45; ADR-202.

**CandidateBranch** — A speculative candidate revision explored by the speculation runtime and promoted only with recorded lineage. — BS §65; TA §88; SCHEMAS §1.26.

**ChangeReportRecord / ChangeImpactReport** — Exactly one durable report record per committed transaction and the typed impact projection it exposes. — BS §83; TA §87; SCHEMAS §1.74.

**Checkpoint** — The one canonical checkpoint record with `FILE` and `TASK` tiers, validity, and known-good marking; TA §18 tiers are projections of it. — BS §11; TA §18; SCHEMAS §1.10.

**Content / ContentRevision / ContentRevisionDraft / ContentMutation** — The persisted product-content resource, its admitted revisions, and the draft-only proposal a mutation carries. — BS §81; TA §85; SCHEMAS §1.66; ADR-211.

**ContextPackage** — The placed, gated, and recall-verified context assembled for a provider request. — BS §53; TA §59; SCHEMAS §1.16.

**ContractDoubleScenario** — The typed record defining deterministic external-service simulation scenarios across 15 closed fault modes for integration boundary testing. — TA §74.1; SCHEMAS §2.132; ADR-258.

**Conversation / ConversationDecision / ConversationRequirement** — The durable development aggregate with revision-bound Continue semantics; `ConversationRequirement` is a proposal envelope whose admitted result references, but never replaces, the canonical `ConstructionRequirement`. — BS §82; TA §86; SCHEMAS §1.69; ADR-212.

**DeliberationRecord** — The record of a deep-deliberation pass; deliberation depth is adaptive and carries no fixed pass ceiling. — BS §68; TA §72; SCHEMAS §1.33; ADR-218.

**EvidenceRecord / EvidenceDependency** — The canonical evidence node with its identity and dependency fields, and the typed dependency whose invalidation cascades. — BS §5.7.4; BS §37; TA §23.3; SCHEMAS §2.19; SCHEMAS §2.30.

**ExportVerificationRecord** — The single export record (its `APKExportRecord` read-model view has no fields of its own) carrying delivery kind, destination policy, and signing lineage. — TA §74.3; SCHEMAS §2.74; BS §78.2; ADR-203.

**ExternalEffectRecord** — The record every external side effect writes, whose `reconciliationState` (`UNKNOWN → RECONCILING → RESOLVED`) forbids retrying an unconfirmed effect. — BS §5.7.6; TA §36.4; SCHEMAS §2.32.

**Frame-quality observation** — Revision-bound diagnostic evidence describing frame timing, drops, sequence continuity, visual freeze/blank conditions, and presentation-surface health without becoming preview truth. — TA §10.7; SCHEMAS §2.110; ADR-236.

**FrameStamp** — The 18-field volatile transport metadata identity stamped on each delivered frame (frame sequence, capture time, device/emulator/runtime identity, revision and state fingerprints, geometry); it is never durable evidence, never an event, and never a promotion input. — TA §10.7; SCHEMAS §2.137.

**IntegrationBoundaryContract** — The persisted envelope that identifies source, destination, adapter, authority, operation, and transaction domain for an integration boundary. — BS §70; TA §74; SCHEMAS §1.36.

**IntegrationOperationality** — The aggregated connectivity, authentication, availability, functional, and acceptance states of one integration. — BS §5.7.5; SCHEMAS §1.3.

**LaunchSession** — The first-class session identity of one application launch on the Nirman-managed local Android emulator, binding the preview revision, artifact, device session, and install/launch effect records; it carries no independent status lifecycle — launch state derives from `DeviceTransaction.observationState` and `PreviewRevision.previewAuthorityState`. — TA §10.7; SCHEMAS §2.136.

**PackagingProfile** — The canonical artifact and delivery policy (required APK, optionally declared AAB). — BS §5.7.3; SCHEMAS §1.2.

**PreflightReport** — The deterministic feasibility report `PreflightService` and `RiskAndFeasibilityEngine` produce before expensive generation begins, covering provider, toolchain, workspace, device, dependency, requirement, permission, signing, storage, and validation-capacity checks. — BS §47.2; TA §53.2; SCHEMAS §2.134.

**PreviewRevision** — The revision-bound record of every preview panel state, with the closed `previewMode` enumeration. — BS §69.4; TA §73; SCHEMAS §1.35.

**PreviewSyncEvent / PreviewProjection / PreviewProjectionReducer** — The durable preview events, the projection they reduce into, and the sole reducer; events apply by sequence and identity, not arrival time. — BS §71; TA §75; SCHEMAS §1.37.

**ProviderProfile / ReasoningCapabilityProfile** — The stored provider configuration (secret references only, never keys) and its discovered reasoning capability; `ProviderProfile` represents an external network-reachable AI provider only.; `maxReasoningTokens` is capability metadata, never a budget. — BS §80.5.5; TA §24.2; SCHEMAS §1.62; ADR-208.

**ReasoningArtifact / Hypothesis / CapabilityInvocation / DelegationGrant** — The records of the agent reasoning runtime: what was reasoned, hypothesised, invoked, and delegated under which grant. — BS §66; TA §71; SCHEMAS §1.27.

**RenderTransport / FrameNotice** — The supervisor-owned, per-emulator-session frame transport: loopback gRPC control channel, stamped frames in a shared-memory ring with drop-oldest backpressure, announced by volatile `FrameNotice` messages that are never logged or replayed (frames are pixels; `PreviewSyncEvent`s mark only stream-state changes), presented by PreviewHost on a `SwapChainPanel` and painted live only under a `CONNECTED` projection with a bound stamp. — TA §10.7; BS §71.1; SCHEMAS §2.89.

**SigningIdentityBinding** — The binding between a capability promotion and the signing identity that produced its evidence. — BS §5.7.9; SCHEMAS §1.5.

**SkillPackage / SkillInvocationRecord / SkillAdmission** — The explanatory names for a registered platform skill (ninety-two v1 bodies under `crates/nirman-skills/skills/`), its invocation record, and its fail-closed admission. — BS §23; BS §79.7; TA §19.1; SCHEMAS §1.12; M119.

**TaskContract / TaskGraph / WorkerMessage** — The declared contract every worker receives, the phased graph of task nodes, and the inter-worker message envelope. `WorkerMessage` carries durable delivery state `PERSISTED → DISPATCHED → ACKED | REJECTED | DEAD_LETTERED`, duplicate deduplication via immutable payload fingerprint, and durable quarantine fields `quarantineReason`/`quarantinedAt` (write-once, retained outside deletion). — TA §6; BS §80.5.4; SCHEMAS §2.1; SCHEMAS §1.58; SCHEMAS §1.13; ADR-263.

**ToolchainProvisioningManifest / ToolchainProvisioningRecord** — The pinned, signed component list Nirman downloads on first launch, and the evidence record of one provisioning run with its state, licence acceptance, hypervisor action, and readiness frame. — TA §49.4; SCHEMAS §2.87; SCHEMAS §2.88.

**WorkingSet** — The authoritative partition of session context into `requiredContext`, `activeContext`, `supportingContext`, `historicalContext`, `excludedContext`, `semanticAnchors`, `temporalAnchors`, and `evidenceAnchors`, identified by the `workingSetId` that `ContextPackage.workingSetId` references; `requiredContext` can never be evicted. — BS §53.5; SCHEMAS §1.17.

**UICommandEnvelope / UIResponseEnvelope / UIErrorEnvelope / ProjectionSnapshot** — The typed frontend–control-plane protocol: command, response, error, and snapshot-plus-event replay. — BS §76; TA §81; ADR-201.

## 5. Authorities, services, and runtime concepts

**AnalyticsSchemaGenerator** — The static analytics schema module synthesizing type-safe Kotlin sealed class event hierarchies and abstract dispatcher interfaces. — TA §73.17.7; BS §43.1.

**AndroidAccessibilityAuditor** — The static and dynamic accessibility verification module evaluating minimum 48dp touch targets, TalkBack contentDescription semantics, keyboard focus order, and color-blind safety. — TA §73.16.3; BS §43.1.

**AndroidAntiPatternDetector** — The static AST analysis service detecting prohibited Android and Jetpack Compose anti-patterns before commit. — TA §47.4; BS §23.4.

**AndroidAppObservabilityService** — The supervisor-owned, read-only aggregate query facade coordinating structured logging, in-app crash reporting, performance metrics, system tracing, debug diagnostics screens, and analytics event schemas across the generated application. — TA §73.17.1; BS §43.1.

**AndroidArchitectureReasoningService** — The static architectural what-if analysis service that traverses the `AndroidSymbolGraph` and `ImpactGraph` to compute a hypothetical impact surface (affected files, modules, tests, evidence) for a proposed architectural change before any `ConstructionTransaction` opens. Read-only and advisory; no authority, no AI-usage budget. — TA §47.5.2; BS §43.1.

**AndroidCircularDependencyDetector** — The graph analysis service detecting cycles across Gradle modules, dependency injection graphs, and database entity relationships. — TA §47.4; BS §23.4.

**AndroidCodeIntelligenceService** — The supervisor-owned, read-only aggregate service exposing a typed query interface over `AndroidSymbolGraph`, `SemanticCodeFingerprintEngine`, `EpisodicRepairPatternCatalog`, and the project `ImpactGraph` to the agent kernel and registered IPC command handlers. Routes all mutation proposals through `MutationBroker`; creates no second authority. — TA §47.5.1; BS §43.1.

**AndroidDataFlowAnalyzer** — The static analysis service computing intra-procedural control flow, lifecycle binding safety, and data-flow taint tracking across Android source files. — TA §47.4.

**AndroidDataIntelligenceService** — The supervisor-owned, read-only aggregate query facade unifying Room schema design, migration verification, query performance inspection, and offline-first synchronization planning. — TA §47.5.4; BS §43.1.

**AndroidDesignIntelligenceService** — The supervisor-owned, read-only aggregate query facade unifying design token compliance, visual layout hierarchy, mobile accessibility compliance, string externalization, and dark pattern prevention. — TA §73.16.1; BS §43.1.

**AndroidDomainKnowledgeCatalog** — The local offline repository of idiomatic Android architecture patterns, Room entity models, and state-machine workflows that assists requirements planning without user-facing templates. — TA §73.15.5; BS §69.2.

**AndroidGenerationIntelligenceService** — The supervisor-owned, read-only aggregate query facade unifying code generation pattern lookup, placeholder residue detection, syntactic truncation validation, and mock double leakage prevention. — TA §47.5.3; BS §43.1.

**AndroidIntegrationIntelligenceService** — The supervisor-owned, read-only aggregate query facade unifying API contract integrity, third-party integration analysis, webhook signature verification, and mobile authentication security. — TA §74.7.1; BS §43.1.

**AndroidPlatformTargetService** — The supervisor-owned, read-only aggregate query facade coordinating Android OS platform-specific generation, manifest permissions, Gradle configuration, shrinker rules, notification channels, deep links, and target SDK compliance. — TA §73.18.1; BS §43.1.

**AndroidPrivacyIntelligenceService** — The supervisor-owned, read-only aggregate query facade unifying Personal Identifiable Information (PII) classification, personal data flow tracking, data minimization checking, privacy policy generation, and open-source license notice composition. — TA §70.7.1; BS §43.1.

**AndroidThreatSketchSynthesizer** — The security modeling module that derives attack surface maps, trust boundaries, and negative E2E scenarios for security-sensitive archetypes. — TA §70.7.6.

**AndroidProductIntelligenceService** — The supervisor-owned, read-only aggregate query facade unifying requirement elicitation, spec formalization, spec-to-build traceability, and offline domain knowledge. — TA §73.15; BS §42.1.

**AndroidRepairIntelligenceService** — The supervisor-owned, read-only aggregate query facade unifying error intelligence, failure classification, proven repair pattern lookup, and recovery guidance. — TA §51.4; BS §42.4.

**AndroidRefactoringPipeline** — The supervisor-orchestrated offline AST refactoring engine for dead resource pruning, deprecated API migration, and Compose state hoisting normalization. — TA §47.4.

**AndroidSymbolGraph** — The deterministic multi-language AST symbol dependency and call graph spanning Kotlin, Java, and XML resource files. — TA §47.3.

**AndroidTechnologyAdapter** — The resolution-only adapter (six operations) through which a technology plan reaches a concrete `AndroidBuildAdapter` or `AndroidDeviceAdapter`; it performs no build, install, or observation work itself. — TA §73.10; TA §73.13.

**AndroidTestIntelligenceService** — The supervisor-owned, read-only aggregate query facade exposing on-demand test and coverage comprehension across test-to-code mapping, prioritized coverage gaps, untested branches, semantic test intent, assertion quality, flakiness detection, fixture tracing, mock boundaries, pyramid balance, and redundant test elimination. — TA §53.5.1; BS §47.5.

**ApiContractDriftDetector** — The static contract verification module comparing Android client network interfaces and DTOs against OpenAPI specifications to detect schema drift and breaking changes. — TA §74.7.2; BS §43.1.

**AppMetricsScaffolder** — The performance instrumentation module integrating AndroidX Metrics, JankStats frame rendering listeners, and startup latency markers. — TA §73.17.4; BS §43.1.

**ArchitectureDriftDetector** — The static AST analysis service detecting Clean Architecture layer boundary violations between UI, ViewModel, and Data layers. — TA §47.4; TA §53.6; BS §23.4.

**AssertionStrengthAnalyzer** — The static analysis module evaluating assertion density, presence, superficiality, and vacuity across test ASTs. — TA §53.5.6; BS §57.5.

**Attention placement / recall probes** — Placing context where the model measurably attends (`PlacementPlanner`) and verifying recall with runtime-known probes (`RecallProbeService`) instead of trusting model recall. — BS §53.11; TA §59; ADR-219.

**AuthFlowSecurityHardener** — The mobile security verification module auditing OAuth 2.0 PKCE implementation, thread-safe token refresh mutexes, Android Keystore encryption, and navigation route guards. — TA §74.7.4; BS §43.1.

**Authority hierarchy** — The fixed order of who may decide what during execution and recovery; consumers of an artifact form no authority edge. — TA §21; BS §67.7.

**Autonomous-build (the one mode)** — Nirman's only operating mode and only execution policy: the user states a goal, the runtime proceeds under per-action authority, and nothing pauses the loop except a user command or a safe terminal state. Former modes are worker roles; the former `Unattended / Full Autonomy` profile is this policy. — BS §23.3; BS §23.7; TA §16.2.1; ADR-226.

**Backtracking / two-tier checkpoints** — File-tier and task-tier restore points that let the runtime rewind without losing evidence lineage. — TA §18; BS §11.

**BlankScreenDetector** — The preview validation module evaluating frame luminescence, pixel entropy, and Compose semantics trees to detect blank, unrendered, or solid-color canvases. — TA §73.5.2; BS §56.6.

**BuildReproducibilityChecker** — The artifact verification module executing independent multi-pass clean builds to verify deterministic byte-for-byte and archive equality under `ArtifactAuthority`. — TA §83.4; BS §42.1.

**Canonical worker roles (twenty-one)** — The one role taxonomy: Primary Orchestrator, Repository Scout, Requirements Planner, Architecture Worker, UI Worker, Android Data and Integration Worker, Test and QA Worker, Debugging Worker, Security Worker, Visual QA Worker, Performance Worker, Documentation Worker, Release Worker, Reconciliation Worker, Emulator Driver Worker, Diagnostic Worker, Content Worker, Integration Double Worker, Critic Worker, Android Platform Worker, Backend & Service Engineering Worker. Nesting is three levels (worker → diagnostic child → probe child). — build spec §23.4; TA §6.5; ADR-049; ADR-227.

**CodeDuplicationDetector** — The AST clone detection service identifying duplicated Composable UI trees and business logic algorithms using structural fingerprints. — TA §47.4; BS §23.4.

**ConversationResolver** — The single authority that commits a conversation revision (also written `ConversationContinuationResolver`). — TA §86; BS §82.

**CoordinationTraceGraphView** — The WinUI 3 presentation view that renders multi-worker task graphs, message timelines, and lease lifecycles. — TA §55.8; BS §76.

**CrashPatternAnalyzer** — The runtime crash analysis service that correlates Logcat stack traces with source symbol anchors and episodic repair patterns. — TA §47.4; BS §28.2.

**CrashReportingScaffolder** — The crash reporting module integrating client-side UncaughtExceptionHandler hooks, persistent crash log caching in private storage, and optional crash dispatch adapters. — TA §73.17.3; BS §43.1.

**CoverageGapLocator** — The prioritized coverage gap locator synthesizing AST source-level instruction/method coverage, state-space transitions, and requirement gaps. — TA §53.5.3; BS §56.6.

**DarkPatternDetector** — The static analysis module detecting manipulative UX anti-patterns, pre-checked opt-in consent checkboxes, deceptive button contrast, and hidden subscription cancellation flows. — TA §73.16.5; BS §43.1.

**DataMinimizationChecker** — The static compliance module auditing detected PII and sensor access against the application's declared functional requirements to prevent over-collection. — TA §70.7.3; BS §43.1.

**DeadControlDetector** — The UI exploration module verifying that interactive Compose controls produce observable state transitions or feedback rather than behaving as inert elements. — TA §62.1.1; BS §56.6.

**DeepLinkIntentFilterGenerator** — The navigation and intent module generating manifest `<intent-filter>` declarations and Navigation Compose type-safe deep links. — TA §73.18.6; BS §43.1.

**Deep deliberation** — Adaptive multi-pass reasoning whose depth is decided by the runtime, never by a pass counter or an AI-usage budget. — BS §68; TA §72; ADR-218.

**DependencyIntelligenceService** — The supervisor-owned, read-only coordination facade exposing a unified typed query interface over `DependencyHealthService`, `DependencyResolver`, `SubstitutionDetector`, `SbomBuilder`, and `FindingDispositionStore` to the agent kernel and registered IPC command handlers. Routes all mutation proposals through `MutationBroker`; creates no second authority; `ProvenanceRecorder` remains the provenance gate inside `ArtifactAuthority`'s promotion. — TA §53.8.1; BS §58.3.

**DependencyVulnerabilityAutomerger** — The automated security upgrade coordinator resolving and verifying non-breaking patch updates for dependencies with known CVEs. — TA §73.18.8; BS §28.7.

**DocCodeMismatchDetector** — The documentation consistency service verifying KDoc and Javadoc tags against Tree-sitter AST declarations. — TA §47.4; TA §76.3.

**EpisodicRepairPatternCatalog** — The supervisor-owned catalog of validated, cross-session AST repair patterns indexed by compilation and runtime error signatures. — TA §47.4; TA §58.15.

**Evidence ledger / Task Ledger** — The SQLite execution ledger owned by `NirmanSupervisor.exe`; files are projections of it. — TA §23.3; TA §57.5; ADR-110.

**EvidenceFrontier** — The runtime's explicit record of the empirical state of every project claim, in six states (`VERIFIED`, `STALE`, `UNRESOLVED`, `CONTRADICTED`, `PREDICTED`, `REQUIRED_VALIDATION`); its state is owned by `EvidenceAuthority`, it is read by `EvidenceRetriever` and `WorkingSetPlanner`, and it drives frontier-first action selection. — BS §53.6; TA §59.1.

**FeatureUsageTracker** — The telemetry module scaffolding local feature adoption counters, first-use flags, and interaction frequency tracking via Jetpack DataStore. — TA §73.17.8; BS §43.1.

**FixtureDependencyTracer** — The test fixture dependency module mapping tests to shared fixtures, seed data, and test assets, and computing fixture change blast radius. — TA §53.5.8.

**FlakyTestSignatureDetector** — The static test analysis module detecting non-deterministic timing, unseeded randomness, unconfined coroutine dispatchers, and missing Compose synchronization anti-patterns before execution. — TA §53.5.7; BS §57.5.

**GradleConfigSynthesizer** — The build configuration module scaffolding and reconciling Kotlin DSL build.gradle.kts, settings.gradle.kts, and libs.versions.toml version catalogs. — TA §73.18.3; BS §43.1.

**ImpactGraph** — The supervisor-owned mutation-impact graph: the typed dependency graph over which affected files, compilation units, tests, and evidence are computed for a proposed or committed change, and from which `DependencyExpander` derives retrieval neighborhoods. Distinct from `RepositorySemanticGraph` (the context-facing structural projection) and `AndroidSymbolGraph` (the Android-language structural graph); it is not a repository index. — TA §47.5.1; TA §59.1; TA §85.4; BS §43.1; ADR-265.

**ImplicitRequirementMiner** — The requirement expansion module deterministically expanding high-level user goals into mandatory companion requirements for authentication, data listing, and transactional flows. — TA §73.15.1; BS §42.1.

**InAppDiagnosticsScaffolder** — The debug diagnostics module generating an in-app debug Compose health dashboard and ZIP/Share Intent diagnostic report exporter. — TA §73.17.6; BS §43.1.

**Lexical search** — Candidate discovery by matching query text — a literal, an identifier, or a pattern — against indexed source text, performed by `ProjectIndex`; the complement of structural traversal over the `RepositorySemanticGraph`, `AndroidSymbolGraph`, and `ImpactGraph`, which reaches code by following graph edges from an already-identified node. A lexical search needs a seed string and a structural traversal needs a seed node, which is why the TA §59.6 sequence uses both; it is a substrate operation and not one of the six normative retrieval modes. — TA §47.6; TA §59.2.

**Local certification** — `tools/verify.sh` / `tools/verify.ps1` running the foundation, Rust, host, fixture, and static gates are the authoritative gate; hosted CI is optional and never a certification authority. — ADR-204; ADR-269; M0.






**ManifestPermissionDeriver** — The static permission analysis module deriving required `<uses-permission>` tags and scaffolding modern ActivityResultContracts runtime permission flows from framework API calls. — TA §73.18.2; BS §43.1.

**LoopHeartbeat** — The ledger stamp every kernel transition writes so the supervisor can tell a moving loop from a merely live process; a `RUNNING` task without one inside the stall detection window is retired as `LOOP_HUNG` and re-leased. — BS §29.4; TA §57.4; SCHEMAS §1.78; ADR-226.

**MemoryLeakDetector** — The runtime heap analysis module evaluating memory growth and Activity retention across repeated orientation and navigation cycles. — TA §62.1.3; BS §56.3.

**MockAndStubBoundaryAnalyzer** — The static double analysis module verifying test double signatures, contract fidelity, over-mocking anti-patterns, and mock isolation in generated Android tests. — TA §53.5.9; BS §57.5.

**MockResidualDetector** — The production release integrity module verifying that mock doubles, in-memory repositories, and fake datasets do not leak into production source sets without explicit authorization. — TA §47.4; BS §43.1.

**NotificationChannelSetup** — The notification management module scaffolding Android 8.0+ NotificationChannel structures and Android 13+ POST_NOTIFICATIONS runtime permission flows. — TA §73.18.5; BS §43.1.

**OfflineSyncProtocolPlanner** — The persistence verification module validating offline-first sync architecture, reactive Flow repositories, WorkManager Outbox patterns, and conflict resolution policies. — TA §47.4; BS §43.1.

**OpenSourceNoticeComposer** — The license compliance module that consumes SBOM and resolved dependency metadata to generate in-app open-source notice files and Compose display surfaces. — TA §70.7.5; BS §43.1.

**OrchestrationWiringMatrix** — Runtime record describing one traversal of one canonical integration boundary, including causal identity, authority, persistence, state transitions, failure/recovery behavior, and invalidation semantics. — BS §84; SCHEMAS §2.98; TA §74.6.

**Performance intelligence** — Historical and live physical-resource measurements used by deterministic schedulers, recovery, validation ordering, and transport adaptation without granting authority or creating AI-usage budgets. — TA §7.2; BS §72; ADR-236.

**PersonaInferenceEngine** — The product intelligence module inferring target stakeholder personas, touch target ergonomics, and accessibility profiles from user intent. — TA §73.15.4; BS §69.2.

**PiiFieldClassifier** — The static analysis module scanning Room entity fields, Compose form inputs, and serialization DTOs to detect and categorize personal identifiable information. — TA §70.7.2; BS §43.1.

**PlaceholderResidueDetector** — The pre-commit static analysis module detecting unexpanded stub markers (TODO, FIXME, NotImplementedError, Lorem ipsum) in generated code and XML resources. — TA §47.4; BS §43.1.

**Planning-only mode / Offline Mode** — `PLANNING_ONLY` and `OFFLINE` describe absence or unavailability of the external provider-backed model path; deterministic local facilities continue to operate where their contracts permit, and no local model fallback exists. — BS §5.7.2; TA §41; ADR-262.

**PreviewCoordinator** — The service that owns preview promotion; `PreviewProjectionReducer` remains the sole projection reducer. — TA §50; TA §75.

**PrivacyPolicyGenerator** — The documentation synthesis module generating legally grounded privacy policies and Google Play Data Safety declaration responses from AST evidence. — TA §70.7.4; BS §43.1.

**ProjectReadmeSynthesizer** — The documentation engine synthesizing truthful, deterministic README.md files for exported Android projects. — TA §47.4; TA §76.3; BS §78.3.

**QueryPerformanceAnalyzer** — The static analysis module detecting N+1 queries in Room DAOs, recommending indices for multi-column queries, and verifying SQL parameter binding against SQL injection. — TA §47.4; BS §43.1.

**ReasoningTraceGraphView** — The interactive WinUI 3 deliberation DAG component visualizing hypotheses, evaluations, and evidence references without exposing raw chain-of-thought tokens. — TA §55.8.

**Recovery ladder** — The escalating problem-solving depth applied when work repeats or stalls; repetition feeds the ladder rather than raising a stop verdict. — TA §28; ADR-218.

**RedundantTestDetector** — The test suite optimization module identifying duplicate and subsumed test cases via AST structural fingerprints and execution path overlap. — TA §53.5.11; BS §57.5.

**RegenerationSafeZoneMarker** — The static boundary protection module that prevents autonomous agent mutation within user-declared protected code regions (`// nirman:protected-start`). — TA §47.4; BS §4.5, §43.2.

**RegulatoryComplianceAnalyzer** — The compliance audit module evaluating declared permissions, API targets, and data collection against Google Play policies and privacy regulations. — TA §73.15.6; BS §42.1.

**RoomSchemaMigrationAnalyzer** — The database evolution verifier statically diffing Room schema JSONs, validating migration paths, detecting destructive schema drops, and verifying foreign key integrity. — TA §47.4; BS §43.1.

**RepositorySemanticGraph** — The typed, queryable containment and dependency graph over the repository (Repository → Module → File → Symbol → Region → Exact source), updated incrementally on every workspace mutation; the structural projection that `SemanticRetriever` and `DependencyExpander` traverse. Distinct from `AndroidSymbolGraph` (the Android-language structural graph) and `ImpactGraph` (the mutation-impact graph), and it maintains no independent lexical index. — TA §59.2.

**RepairOscillationDetector** — The supervisor sentinel inside `WorkerAnomalyDetector` that detects cyclical patch regressions across transaction checkpoints and forces escalation on the recovery ladder. — TA §58.1.1; BS §42.4.

**RequirementConflictDetector** — The pre-construction contradiction detector identifying semantic and architectural conflicts across proposed requirements before code generation opens. — TA §73.15.2; BS §69.11.

**RequirementTestabilityScorer** — The requirement verification module statically evaluating observable post-conditions and testability of requirements on Android. — TA §73.15.3; BS §69.11.

**Resource integrity (`ResourceIntegrityAuthority`, also `ResourceGovernor`)** — The deterministic authority over physical host resources; AI usage is telemetry only. — BS §72; TA §77; ADR-217; ADR-218.

**Sandbox profiles** — Exactly five process-isolation profiles (trusted local, restricted process, high-risk restricted process, disposable/isolated, review-only) applied through native Windows isolation. These are the `profile.sandbox` concept of TA §16.2.2 and are distinct from the `profile.execution` concept of that section, which is a single PolicyAuthority approval policy. — BS §26.5; TA §9.1; TA §16.2.2.

**SecurityAuditGenerator** — The report synthesizer that composes `FindingDispositionStore` records, `SecurityRiskScore`, SBOM completeness, and `ArtifactProvenance` identity into a security audit report artifact attached to the artifact record before promotion. Read-only projection; `ProvenanceRecorder` remains the provenance gate inside `ArtifactAuthority`'s promotion. Part of the `AndroidSecurityIntelligenceService` service. — TA §70.1; TA §70.3; BS §58.2.

**SecurityRiskScorer** — The severity-weighted aggregation component that transforms `AppSecurityScanner` findings into a structured `SecurityRiskScore` (critical, high, medium, low counts; overall risk level; blocking status) bound to the artifact revision. Read-only projection; no authority over promotion. Part of the `AndroidSecurityIntelligenceService` aggregate. — TA §70.1; TA §70.3; BS §58.2.

**SemanticCodeFingerprintEngine** — The AST normalization service computing syntax-invariant structural hashes for semantic no-op elimination and repair indexing. — TA §47.4; BS §53.2.

**ShrinkerRuleGenerator** — The code shrinking module synthesizing and validating ProGuard/R8 consumer rules for serialization, Room entities, DAOs, and JNI preservation. — TA §73.18.4; BS §43.1.

**Speculation runtime** — Exploration of candidate branches implemented only by TA §88 under `CONTRACT.RUNTIME.SPECULATION`. — BS §65; TA §88.

**StartupRegressionTracker** — The performance analysis module measuring TTID and TTFD cold-start launch latency from Logcat and detecting startup latency regressions. — TA §62.1.2; BS §56.3.

**StructuredLoggingScaffolder** — The logging scaffolding module synthesizing structured Logcat wrappers, contextual tags, PII masking, and release R8 stripping rules. — TA §73.17.2; BS §43.1.

**StringExternalizationEngine** — The static localization module detecting hardcoded UI string literals, proposing extraction into strings.xml, enforcing RTL mirroring, and validating localized plurals. — TA §73.16.4; BS §43.1.

**SupervisorPreemptionProtocol** — The supervisor protocol that deterministically revokes worker leases, invalidates write capabilities, and preempts stalled or anomalous processes. — TA §58.11.2.

**TaskBatchingOptimizer** — The pre-dispatch clustering engine inside TaskGraphDispatcher that groups co-located workspace micro-mutations into atomic composite execution units. — TA §58.5.

**TargetApiDeadlineTracker** — The policy tracking module validating target SDK compliance against Google Play Store submission deadlines and flagging approaching deprecations. — TA §73.18.7; BS §43.1.

**TestIntentExtractor** — The deterministic inbound test parser extracting semantic behavioral intents from test declarations, annotations, and assertions. — TA §53.5.5.

**TestPyramidBalanceAnalyzer** — The structural analysis module computing test tier cardinality across Unit, Integration, and E2E Scenarios, and flagging inverted test pyramid anti-patterns. — TA §53.5.10.

**TestDataLeakageDetector** — The state isolation module verifying that synthetic seed data, mock tokens, and test fixtures do not survive teardown into persistent app storage. — TA §62.5.1; BS §56.4.

**TestToCodeMappingEngine** — The bi-directional mapping module resolving symbols to tests and tests to symbols across unit, instrumentation, and scenario tests. — TA §53.5.2.

**ThirdPartyIntegrationAnalyzer** — The integration verification module validating third-party SDK wrappers, credential storage boundaries, circuit breakers, and webhook HMAC signature checks. — TA §74.7.3; BS §43.1.

**ThreeWayAstMergeEngine** — The structural AST merge engine that reconciles concurrent user manual edits and autonomous agent code generation without broad file overwrites. — TA §47.4; BS §4.5; ADR-251.

**TracingInstrumentationScaffolder** — The system tracing module instrumenting AndroidX Tracing, Perfetto trace sections, and Compose recomposition tracking markers. — TA §73.17.5; BS §43.1.

**Toolchain lock / AndroidToolchainManifest** — The pinned Android toolchain identity recorded per capability profile and project. — BS §5.7.1; TA §49; ADR-163.

**ToolchainProvisioner** — The supervisor service that turns a Windows machine with no JDK, Android SDK, emulator, or system image into a ready toolchain and a snapshotted, frame-proven emulator, with at most three user actions and no installation guide. — TA §49.4; BS §4.2; ADR-221.

**TruncatedFileDetector** — The pre-commit syntax continuity module verifying balanced delimiters, closed string literals, and the absence of EOF error nodes in generated files. — TA §47.4; BS §43.1.

**UntestedBranchDetector** — The static control-flow analysis module correlating CFG decision branches with test execution traces to flag unverified decision paths. — TA §53.5.4; BS §56.6.

**VisualHierarchyAnalyzer** — The static and dynamic visual QA module evaluating WCAG 2.1 AA color contrast ratios, layout overflows, text clipping, and design token adherence on rendered frames and Compose trees. — TA §73.16.2; BS §43.1.

**WorkerAnomalyDetector** — The runtime sentinel inside SupervisorExecutionLoop that detects cognitive stalls, mutation thrashing, and schema deviations, triggering immediate lease revocation and quarantine. — TA §58.1.

**WorkerCompatibilityValidator** — The pre-dispatch gate verifying worker context capacity, multimodal vision requirements, schema fidelity, and sandbox isolation profile before assignment. — TA §71.8.

**WorkerFailoverReconstitutionProtocol** — The deterministic protocol executed by the supervisor when recovering from a worker crash, anomaly eviction, or preemption event. — TA §58.1.1.

**Worker lease / operation capability** — The renewable lease that fences a session's workers and the single-use capability that authorises a sensitive operation. — TA §36.3; TA §46.

**WorkflowCoordinator (also `IntegratedAndroidWorkflowCoordinator`, `AndroidWorkflowCoordinator`)** — The single control-plane service connecting the autonomous Android workflow to the quality-intelligence services. — TA §53; BS §47.

## 6. Testing and evidence identities

**Determinism status** — Classification of scenario runs as DETERMINISTIC, FLAKY, or NONDETERMINISTIC based on repeated execution results. — TA §62.1, §62.4.

**Differential regression** — Rerunning previously passing scenarios after repair to detect regressions. — BS §57.6; TA §64.6.

**Fixture (`FIX-*`)** — A concrete test fixture (for example `FIX-PROG-01`, the tip calculator) with exact acceptance criteria. — BS §80.6; `nirman-milestones.md` evaluation matrices.

**Metamorphic verification** — A verification method that executes invariant checks (persistence-after-restart, rotation/state preservation, offline/online convergence, idempotent actions, repair-without-regression) and requires both source and transformed executions to produce matching results. — BS §56.7.

**Milestone (`Mnn`)** — A contract-gated unit of the build plan with deliverables, tests, evidence, and exit gates; every milestone block lives in `nirman-milestones.md`. — `nirman-milestones.md`; ADR-220.

**Negative proof** — The requirement that invalid, stale, contradictory, missing, or mismatched evidence must prevent completion. — BS §56.7.

**ReproScenario** — An executable reproduction scenario confirming a reported bug or user feedback regression before opening an autonomous repair transaction. — BS §62.4; TA §63.3.

**Same-scenario repair replay** — The mandatory requirement to retain and rerun the original failing scenario from its deterministic starting state after repair. — BS §80.6.9; ADR-240.

**State-transition coverage** — Verification across five dimensions: behavioral correctness, state-transition coverage, resilience correctness, regression safety, and negative proof. — BS §56.7.

**Test identity (`TEST-*`) / evidence identity (`EV-*`)** — The stable identifiers that tie a capability to the test that proves it and the evidence the test emits. — BS §5.7; BS §67.15.

**Documentation mutation battery (harness)** — Retired with ADR-269 and archived as `attic/test_verify_contract_graph.py`. The conformance harness that copied the ten root documents, injects exactly one mutation per case, and asserts the verifier reports the expected defect class; a passing case proves the build-spec §67.11 check it targets is not vacuous. — ADR-204; build spec §67.11.

**Mutation case** — One battery entry: a file, the exact current anchor text, the injected replacement, and the expected defect class. The anchor is an exact quotation of live document text; a case whose anchor no longer matches the document is itself a defect and must be repaired in the same change that moved the text. — AGENTS.md.

**NOT_PROVEN (provenance status)** — The acknowledgement that a documented check has no proving mutation in the current tree (today: command payload coverage, whose anchors target Rust source); printed on the battery's summary line as `not proven: <check>`, distinct from both PASS and a defect. — attic/test_verify_contract_graph.py (retired, ADR-269).

**Command payload coverage** — The verifier check that the `ArtifactExportCommandPayload` Rust struct exposes the policy-mandatory payload fields; recorded as SKIP, never PASS, when no Rust source exists in the working tree. — technical architecture §74.3; `crates/`.


**Coordination stall** — A durable condition where the worker processes remain live but the task frontier, dependencies, validated evidence, revision, or integration state does not advance over the configured coordination window. — technical architecture §58.13; `nirman-schemas.md` §2.118; ADR-244.

**Execution epoch** — A sealed, replay-equivalent continuation segment of one long-running task used to bound durable history without changing task identity. — technical architecture §58.14; `nirman-schemas.md` §2.119; ADR-245.

**Interface completeness gate** — The deterministic pre-dispatch check that an interface agreement contains all work-shape-required fields or explicit INAPPLICABLE reasons and is revision/context bound. — build spec §23.4; ADR-243.

**Plan assignment migration** — The deterministic classification of active worker assignments after plan supersession as RETAIN, REBASE, QUIESCE, CANCEL, or REPLACE. — build spec §52.13; technical architecture §58.12; ADR-243.

**Swarm coordination integrity** — The property that concurrent workers can only act through current leases, complete interfaces, durable messages, revision-bound context, semantic reservations, reconciliation, and deterministic recovery. — technical architecture §58.5–58.13; ADR-244.

**Durable coordination fabric** — The Supervisor-resident transport every worker/swarm message physically crosses, with durable inbox/outbox, at-least-once delivery, idempotent authoritative application, and explicit per-stream ordering; there is no peer-to-peer worker transport. — technical architecture §57.11.2; ADR-246.

**Application acknowledgement** — The state in which a message's authoritative state transition or result is durably committed (`processingState: APPLIED`), distinct from transport-level receipt (`deliveryState: ACKED`). — build spec §26.2; technical architecture §57.11.2; ADR-246.

**Await condition** — The durable record of a cross-worker wait: predicate, owner, cancellation lineage, wake condition; no agent waits synchronously on another agent. — technical architecture §58.11; `nirman-schemas.md` §2.120; ADR-247.

**Join barrier** — The durable fan-in state of a parent node: expected/completed/failed children, accepted results, quorum count, join revision, join state; the parent wakes only when the join contract becomes satisfiable. — technical architecture §58.5.1; `nirman-schemas.md` §2.121; build spec §80.5.4; ADR-247.

**Coordination cycle** — A livelock signature: the same graph state, plan revision, frontier, evidence watermark, failure fingerprint, and strategy repeated the threshold number of times; routes to the recovery ladder. — technical architecture §58.13; `nirman-schemas.md` §2.118; ADR-247.

**Task revision** — The immutable revision identity of a task's authoritative semantic contract (objective/scope, dependencies, required capabilities/outputs, validation requirements, join semantics), minted solely by ConstructionTransactionManager at the contract-mutation boundary; never lifecycle state, attempts, retries, evidence, or epochs. — technical architecture §45.3; `nirman-schemas.md` §2.122; ADR-248.

**Premise invalidation** — The durable authoritative record that a fact on which in-flight work depends has been falsified; it propagates to every currently dependent active assignment, quarantines affected outputs by default, and resolves by revalidation or replan/migrate. — technical architecture §58.12.1; `nirman-schemas.md` §2.123; ADR-249.

**Assignment validity** — The premise-state dimension of a worker assignment (CURRENT | INVALIDATED | REVALIDATION_REQUIRED), independent of lifecycle status and lease/fencing state. — technical architecture §58.12.1; `nirman-schemas.md` §1.61; ADR-249.

**Trajectory reassessment** — The evidence-backed evaluation of accepted original intent against current trajectory evidence, emitting TRAJECTORY_ALIGNED or TRAJECTORY_DRIFTED plus a CONTINUE/REPLAN/BRANCH_ALTERNATIVE proposal; local task correctness is not global trajectory correctness. — technical architecture §72.7.1; `nirman-schemas.md` §2.124; build spec §52.3; ADR-250.

**Trajectory boundary trigger** — An execution-boundary predicate (MEANINGFUL_GRAPH_PROGRESS | EPOCH_TRANSITION | STRATEGY_CHANGE | ACCUMULATED_CONTRADICTION) that schedules a trajectory assessment; never a standalone elapsed-time trigger, and deduplicated per (graphRevision, planRevision, executionEpochId, triggerKind) boundary. — technical architecture §72.7.1; ADR-250.
