# Nirman Index

> Generated navigation (ADR-220), frozen as of ADR-269: the generator is archived under `attic/` and this file is no longer regenerated, so it may lag the documents it indexes. Treat it as reference only — it holds no authority, and a citation here resolves to the section it names, never to this file.

## 1. Section map

### Build Spec (`nirman-build-spec.md`)

| § | Title |
|---|---|
| §1 | Product Identity |
| §2 | Target Users and Use Cases |
| §3 | Product Principles |
| §4 | User Experience and Interface |
| §5 | Android-Only Application Scope |
| §6 | High-Level Architecture |
| §7 | Agent Tool Protocol |
| §8 | AI Provider Configuration |
| §9 | Local Execution and Environment Management |
| §10 | Security and Trust Model |
| §11 | Data Model |
| §12 | MVP Functional Requirements |
| §13 | Non-Functional Requirements |
| §14 | Application Directory Structure |
| §15 | Implementation Roadmap |
| §16 | Acceptance Criteria for the First Usable Release |
| §17 | Risks and Mitigations |
| §18 | Screen Contracts |
| §19 | Recommended Development Strategy |
| §20 | Final Product Direction |
| §21 | Suggested Next Build Sequence |
| §22 | Advanced Autonomous Development and Swarm Execution Capabilities |
| §23 | Advanced Autonomous Development Capabilities |
| §24 | Advanced Roadmap Priorities |
| §25 | Updated Definition of a High-Quality Autonomous Task |
| §26 | Implementation-Level Requirements for the Initial Architecture |
| §27 | Product Requirements for Goal-Based and Persistent Autonomy |
| §28 | Complete Runtime and Self-Improvement Requirements |
| §29 | End-to-End Android Generation Contract |
| §30 | Android Completion Report |
| §31 | Final System Principle |
| §32 | Autonomous Runtime Capability Contract |
| §33 | Production Runtime Contract |
| §34 | Android Project Ingestion and Integrity |
| §35 | Provider Gateway and Controlled Tool Protocol |
| §36 | Execution Isolation and Sandbox Boundaries |
| §37 | Event, Evidence, and Completion Authority |
| §38 | Privacy-Scoped Memory, Replay, and Recovery History |
| §39 | Production Windows Host Requirements |
| §40 | User-Facing Productivity Features |
| §41 | Production Readiness Principle |
| §42 | Integrated Android Construction and Runtime Contracts |
| §43 | Android Code Intelligence and Mutation Contract |
| §44 | Preview, Branding, and Data-Layer Requirements |
| §45 | Autonomous UX, Decision Trace, and Resource Governance |
| §46 | Non-Goals Preserved by This Integration |
| §47 | Integrated Android Workflow and Quality Intelligence |
| §48 | Product Scope Decisions from the Integrated Review |
| §49 | Private Internal Reasoning and Visible Structured Reasoning Stream |
| §50 | Mandatory Brand and Asset Completion Gate |
| §51 | Locked Nirman Implementation Stack and Executable Architecture |
| §52 | Core Agent Execution Kernel and Autonomous Loop Contract |
| §53 | Agent Memory and Context Architecture |
| §54 | Swarm Coordination and Concurrent Change Management |
| §55 | User/Edit Reconciliation |
| §56 | Stateful End-to-End Verification |
| §57 | Advanced Verification Architecture |
| §58 | Adversarial Security and Supply-Chain Verification |
| §59 | Android Emulator Scenario Coordination |
| §60 | External Event Trigger Gateway |
| §61 | Runtime Directives and Live Operational Control |
| §62 | Regression Localization |
| §63 | Agent Runtime Debugger |
| §64 | Historical Resource Profiling |
| §65 | Speculative Candidate Branching |
| §66 | Agent Reasoning, Capability Selection, and Delegation Contract |
| §67 | Runtime Safety, Consistency, and Documentation Coverage Contract |
| §68 | Deep Deliberation and Adaptive Reasoning Contract |
| §69 | Intent-Driven Android Synthesis and Truthful Live Preview Contract |
| §70 | Integration Boundary Contract |
| §71 | Preview Synchronization Protocol |
| §72 | Runtime Resource Integrity Authority |
| §73 | Agent Trust Boundary Authority |
| §74 | Context and Cache Governance |
| §75 | Android Runtime Integrity Contract |
| §76 | Frontend–Control-Plane Protocol Contract |
| §77 | Background Continuity Contract |
| §78 | APK Export Provenance Contract |
| §79 | Platform and Target Environment Contract |
| §80 | Agent-Buildability Contract |
| §81 | Content and Writing Intelligence Contract |
| §82 | Durable Conversation Context Contract |
| §83 | Change Intelligence Contract |
| §84 | Orchestration Wiring Matrix |

### Technical Architecture (`nirman-technical-architecture.md`)

| § | Title |
|---|---|
| §1 | Architecture Goals |
| §2 | System Context |
| §3 | Process Model |
| §4 | Local State and Persistence |
| §5 | Task and Worker State Machines |
| §6 | Inter-Worker Coordination Protocol |
| §7 | Scheduler and Background Execution |
| §8 | Workspace Isolation and Reconciliation |
| §9 | Sandbox and Security Architecture |
| §10 | Preview and Device Architecture |
| §11 | Toolchain and Environment Management |
| §12 | Observability and Testing |
| §13 | Suggested Module Boundaries |
| §14 | Architecture Decisions Required Before Coding |
| §15 | Architecture Completion Criteria |
| §16 | Goal Mode and Long-Horizon Execution |
| §17 | Lifecycle Hook Dispatcher |
| §18 | Two-Tier Checkpoint and Backtracking Architecture |
| §19 | Context Scaling Architecture |
| §20 | External Tool Protocol Adapter |
| §21 | Authority Hierarchy and Recovery Invariants |
| §22 | Additional Architecture Tests |
| §23 | Execution Surface and Evidence Model |
| §24 | Provider Runtime and AI Settings Contract |
| §25 | Optimized Self-Development Loop |
| §26 | Architecture Completion Criteria for Provider and Self-Development Support |
| §27 | Complete Runtime Control Plane |
| §28 | Recovery Ladder and Problem-Solving Depth |
| §29 | Self-Observation and Self-Evaluation |
| §30 | Self-Improvement Manager |
| §31 | Runtime Memory and Learning Boundaries |
| §32 | Complete Runtime and Self-Improvement Failure Modes |
| §33 | Strengthened Architecture Completion Criteria |
| §34 | End-to-End Autonomous Android Session |
| §35 | Complete Android Capability Fixture Contract |
| §36 | Production Runtime Contract Architecture |
| §37 | Android Project Ingestion and Integrity Architecture |
| §38 | Provider Gateway and Tool Protocol |
| §39 | Sandbox and Process Separation |
| §40 | Event, Evidence, Memory, and Replay Stores |
| §41 | Host Reliability and Recovery |
| §42 | Runtime Architecture Acceptance Tests |
| §43 | Architecture Completion Principle |
| §44 | Integrated Production Runtime Architecture |
| §45 | Reducer, Event Store, and Transaction Manager |
| §46 | Lease and Capability Runtime |
| §47 | Project Ingestion, Fingerprinting, and Android Code Intelligence |
| §48 | Provider Bridge and ModelGateway |
| §49 | Android Toolchain Authority and Environment |
| §50 | Preview Coordinator and Android Runtime Validation |
| §51 | Repair Registry, Decision Trace, and Resource Governor |
| §52 | Technical Acceptance Tests |
| §53 | Integrated Workflow and Quality Services |
| §54 | Native Isolation and External Side-Effect Boundaries |
| §55 | Private Reasoning and Visible ReasoningStream Architecture |
| §56 | Brand and Asset Runtime Architecture |
| §57 | Locked Implementation Stack and Supervisor Process Architecture |
| §58 | Agent Execution Kernel and Runtime Formalization |
| §59 | Memory/Context Runtime |
| §60 | Peer Coordination and Semantic Reservations |
| §61 | User/Edit Reconciliation Coordinator |
| §62 | Stateful E2E Engine |
| §63 | Regression Localization Service |
| §64 | Verification Orchestrator |
| §65 | Android Emulator Scenario Coordinator |
| §66 | Runtime Directive Service |
| §67 | Agent Runtime Debugger |
| §68 | External Trigger Gateway |
| §69 | Resource Profiler |
| §70 | Supply-Chain and Artifact Provenance Runtime |
| §71 | Agent Reasoning Runtime and Capability Layer |
| §72 | Deep Deliberation Runtime |
| §73 | IntentSynthesisPromptContract and Truthful Preview Architecture |
| §74 | Integration Boundary Implementation Contract |
| §75 | Preview Synchronization Implementation Contract |
| §76 | Autonomous Continuation and Specialist Gate Contract |
| §77 | Runtime Resource Integrity Implementation Contract |
| §78 | Agent Trust Boundary Implementation Contract |
| §79 | Context and Cache Governance Implementation Contract |
| §80 | Android Runtime Integrity Implementation Contract |
| §81 | Frontend–Control-Plane Protocol Implementation Contract |
| §82 | Background Continuity Implementation Contract |
| §83 | APK Export Provenance Implementation Contract |
| §84 | Platform Capability and Cross-Compilation Implementation Contract |
| §85 | Content Intelligence Implementation Contract |
| §86 | Conversation Context Implementation Contract |
| §87 | Change Intelligence Implementation Contract |
| §88 | Speculative Candidate Branching Runtime |
| §89 | Android Capability Registry and Runtime Record Contract |

### Schema document (`nirman-schemas.md`)

| § | Group |
|---|---|
| §1 | Schemas owned by the Build Spec |
| §2 | Schemas owned by the Technical Architecture |
| §3 | Canonical schema registry |

## 2. Contract → authority

| ContractId | Authority | Extensions | Architecture | Class |
|---|---|---|---|---|
| `CONTRACT.RUNTIME.AGENT_BUILDABILITY` | BS §80 | — | N/A (INTERNAL predicate) | INTERNAL |
| `CONTRACT.RUNTIME.AGENT_TRUST` | BS §73 | — | TA §78 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.ANDROID_INTEGRITY` | BS §75 | — | TA §80 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.APK_EXPORT` | BS §78 | — | TA §83 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.AUTHORITY` | BS §33 | BS §37, BS §52, BS §66, BS §67 | TA §21, TA §27, TA §46 | FOUNDATIONAL |
| `CONTRACT.RUNTIME.BACKGROUND_CONTINUITY` | BS §77 | — | TA §82 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.CHANGE_INTELLIGENCE` | BS §83 | — | TA §87 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.CONTENT_INTELLIGENCE` | BS §81 | — | TA §85 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.CONTEXT` | BS §53 | — | TA §19, TA §59 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.CONTEXT_GOVERNANCE` | BS §74 | — | TA §79 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.CONVERSATION_CONTEXT` | BS §82 | — | TA §86 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.DEBUGGER` | BS §63 | — | TA §67 | INTERNAL |
| `CONTRACT.RUNTIME.DELIBERATION` | BS §68 | — | TA §72 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.DEVICE_MATRIX` | BS §59 | — | TA §65 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.DIRECTIVE` | BS §61 | — | TA §66 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.E2E` | BS §56 | BS §59 | TA §62 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.EVIDENCE` | BS §37 | BS §47, BS §56, BS §57, BS §67 | TA §23 | FOUNDATIONAL |
| `CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE` | BS §76 | — | TA §81 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.INTEGRATION_BOUNDARY` | BS §70 | — | TA §74 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.INVARIANTS` | BS §67 | BS §80 | TA §23 | FOUNDATIONAL |
| `CONTRACT.RUNTIME.LOCALIZATION` | BS §62 | — | TA §63 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.MEMORY` | BS §38 | BS §53 | TA §31, TA §59 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.PLATFORM_CAPABILITY` | BS §79 | BS §37, BS §52 | TA §84 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.PREVIEW_SYNC` | BS §71 | — | TA §75 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.PROFILING` | BS §64 | — | TA §69 | INTERNAL |
| `CONTRACT.RUNTIME.PROMPT_CONTRACT` | BS §69 | — | TA §73 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.REASONING` | BS §66 | BS §68 | TA §71 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.RECONCILIATION` | BS §55 | — | TA §61 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.RESERVATION` | BS §54 | — | TA §60 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.RESOURCE_INTEGRITY` | BS §72 | — | TA §77 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.SCOPE` | BS §5 | BS §69 | TA §47 | FOUNDATIONAL |
| `CONTRACT.RUNTIME.SKILL` | BS §23 | BS §52 | TA §19 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.SPECULATION` | BS §65 | — | TA §88 | INTERNAL |
| `CONTRACT.RUNTIME.SUPPLY_CHAIN` | BS §58 | — | TA §70 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.TRIGGER` | BS §60 | — | TA §68 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.VERIFICATION` | BS §57 | BS §47 | TA §64 | CROSS_CUTTING |
| `CONTRACT.RUNTIME.WORKSPACE` | BS §22 | BS §54 | TA §8 | FOUNDATIONAL |

## 3. Schema → location

| Schema | SCHEMAS § | Owner | Contract | Projected at |
|---|---|---|---|---|
| `AndroidCapabilityProfile` | §1.1 | BS §5.7.1 | CONTRACT.RUNTIME.SCOPE | — |
| `PackagingProfile` | §1.2 | BS §5.7.3 | CONTRACT.RUNTIME.SCOPE | — |
| `IntegrationOperationality` | §1.3 | BS §5.7.5 | CONTRACT.RUNTIME.SCOPE | TA §36.4 |
| `ProviderContextEnvelope` | §1.4 | BS §5.7.8 | CONTRACT.RUNTIME.SCOPE | — |
| `SigningIdentityBinding` | §1.5 | BS §5.7.9 | CONTRACT.RUNTIME.SCOPE | TA §36.5 |
| `ContractCompatibility` | §1.6 | BS §5.7.9 | CONTRACT.RUNTIME.SCOPE | TA §36.1 |
| `Project` | §1.7 | BS §11.1 | — | — |
| `AgentTask` | §1.8 | BS §11.3 | — | — |
| `ActionRecord` | §1.9 | BS §11.4 | — | — |
| `Checkpoint` | §1.10 | BS §11.5 | — | — |
| `TaskResult` | §1.11 | BS §23.9 | CONTRACT.RUNTIME.SKILL | — |
| `SkillPackage` | §1.12 | BS §23.11 | CONTRACT.RUNTIME.SKILL | TA §19.1 |
| `WorkerMessage` | §1.13 | BS §26.2 | — | TA §6.2 |
| `AutonomousAndroidSession` | §1.14 | BS §29.2 | — | TA §34 |
| `StructuredPatch` | §1.15 | BS §43.2 | — | — |
| `ContextPackage` | §1.16 | BS §53.3 | CONTRACT.RUNTIME.CONTEXT | — |
| `WorkingSet` | §1.17 | BS §53.5 | CONTRACT.RUNTIME.CONTEXT | — |
| `AttentionReliabilityProfile` | §1.18 | BS §53.11 | CONTRACT.RUNTIME.CONTEXT | TA §19.2 |
| `SemanticReservation` | §1.19 | BS §54.2 | CONTRACT.RUNTIME.RESERVATION | — |
| `E2EScenario` | §1.20 | BS §56.2 | CONTRACT.RUNTIME.E2E | — |
| `DeviceMatrixEntry` | §1.21 | BS §59.2 | CONTRACT.RUNTIME.DEVICE_MATRIX | — |
| `ExternalTrigger` | §1.22 | BS §60.2 | CONTRACT.RUNTIME.TRIGGER | — |
| `RuntimeDirective` | §1.23 | BS §61.2 | CONTRACT.RUNTIME.DIRECTIVE | — |
| `RegressionCase` | §1.24 | BS §62.2 | CONTRACT.RUNTIME.LOCALIZATION | — |
| `ResourceProfile` | §1.25 | BS §64.2 | CONTRACT.RUNTIME.PROFILING | — |
| `CandidateBranch` | §1.26 | BS §65.2 | CONTRACT.RUNTIME.SPECULATION | TA §88.2 |
| `ReasoningArtifact` | §1.27 | BS §66.2 | CONTRACT.RUNTIME.REASONING | TA §71.3 |
| `ReflectionRecord` | §1.28 | BS §66.5 | CONTRACT.RUNTIME.REASONING | — |
| `Hypothesis` | §1.29 | BS §66.6 | CONTRACT.RUNTIME.REASONING | TA §71.5 |
| `CapabilityInvocation` | §1.30 | BS §66.7 | CONTRACT.RUNTIME.REASONING | TA §71.7 |
| `DelegationGrant` | §1.31 | BS §66.8 | CONTRACT.RUNTIME.REASONING | TA §71.7 |
| `ExtensionDeclaration` | §1.32 | BS §67.7 | CONTRACT.RUNTIME.INVARIANTS | — |
| `DeliberationRecord` | §1.33 | BS §68.2 | CONTRACT.RUNTIME.DELIBERATION | TA §72.3 |
| `SkillDeliberationProfile` | §1.34 | BS §68.15 | CONTRACT.RUNTIME.DELIBERATION | — |
| `PreviewRevision` | §1.35 | BS §69.4 | CONTRACT.RUNTIME.PROMPT_CONTRACT | TA §73.3 |
| `IntegrationBoundaryContract` | §1.36 | BS §70 | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | TA §74 |
| `PreviewSyncEvent` | §1.37 | BS §71.1 | CONTRACT.RUNTIME.PREVIEW_SYNC | — |
| `PreviewProjection` | §1.38 | BS §71.1 | CONTRACT.RUNTIME.PREVIEW_SYNC | — |
| `PreviewProjectionReducer` | §1.39 | BS §71.1 | CONTRACT.RUNTIME.PREVIEW_SYNC | — |
| `PreviewSyncEvidenceRecord` | §1.40 | BS §71.1 | CONTRACT.RUNTIME.PREVIEW_SYNC | — |
| `UIResponseEnvelope` | §1.41 | BS §76.2 | CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE | — |
| `UIErrorEnvelope` | §1.42 | BS §76.2 | CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE | — |
| `EventSubscription` | §1.43 | BS §76.3 | CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE | — |
| `ContinuityDimensions` | §1.44 | BS §77.1 | CONTRACT.RUNTIME.BACKGROUND_CONTINUITY | — |
| `BackgroundContinuityRecord` | §1.45 | BS §77.2 | CONTRACT.RUNTIME.BACKGROUND_CONTINUITY | — |
| `EnvironmentCapabilityRecord` | §1.46 | BS §79.2 | CONTRACT.RUNTIME.PLATFORM_CAPABILITY | — |
| `ValidationEnvironment` | §1.47 | BS §79.8 | CONTRACT.RUNTIME.PLATFORM_CAPABILITY | — |
| `AndroidTechnologyPlan` | §1.48 | BS §80.5.1 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | TA §10.5 |
| `VisualSpecification` | §1.49 | BS §80.5.2 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | — |
| `ScreenSpec` | §1.50 | BS §80.5.2 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | — |
| `ComponentSpec` | §1.51 | BS §80.5.2 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | — |
| `InteractionSpec` | §1.52 | BS §80.5.2 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | — |
| `ScreenState` | §1.53 | BS §80.5.2 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | — |
| `AndroidConstructionContract` | §1.54 | BS §80.5.3 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | — |
| `FeatureModel` | §1.55 | BS §80.5.3 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | — |
| `DataModel` | §1.56 | BS §80.5.3 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | — |
| `IntegrationSpec` | §1.57 | BS §80.5.3 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | — |
| `TaskGraph` | §1.58 | BS §80.5.4 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | TA §23.1 |
| `TaskPhase` | §1.59 | BS §80.5.4 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | — |
| `TaskNode` | §1.60 | BS §80.5.4 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | — |
| `WorkerAssignment` | §1.61 | BS §80.5.4 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | — |
| `ProviderProfile` | §1.62 | BS §80.5.5 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | BS §11.2, TA §24.2 |
| `ReasoningCapabilityProfile` | §1.63 | BS §80.5.5 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | TA §24.2 |
| `RequestSettings` | §1.64 | BS §80.5.5 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | — |
| `RetryPolicy` | §1.65 | BS §80.5.5 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | — |
| `Content` | §1.66 | BS §81.1 | CONTRACT.RUNTIME.CONTENT_INTELLIGENCE | TA §85.1 |
| `ContentRevision` | §1.67 | BS §81.1 | CONTRACT.RUNTIME.CONTENT_INTELLIGENCE | TA §85.1 |
| `ContentDependency` | §1.68 | BS §81.1 | CONTRACT.RUNTIME.CONTENT_INTELLIGENCE | TA §85.1 |
| `Conversation` | §1.69 | BS §82 | CONTRACT.RUNTIME.CONVERSATION_CONTEXT | TA §86.1 |
| `ConversationRequirement` | §1.70 | BS §82 | CONTRACT.RUNTIME.CONVERSATION_CONTEXT | TA §86.1 |
| `ConversationDecision` | §1.71 | BS §82 | CONTRACT.RUNTIME.CONVERSATION_CONTEXT | TA §86.1 |
| `ConversationSuggestion` | §1.72 | BS §82 | CONTRACT.RUNTIME.CONVERSATION_CONTEXT | TA §86.1 |
| `ConversationAttachment` | §1.73 | BS §82 | CONTRACT.RUNTIME.CONVERSATION_CONTEXT | TA §86.1 |
| `ChangeReportRecord` | §1.74 | BS §83.1 | CONTRACT.RUNTIME.CHANGE_INTELLIGENCE | TA §87.1 |
| `ChangeImpactReport` | §1.75 | BS §83.1 | CONTRACT.RUNTIME.CHANGE_INTELLIGENCE | TA §87.1 |
| `ClarificationRecord` | §1.76 | BS §69.11 | CONTRACT.RUNTIME.PROMPT_CONTRACT | — |
| `SharedSurfaceChangeRequest` | §1.77 | BS §54.2 | CONTRACT.RUNTIME.RESERVATION | — |
| `LoopHeartbeat` | §1.78 | BS §29.4 | — | TA §57.4 |
| `ConstructionRequirement` | §1.81 | BS §42.1 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | TA §59.1 |
| `LockedDecision` | §1.82 | BS §42.1 | CONTRACT.RUNTIME.AUTHORITY | TA §59.1 |
| `CycleDecisionTrace` | §1.87 | BS §80.4.6 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | TA §58.1 |
| `TaskContract` | §2.1 | TA §6.1 | — | — |
| `AndroidDeviceProfile` | §2.2 | TA §10.2 | — | — |
| `InteractionExecutor` | §2.3 | TA §10.2 | — | — |
| `Device` | §2.4 | TA §10.3 | — | — |
| `VisualReference` | §2.5 | TA §10.4 | — | — |
| `PreviewSurface` | §2.6 | TA §10.8 | — | — |
| `PreviewInteraction` | §2.7 | TA §10.8 | — | — |
| `EnvironmentRecord` | §2.8 | TA §11.1 | — | — |
| `TerminalSession` | §2.9 | TA §11.4 | — | — |
| `GoalContract` | §2.10 | TA §16.1 | — | — |
| `Schedule` | §2.11 | TA §16.4 | — | — |
| `FileCheckpoint` | §2.12 | TA §18 | — | — |
| `TaskCheckpoint` | §2.13 | TA §18 | — | — |
| `RecoveryAttempt` | §2.14 | TA §18 | — | — |
| `SkillAdmission` | §2.15 | TA §19.1 | CONTRACT.RUNTIME.SKILL | — |
| `SkillInvocationRecord` | §2.16 | TA §19.1 | CONTRACT.RUNTIME.SKILL | — |
| `PositionalRecallCell` | §2.17 | TA §19.2 | CONTRACT.RUNTIME.CONTEXT | — |
| `ExternalToolConnection` | §2.18 | TA §20 | — | — |
| `EvidenceRecord` | §2.19 | TA §23.3 | CONTRACT.RUNTIME.EVIDENCE | — |
| `ModelRequest` | §2.20 | TA §24.4 | — | — |
| `ReasoningSettings` | §2.21 | TA §24.4 | — | — |
| `ModelEvent` | §2.22 | TA §24.4 | — | — |
| `ToolCallRequest` | §2.23 | TA §24.5 | — | — |
| `SelfDevContract` | §2.24 | TA §25.3 | — | — |
| `EpisodeRecord` | §2.25 | TA §29.1 | — | — |
| `ImprovementProposal` | §2.26 | TA §30.2 | — | — |
| `DeviceStateFingerprint` | §2.27 | TA §34.2 | — | — |
| `ApplicationStateFingerprint` | §2.28 | TA §34.2 | — | — |
| `EnvironmentStateFingerprint` | §2.29 | TA §34.2 | — | — |
| `EvidenceDependency` | §2.30 | TA §36.4 | — | — |
| `ArtifactSet` | §2.31 | TA §36.4 | — | — |
| `ExternalEffectRecord` | §2.32 | TA §36.4 | — | — |
| `UsageRecord` | §2.33 | TA §36.4 | — | — |
| `LocalTransaction` | §2.34 | TA §36.5 | — | — |
| `DeviceTransaction` | §2.35 | TA §36.5 | — | — |
| `ExternalEffectTransaction` | §2.36 | TA §36.5 | — | — |
| `SigningOperation` | §2.37 | TA §36.5 | — | — |
| `CertificateInspection` | §2.38 | TA §36.5 | — | — |
| `AndroidLanguageAdapter` | §2.39 | TA §47.3 | CONTRACT.RUNTIME.SCOPE | — |
| `ProviderAdapter` | §2.40 | TA §57.8.1 | — | — |
| `AgentExecutionKernel` | §2.41 | TA §58.2 | — | — |
| `AgentLoopRecord` | §2.42 | TA §58.3 | — | — |
| `AgentProposal` | §2.43 | TA §58.3 | — | — |
| `AgentProfile` | §2.44 | TA §58.3 | — | — |
| `SkillExecutionRecord` | §2.45 | TA §58.4 | CONTRACT.RUNTIME.SKILL | — |
| `KnowledgeRelation` | §2.46 | TA §58.6 | — | — |
| `KnowledgeArtifact` | §2.47 | TA §58.6 | — | — |
| `ToolSession` | §2.48 | TA §58.7 | — | — |
| `ValidationPlan` | §2.49 | TA §58.9 | — | — |
| `MemoryRecord` | §2.50 | TA §59.5 | CONTRACT.RUNTIME.MEMORY | — |
| `ScenarioStep` | §2.51 | TA §62.2 | CONTRACT.RUNTIME.E2E | — |
| `FailureSignature` | §2.52 | TA §63.4 | CONTRACT.RUNTIME.LOCALIZATION | — |
| `VerificationRun` | §2.53 | TA §64.5 | CONTRACT.RUNTIME.VERIFICATION | — |
| `ScenarioDivergence` | §2.54 | TA §65.4 | CONTRACT.RUNTIME.DEVICE_MATRIX | — |
| `DirectiveEffect` | §2.55 | TA §66.4 | CONTRACT.RUNTIME.DIRECTIVE | — |
| `RuntimeSnapshot` | §2.56 | TA §67.2 | CONTRACT.RUNTIME.DEBUGGER | — |
| `TriggerFiring` | §2.57 | TA §68.4 | CONTRACT.RUNTIME.TRIGGER | — |
| `ResourceExecutionProfile` | §2.58 | TA §69.3 | CONTRACT.RUNTIME.PROFILING | — |
| `ResolvedDependency` | §2.59 | TA §70.2 | CONTRACT.RUNTIME.SUPPLY_CHAIN | — |
| `ArtifactProvenance` | §2.60 | TA §70.4 | CONTRACT.RUNTIME.SUPPLY_CHAIN | — |
| `CapabilityDescriptor` | §2.61 | TA §71.6 | CONTRACT.RUNTIME.REASONING | — |
| `DeliberationSession` | §2.62 | TA §72.3 | CONTRACT.RUNTIME.DELIBERATION | — |
| `PreviewRequest` | §2.63 | TA §73.3 | CONTRACT.RUNTIME.PROMPT_CONTRACT | — |
| `AndroidTechnologyAdapter` | §2.64 | TA §73.10 | CONTRACT.RUNTIME.PROMPT_CONTRACT | — |
| `AndroidTechnologyAdapterResolution` | §2.65 | TA §73.10 | CONTRACT.RUNTIME.PROMPT_CONTRACT | — |
| `PreviewModeResolverInput` | §2.66 | TA §73.11 | CONTRACT.RUNTIME.PROMPT_CONTRACT | — |
| `PreviewModeResolverOutput` | §2.67 | TA §73.11 | CONTRACT.RUNTIME.PROMPT_CONTRACT | — |
| `AndroidDeviceAdapter` | §2.68 | TA §73.12 | CONTRACT.RUNTIME.PROMPT_CONTRACT | — |
| `AndroidBuildAdapter` | §2.69 | TA §73.13 | CONTRACT.RUNTIME.PROMPT_CONTRACT | — |
| `AndroidBuildObservation` | §2.70 | TA §73.13 | CONTRACT.RUNTIME.PROMPT_CONTRACT | — |
| `BoundaryOperationProjection` | §2.71 | TA §74 | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | — |
| `AndroidServiceIntegration` | §2.72 | TA §74.1 | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | — |
| `UiHierarchyObservation` | §2.73 | TA §74.2 | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | — |
| `ExportVerificationRecord` | §2.74 | TA §74.3 | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | — |
| `DocumentationCertificationReport` | §2.75 | TA §74.5 | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | — |
| `ContentRevisionDraft` | §2.76 | TA §85.1 | CONTRACT.RUNTIME.CONTENT_INTELLIGENCE | — |
| `ContentMutation` | §2.77 | TA §85.1 | CONTRACT.RUNTIME.CONTENT_INTELLIGENCE | — |
| `ContentValidationResult` | §2.78 | TA §85.1 | CONTRACT.RUNTIME.CONTENT_INTELLIGENCE | — |
| `ContentPropagationPlan` | §2.79 | TA §85.1 | CONTRACT.RUNTIME.CONTENT_INTELLIGENCE | — |
| `TerminologyProfile` | §2.80 | TA §85.1 | CONTRACT.RUNTIME.CONTENT_INTELLIGENCE | — |
| `ContentEvidence` | §2.81 | TA §85.1 | CONTRACT.RUNTIME.CONTENT_INTELLIGENCE | — |
| `ConversationMessage` | §2.82 | TA §86.1 | CONTRACT.RUNTIME.CONVERSATION_CONTEXT | — |
| `ConversationTaskLink` | §2.83 | TA §86.1 | CONTRACT.RUNTIME.CONVERSATION_CONTEXT | — |
| `ConversationRequirementIndex` | §2.84 | TA §86.1 | CONTRACT.RUNTIME.CONVERSATION_CONTEXT | — |
| `ConversationDecisionIndex` | §2.85 | TA §86.1 | CONTRACT.RUNTIME.CONVERSATION_CONTEXT | — |
| `ConversationRebaseRecord` | §2.86 | TA §86.1 | CONTRACT.RUNTIME.CONVERSATION_CONTEXT | — |
| `ToolchainProvisioningManifest` | §2.87 | TA §49.4 | — | — |
| `ToolchainProvisioningRecord` | §2.88 | TA §49.4 | — | — |
| `RenderTransport` | §2.89 | TA §10.7 | — | — |
| `WorkerConnection` | §2.90 | TA §57.11 | — | — |
| `ScreenModel` | §2.91 | TA §74.2 | CONTRACT.RUNTIME.E2E | — |
| `ScreenGraph` | §2.92 | TA §62.1 | CONTRACT.RUNTIME.E2E | — |
| `DeviceHygienePolicy` | §2.93 | TA §10.3 | CONTRACT.RUNTIME.E2E | — |
| `GoldenSnapshot` | §2.94 | TA §10.3 | CONTRACT.RUNTIME.E2E | — |
| `ContractDouble` | §2.95 | TA §74.1 | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | — |
| `RepairPattern` | §2.96 | TA §51.1 | CONTRACT.RUNTIME.VERIFICATION | — |
| `VisualObservation` | §2.97 | TA §74.2 | CONTRACT.RUNTIME.E2E | — |
| `ReasoningStreamEvent` | §2.97.1 | TA §55.2 | — | TA §55.2 |
| `OrchestrationWiringMatrix` | §2.98 | BS §84 | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | — |
| `ScreenGraphAnalysisRecord` | §2.99 | TA §62.2 | CONTRACT.RUNTIME.E2E | — |
| `RequirementCoverageReport` | §2.100 | BS §56.6 | CONTRACT.RUNTIME.E2E | — |
| `ProjectMemoryEntry` | §2.101 | TA §31.3 | CONTRACT.RUNTIME.MEMORY | — |
| `AndroidSemanticState` | §2.102 | TA §62.2 | CONTRACT.RUNTIME.E2E | — |
| `StateSpaceCoverageModel` | §2.103 | TA §62.1 | CONTRACT.RUNTIME.E2E | — |
| `ScenarioValidationMatrix` | §2.103.1 | TA §62.1 | CONTRACT.RUNTIME.E2E | — |
| `RequirementToImplementationGraph` | §2.104 | TA §62.4 | CONTRACT.RUNTIME.E2E | — |
| `ProofSynthesis` | §2.105 | BS §56.6 | CONTRACT.RUNTIME.E2E | — |
| `ArchitectureFitnessReport` | §2.106 | TA §62.8 | CONTRACT.RUNTIME.AGENT_BUILDABILITY | — |
| `RepairExperimentationRecord` | §2.107 | TA §30.3 | CONTRACT.RUNTIME.E2E | — |
| `DeviceMatrixRiskProfile` | §2.108 | TA §65 | CONTRACT.RUNTIME.DEVICE_MATRIX | — |
| `AndroidRuntimeObservation` | §2.109 | TA §10.7 | CONTRACT.RUNTIME.PREVIEW_SYNC | — |
| `FrameQualityObservation` | §2.110 | TA §10.7 | CONTRACT.RUNTIME.PREVIEW_SYNC | — |
| `FrameNotice` | §2.111 | TA §10.7 | CONTRACT.RUNTIME.PREVIEW_SYNC | — |
| `BuildGateRecord` | §2.112 | TA §84.1 | — | — |
| `WorkerHandoff` | §2.113 | BS §29.5 | — | — |
| `SwarmPlan` | §2.114 | TA §58.5 | — | — |
| `InterfaceAgreement` | §2.115 | BS §23.4 | — | — |
| `WorkerLease` | §2.116 | TA §27.4 | — | — |
| `WorkspaceLease` | §2.117 | BS §52.8 | — | — |
| `CoordinationStallRecord` | §2.118 | TA §58.13 | — | — |
| `ExecutionEpoch` | §2.119 | TA §58.14 | — | — |
| `AwaitCondition` | §2.120 | TA §58.11 | — | — |
| `JoinBarrierState` | §2.121 | TA §58.5.1 | — | — |
| `TaskRevision` | §2.122 | TA §45.3 | — | — |
| `PremiseInvalidationRecord` | §2.123 | TA §58.12 | — | — |
| `TrajectoryAssessment` | §2.124 | TA §72.7 | — | — |
| `BrandManifest` | §2.125 | TA §56.2 | — | — |
| `AssetManifestEntry` | §2.126 | TA §56.2 | — | — |
| `FeedbackRecord` | §2.127 | TA §44.3.3 | — | — |
| `RequirementDelta` | §2.128 | TA §44.3.3 | — | — |
| `ProviderRequestProvenance` | §2.130 | TA §24.4 | — | — |
| `ProviderRequestAttempt` | §2.131 | TA §24.6 | — | — |
| `ContractDoubleScenario` | §2.132 | TA §74.1 | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | — |
| `AndroidArtifactInspectionRecord` | §2.133 | TA §74.3 | CONTRACT.RUNTIME.INTEGRATION_BOUNDARY | — |
| `PreflightReport` | §2.134 | TA §53.2 | CONTRACT.RUNTIME.EVIDENCE | BS §47.2, TA §53.2 |
| `SupervisorConnection` | §2.135 | TA §57.3 | CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE | BS §76, TA §57.3 |
| `LaunchSession` | §2.136 | TA §10.7 | CONTRACT.RUNTIME.PREVIEW_SYNC | TA §10.7 |
| `FrameStamp` | §2.137 | TA §10.7 | CONTRACT.RUNTIME.PREVIEW_SYNC | TA §10.7 |
| `NormalizationProfile` | §2.138 | TA §74.2 | CONTRACT.RUNTIME.E2E | — |
| `MaskedRegion` | §2.139 | TA §74.2 | CONTRACT.RUNTIME.E2E | — |
| `AndroidCapabilityRegistry` | §2.140 | TA §89.1 | — | — |
| `TechnologyComposition` | §2.141 | TA §89.1 | — | — |
| `ToolchainLock` | §2.142 | TA §89.1 | — | — |
| `FixtureRecord` | §2.143 | TA §89.1 | — | — |
| `KnownExclusion` | §2.144 | TA §89.1 | — | — |
| `AndroidDiagnostic` | §2.145 | TA §89.2 | — | — |
| `DeviceSession` | §2.146 | TA §89.3 | — | — |
| `AndroidLogEntry` | §2.147 | TA §89.4 | — | — |
| `InstallStatus` | §2.148 | TA §89.4 | — | — |
| `ReloadStatus` | §2.149 | TA §89.4 | — | — |
| `SigningConfig` | §2.150 | TA §89.5 | — | — |
| `CanonicalSchemaRegistry` | §3.1 | TA §36.1 | — | — |

## 4. Milestone → section

Milestone blocks live in `nirman-milestones.md`; the section number is the heading under which the block sits.

| Milestone | Title | Located in |
|---|---|---|
| M0 | Repository and Engineering Foundation | §3 |
| M1 | Nirman.exe WinUI Shell | §4 |
| M2 | Control Plane and Persistent State | §5 |
| M3 | Provider Runtime Foundation | §6 |
| M4 | Dynamic Android Project Synthesis and Local Runtime | §7 |
| M5 | Single-Worker Autonomous Development Loop | §8 |
| M6 | Permissions and Sandbox Profiles | §9 |
| M7 | Supervisor Survives UI Close/Restart | §10 |
| M8 | Multi-Worker Coordination | §11 |
| M9 | Android Emulator Runtime, Embedded Live Preview, and Visual Testing | §12 |
| M10 | Android Packaging | §13 |
| M11 | Android Capability Registry and Representative Profile Coverage | §14 |
| M12 | Advanced Extensibility | §15 |
| M13 | Goal Mode and non-blocking background work | §20 |
| M14 | Lifecycle hooks | §20 |
| M15 | Scheduled automations | §20 |
| M16 | Granular checkpoints and backtracking | §20 |
| M17 | Context scaling and external-tool compatibility | §20 |
| M18 | Durable task graph and nested execution tree | §22 |
| M19 | Evidence-backed status and telemetry | §22 |
| M20 | Autonomous validation coordinator | §22 |
| M21 | Policy-boundary approvals and termination coordinator | §22 |
| M22 | Provider-neutral AI settings and model gateway | §24 |
| M23 | Controlled self-development loop | §24 |
| M24 | Adaptive long-horizon provider execution | §24 |
| M25 | Runtime supervisor and durable execution loop | §26 |
| M26 | Graduated recovery ladder | §26 |
| M27 | Self-observation and episode evaluation | §26 |
| M28 | Self-improvement proposal manager | §26 |
| M29 | Candidate canary, promotion, and rollback | §26 |
| M30 | Canonical documentation and worker registry | §29 |
| M31 | Autonomous-build policy and never-pause loop | §29 |
| M32 | Persistent terminal subsystem | §29 |
| M33 | Skills registry and invocation contract | §29 |
| M34 | Windows lifecycle and multi-project resilience | §29 |
| M35 | Long-horizon scale and unified execution surface | §29 |
| M36 | Runtime authority and autonomous recovery invariants | §30 |
| M37 | Android-only target contract | §30 |
| M38 | Complete Android technology coverage | §30 |
| M39 | AndroidConstructionContract and schema authority | §45 |
| M40 | Pure session reducer and event replay | §45 |
| M41 | ConstructionTransaction and commit barrier | §45 |
| M42 | Renewable leases and operation capabilities | §45 |
| M43 | AndroidToolchainManifest and clean-machine authority | §45 |
| M44 | Provider bridge protocol and supervision | §45 |
| M45 | Multi-language AndroidCodeIntelligence | §45 |
| M46 | Structured mutation broker | §45 |
| M47 | AndroidRequirementManifest and repair registry | §45 |
| M48 | Preview fallback matrix and revision binding | §45 |
| M49 | Decision trace, progressive disclosure, and resource governor | §45 |
| M50 | End-to-end production acceptance | §45 |
| M51 | IntegratedAndroidWorkflowCoordinator | §45 |
| M52 | Preflight risk and feasibility engine | §45 |
| M53 | Independent Android quality gate | §45 |
| M54 | Failure-mode prevention catalogue | §45 |
| M55 | Acceptance-test traceability | §45 |
| M56 | Architecture and contract drift detection | §45 |
| M57 | Project handbook, release intelligence, and runtime analysis | §45 |
| M58 | Validated repair promotion and final integration | §45 |
| M59 | Reasoning Visibility and Streaming Milestones | §45 |
| M60 | Reasoning Visibility and Streaming Milestones | §45 |
| M61 | Reasoning Visibility and Streaming Milestones | §45 |
| M62 | Brand and Asset Completion Milestones | §45 |
| M63 | Brand and Asset Completion Milestones | §45 |
| M64 | Brand and Asset Completion Milestones | §45 |
| M65 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M66 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M67 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M68 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M69 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M70 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M71 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M72 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M73 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M74 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M75 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M76 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M77 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M78 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M79 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M80 | Agent Execution Kernel and Long-Horizon Runtime Formalization | §45 |
| M81 | Long-Horizon Intelligence, Verification, and Documentation Certification | §45 |
| M82 | Long-Horizon Intelligence, Verification, and Documentation Certification | §45 |
| M83 | Long-Horizon Intelligence, Verification, and Documentation Certification | §45 |
| M84 | Long-Horizon Intelligence, Verification, and Documentation Certification | §45 |
| M85 | Long-Horizon Intelligence, Verification, and Documentation Certification | §45 |
| M86 | Long-Horizon Intelligence, Verification, and Documentation Certification | §45 |
| M87 | Long-Horizon Intelligence, Verification, and Documentation Certification | §45 |
| M88 | Long-Horizon Intelligence, Verification, and Documentation Certification | §45 |
| M89 | Long-Horizon Intelligence, Verification, and Documentation Certification | §45 |
| M90 | Long-Horizon Intelligence, Verification, and Documentation Certification | §45 |
| M91 | Long-Horizon Intelligence, Verification, and Documentation Certification | §45 |
| M92 | Long-Horizon Intelligence, Verification, and Documentation Certification | §45 |
| M93 | Long-Horizon Intelligence, Verification, and Documentation Certification | §45 |
| M94 | Agent Reasoning Runtime and Bounded Delegation | §45 |
| M95 | Deep Deliberation Runtime | §45 |
| M96 | IntentSynthesisPromptContract and no-template enforcement | §45 |
| M97 | Revision-bound PreviewCoordinator | §45 |
| M98 | Truthful stepwise preview projection | §45 |
| M99 | End-to-end synthesis and preview certification | §45 |
| M100 | Canonical state, artifact, and completion semantics | §45 |
| M101 | Evidence dependencies and operational integrations | §45 |
| M102 | External-effect and resource-accounting reconciliation | §45 |
| M103 | Profile maturity, trust, signing, and reproducibility certification | §45 |
| M104 | Hidden-human-dependency and runtime-proof fixtures | §45 |
| M105 | Schema parity and cross-document conformance | §45 |
| M106 | Documentation-verifier conformance | §45 |
| M107 | Integration boundary contract and wiring conformance | §45 |
| M108 | Preview synchronization protocol and first Android vertical slice | §45 |
| M109 | Preview projection resilience and runtime-certification evidence | §45 |
| M110 | Event-driven autonomous continuation and specialist gates | §45 |
| M111 | Runtime resource integrity and adaptive execution | §45 |
| M112 | Agent-layer trust boundary and extension security | §45 |
| M113 | Context compaction and cache governance | §45 |
| M114 | Android runtime integrity and honest coverage | §45 |
| M115 | Frontend–control-plane protocol and generated service adapter | §45 |
| M116 | Background continuity and interruption recovery | §45 |
| M117 | Local APK export provenance and delivery admission | §45 |
| M118 | Platform Capability System, Platform Build Skills, and Cross-Build Adversarial Fixtures | §45 |
| M119 | Platform Skill Registry Persistence and Fail-Closed Selection | §45 |
| M120 | Content and Writing Intelligence | §45 |
| M121 | Durable Conversation Context | §45 |
| M122 | Change Intelligence | §45 |
| M123 | Recovery-first autonomous continuity certification | §45 |
| M124 | Orchestration wiring matrix and end-to-end pipeline certification | §45 |
| M125 | Long-Horizon Swarm Coordination Integrity | §45 |

## 5. ADR ranges

ADR records live in `nirman-adrs.md` in ascending order.

| Range | Count | Statuses |
|---|---|---|
| ADR-001–ADR-049 | 50 | (no Status line) 1, Accepted 48, Superseded 1 |
| ADR-050–ADR-099 | 50 | Accepted 50 |
| ADR-100–ADR-149 | 50 | Accepted 50 |
| ADR-150–ADR-199 | 50 | Accepted 49, Superseded 1 |
| ADR-200–ADR-249 | 50 | Accepted 49, Superseded 1 |
| ADR-250–ADR-268 | 19 | Accepted 18, Superseded 1 |
