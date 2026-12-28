# Nirman Schemas

This document is the single location of every fenced field-list schema of the Nirman specification (ADR-220). A schema block holds no authority of its own: the **Owner** line names the Build Spec (BS) or Technical Architecture (TA) section that owns the schema, and the block carries that section's precedence. **Contract** names the ContractId of the owning section in the build spec §67.8 registry, or `—` when the section is not a contract authority. **Projected at** lists the other sections that carried this block before the migration; each of them, and the owner, now carries a projection line of the form `> **Schema projection:** ` naming this section. Where the Build Spec and the Technical Architecture both carried a fence for one name, the block below is the merged one: the larger field set, the more specific type annotations, and every comment of the other copy kept in parentheses. A field line ending with `(<document> §x addition; build spec §67.11)` names a field that only the other document's copy carried; it is part of the block, and a field count stated by the owning document (build spec §80.2) refers to the lines without that marker. Field names, types, comments, and the field-count claims of build spec §80.2 were verified against these blocks by `tools/verify_contract_graph.py`, which is now archived under `attic/` (ADR-269); keeping them in agreement is the implementing agent's responsibility, recorded against the tests that enforce it. A citation of the form `SCHEMAS §N.k` resolves against this document; a bare `§N` inside a block was qualified with its origin document when the block moved.

Group 1 holds schemas owned by the Build Spec in owner-section order; group 2 holds schemas owned by the Technical Architecture; group 3 holds the `CanonicalSchemaRegistry` list (ADR-189). Six numbers in group 1 are reserved and hold no block: the schemas formerly numbered 1.79 and 1.80 are retired local-decision schemas; the schemas formerly numbered 1.83 through 1.86 are Technical-Architecture-owned and now sit at the end of group 2 as `§2.134`–`§2.137`. These gaps remain in place rather than renumbering the blocks that followed them, which would churn citations without changing schema meaning. Group 2 also reserves 2.129, whose local-decision profile schema was retired.

## 1. Schemas owned by the Build Spec

### 1.1 AndroidCapabilityProfile

**Owner:** BS §5.7.1 · **Contract:** CONTRACT.RUNTIME.SCOPE · **Projected at:** —

```text
AndroidCapabilityProfile
- profileId
- capabilityIds
- technologyComposition
- toolchainLock
- androidApiLevels
- deviceMatrix
- requiredEnvironment
- fixtureIds
- knownExclusions
- brandingAndAssetRequirements
- repositoryTrustRequirement
- environmentIdentity
- requiredIntegrationStates
- signingPolicy
- reproducibilityLevel
- testIds
- evidenceReportIds
- status: derived build spec §5.6 status (SUPPORTED | SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS | DEGRADED | USER_REQUIRED | UNAVAILABLE | PLANNED)
- adapterId
- adapterVersion
- technologyPlanHash
- buildStrategyId
- previewStrategyId
- runtimeStrategyId
- validationStrategyId
- certifiedRevision
```

### 1.2 PackagingProfile

**Owner:** BS §5.7.3 · **Contract:** CONTRACT.RUNTIME.SCOPE · **Projected at:** —

```text
PackagingProfile
- profileId
- requiredArtifacts: APK | APK_AND_AAB
- buildVariant
- signingPolicy
- reproducibilityPolicy
- requiredInstallabilityChecks
- requiredEvidenceKinds
```

### 1.3 IntegrationOperationality

**Owner:** BS §5.7.5 · **Contract:** CONTRACT.RUNTIME.SCOPE · **Projected at:** TA §36.4

```text
IntegrationOperationality
- integrationId
- required: boolean
- endpointIdentity
- credentialReference
- schemaVersion
- policyProfile
- connectivityState: UNKNOWN | UNREACHABLE | REACHABLE
- authenticationState: NOT_REQUIRED | UNKNOWN | INVALID | AUTHENTICATED
- availabilityState: UNKNOWN | UNAVAILABLE | AVAILABLE | DEGRADED
- functionalState: UNKNOWN | NON_FUNCTIONAL | FUNCTIONAL
- acceptanceState: NOT_REQUIRED | UNKNOWN | NOT_ACCEPTED | ACCEPTED
- aggregateState: NOT_REQUIRED | SPECIFIED | CONFIGURED | REACHABLE |
                  FUNCTIONAL | DEGRADED | USER_REQUIRED | UNAVAILABLE |
                  BLOCKED | UNKNOWN
- healthEvidenceId
- authenticationEvidenceId
- functionalEvidenceId
- acceptanceEvidenceId
- lastObservedAt
- invalidatedBy
```

### 1.4 ProviderContextEnvelope

**Owner:** BS §5.7.8 · **Contract:** CONTRACT.RUNTIME.SCOPE · **Projected at:** —

```text
ProviderContextEnvelope
- dataClassification
- providerPolicyId
- selectedContextIds
- redactionPolicyId
- userApprovalPolicyId
- allowedPurpose
- retentionPolicy
- transmissionDecision: ALLOWED | REDACTED | USER_REQUIRED |
                         BLOCKED | NOT_TRANSMITTED
- providerRequestId
```

### 1.5 SigningIdentityBinding

**Owner:** BS §5.7.9 · **Contract:** CONTRACT.RUNTIME.SCOPE · **Projected at:** TA §36.5

```text
SigningIdentityBinding
- artifactHash
- applicationId
- versionCode
- certificateFingerprint
- signingScheme
- keystoreIdentity
- buildVariant
- signingPolicyVersion
- inspectionEvidenceId
```

### 1.6 ContractCompatibility

**Owner:** BS §5.7.9 · **Contract:** CONTRACT.RUNTIME.SCOPE · **Projected at:** TA §36.1

```text
ContractCompatibility
- fromVersion
- toVersion
- compatibleRead
- compatibleWrite
- migrationRequired
- evidenceInvalidationPolicy
- runtimeRestartRequired
- acceptanceFixtureIds
```

### 1.7 Project

**Owner:** BS §11.1 · **Contract:** — · **Projected at:** —

```text
Project
- id
- name
- rootPath
- projectType
- framework
- targetPlatforms          # invariant: must equal exactly ["android"]
- createdAt
- updatedAt
- activeCheckpointId
- providerProfileId
- policyId                 # the project's Autonomous-build policy instance (BS §23.7; ADR-226)
```

### 1.8 AgentTask

**Owner:** BS §11.3 · **Contract:** — · **Projected at:** —

```text
AgentTask
- id
- projectId
- userRequest
- specification
- acceptanceCriteria
- plan
- status
- currentStep
- attemptCount
- tokenUsage
- createdAt
- completedAt
- failureReason
```

**Invariants:**

- `userRequest` is the original user-authored request, captured for
  provenance and continuation. It is **not** a prompt-template object and
  is **not** the assembled provider/model instruction.
- The runtime MUST preserve `userRequest` as the task's originating
  request and MUST NOT mutate or reinterpret it as an internal model
  instruction. Internal model instructions are separate implementation
  artifacts assembled from role instructions, the
  `IntentSynthesisPromptContract`, policy constraints, retrieved context,
  task state, evidence, and provider/model requirements (build spec §80.8).
- `specification` is the normalized task and goal specification derived
  from `userRequest` and subsequent refinement; it is the runtime's
  working representation, not the user's literal words.

### 1.9 ActionRecord

**Owner:** BS §11.4 · **Contract:** — · **Projected at:** —

```text
ActionRecord
- id
- taskId
- actionType
- argumentsSummary
- approvalStatus
- startedAt
- completedAt
- exitCode
- outputSummary
- affectedFiles
```

### 1.10 Checkpoint

**Owner:** BS §11.5 · **Contract:** — · **Projected at:** —

```text
Checkpoint
- id
- projectId
- taskId
- tier: FILE | TASK
- parentCheckpointId
- workspaceId
- leaseId
- revisionReference
- sourceFingerprint
- filePaths
- contentHashes
- previewRevisionId
- validationSnapshotId
- restoreReference
- validity: VALID | STALE | INVALIDATED
- knownGood: boolean
- retentionClass: INITIAL | LAST_KNOWN_GOOD | RECOVERY_REFERENCED | RECENT | PRUNABLE
- evidenceIds
- description
- createdAt
```

### 1.11 TaskResult

**Owner:** BS §23.9 · **Contract:** CONTRACT.RUNTIME.SKILL · **Projected at:** —

```text
TaskResult
- taskId
- status
- summary
- changedFiles
- createdFiles
- deletedFiles
- commandsRun
- testsRun
- screenshots
- checkpoints
- warnings
- unresolvedIssues
- frontierDelta: list of { frontierItemId, fromState, toState, evidenceId }
- remainingUnproven: list of frontierItemId
- workerHandoffs: WorkerHandoff[]
- providerAndModel
- tokenUsage
- estimatedCost
- duration
- confidence
```

### 1.12 SkillPackage

**Owner:** BS §23.11 · **Contract:** CONTRACT.RUNTIME.SKILL · **Projected at:** TA §19.1

```text
SkillPackage
- skillId
- name
- description
- version
- scope: built_in | user | project
- compatibleWorkerRoles
- triggerConditions
- requiredTools
- requiredCapabilities
- conditionalCapabilities: (optional; capabilities required only for a named subset of the skill's steps, keyed by that subset — build spec §79.7)
- permissionRequests
- inputSchema
- outputSchema
- sourcePath
- scanStatus
- trustStatus
- enabled
- installedAt
- lastUsedAt
```

**Canonical count authority.** The numbers that appear in these documents name four distinct things and MUST NOT be conflated:

- `SkillInventoryCount` = the number of discoverable `/skills/*/SKILL.md` packages on disk. The v1 baseline is ninety-two; this is a runtime-loader fact, not a capability count.
- `CapabilityRegistry` size = the number of registered capability contracts in BS §5.7 (twenty-eight). Capabilities are normative product abilities with required contracts, test identity, and evidence identity; they are not skill packages.
- `SkillPackage` = one admitted skill (one `SKILL.md` plus its `skill.json` manifest). A skill names `requiredCapabilities` (drawn from the closed capability-id vocabulary of BS §79.7) and an open `requiredTools` vocabulary; it is a reusable worker instruction package, not a capability.
- `SkillInvocation` = one runtime use of an admitted skill, recorded as `SkillInvocationRecord`. Invocation count is telemetry, not a count of skills or capabilities.

A document that cites a count MUST name which of these four it means. "Twenty-eight" names two of them in this corpus — the `CapabilityRegistry` size above and the `EvidenceRecord` field count (BS §80.2; nirman-schemas.md §2.19) — so a document citing twenty-eight MUST say which of the two it means. Neither meaning is a skill, skill-package, or invocation count.

### 1.13 WorkerMessage

**Owner:** BS §26.2 · **Contract:** — · **Projected at:** TA §6.2

```text
WorkerMessage
- messageId
- taskId
- taskNodeId: string (uuid)
- contractId: (technical architecture §6.2 addition; build spec §67.11)
- senderWorkerId
- recipientWorkerId or broadcastTopic
- messageType
- correlationId
- sequenceNumber
- payload
- evidenceReferences
- requiresAcknowledgement
- createdAt
- expiresAt
- protocolVersion
- deliveryState: PERSISTED | DISPATCHED | ACKED | REJECTED | DEAD_LETTERED
- deliveryAttempt
- deduplicationKey
- orderingKey
- priority: CONTROL | NORMAL | BULK
- deliveredAt
- scopeId
- parentScopeId
- delegationChainId
- causationId
- replyTo
- graphRevision
- executionEpochId
- expectedSequence
- processingState: RECEIVED | ACCEPTED | APPLIED | REJECTED | DEFERRED
- ackDeadline
- nextAttemptAt
- lastAttemptAt
- failureCode
- quarantineReason: string?
- quarantinedAt: timestamp?
```


### 1.14 AutonomousAndroidSession

**Owner:** BS §29.2 · **Contract:** — · **Projected at:** TA §34

```text
AutonomousAndroidSession
- sessionId
- userGoal
- screenshotsAndAssets
- applicationContract
- visualSpecification
- technologyPlan
- taskGraph
- workerRegistry
- terminalSessions
- sandboxProfile
- activeProjectRevision
- previewState
- checkpoints
- validationState
- recoveryState
- artifactState
- completionState: CompletionState (build spec §5.7.2)
- providerMode: SessionProviderMode (build spec §5.7.2)
```

### 1.15 StructuredPatch

**Owner:** BS §43.2 · **Contract:** — · **Projected at:** —

```text
StructuredPatch
- patchId
- contextId
- baseRevision
- targetSymbolIds
- anchorHashes: list of { anchorId, contentHash, byteRange }
- premises: list of { symbolId, declarationKind, qualifiedName, signatureHash, observedFidelity: STRUCTURAL | EXACT }
- operations
- proposedBy
```

### 1.16 ContextPackage

**Owner:** BS §53.3 · **Contract:** CONTRACT.RUNTIME.CONTEXT · **Projected at:** —

```text
ContextPackage
- contextId
- contextRevision
- goalRevision
- planRevision
- projectRevision
- evidenceRevision
- workingSetId
- requiredItems
- activeItems
- supportingItems
- historicalItems
- excludedItems
- includedPaths
- excludedPaths
- summaries
- tokenEstimates
- redactions
- selectionScores
- fidelityMap
- semanticAnchors
- temporalAnchors
- evidenceFrontier
- uncertainties
- failureFingerprints
- capacityAllocation
- selectionReasons
- omittedForCapacity
- attentionProfileRef
- placementPlan
- attendabilityMap
- recallProbes
- cacheReferences
- integrityHash
```

### 1.17 WorkingSet

**Owner:** BS §53.5 · **Contract:** CONTRACT.RUNTIME.CONTEXT · **Projected at:** —

```text
WorkingSet
- workingSetId
- requiredContext
- activeContext
- supportingContext
- historicalContext
- excludedContext
- semanticAnchors
- temporalAnchors
- evidenceAnchors
```

### 1.18 AttentionReliabilityProfile

**Owner:** BS §53.11 · **Contract:** CONTRACT.RUNTIME.CONTEXT · **Projected at:** TA §19.2

```text
AttentionReliabilityProfile
- profileId: string
- providerProfileId: string
- modelId: string
- source: DECLARED | PROBED | LEARNED | UNPROFILED
- declaredContextTokens: usize
- reliableLiteralSpanTokens: usize?
- reliableGistSpanTokens: usize?
- positionalRecall: PositionalRecallCell[]
- multiNeedleRecall: { needleCount: usize, passRate: float }?
- distractorSensitivity: LOW | MEDIUM | HIGH | UNKNOWN
- postCompactionRetention: float?
- toolResultRecallDecay: float?
- supportsPrefixCaching: bool
- supportsStructuredCache: bool
- lastProbedAt: timestamp?
- probeFixtureId: string?
- evidenceIds: string[]
- confidence: HIGH | MEDIUM | LOW
```

### 1.19 SemanticReservation

**Owner:** BS §54.2 · **Contract:** CONTRACT.RUNTIME.RESERVATION · **Projected at:** —

```text
SemanticReservation
- reservationId
- workerId
- taskId
- surfaceKind: symbol | route | schema_table | resource_id | permission | dependency | build_config
- surfaceIdentifier
- intent: read_stable | modify | delete | create
- grantedAt
- expiresAt
- renewedAt
- state: granted | renewed | released | expired | revoked
```

### 1.20 E2EScenario

**Owner:** BS §56.2 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
E2EScenario
- scenarioId
- requirementIds
- preconditions
- seedData
- steps: ordered UI, system, and user-like interaction actions
- assertions
- interactionMethod
- observedState
- expectedPersistedState
- teardown
- devices
- deterministic: true | false
- coverageDimensions
- applicableInvariants
- metamorphicRelations
- faultInjectionPlan
- baselineScenarioRunId
- failingScenarioRunId
- repairedScenarioRunId
- regressionScenarioRunIds
- determinismStatus: DETERMINISTIC | FLAKY | NONDETERMINISTIC
- evidenceValidity
```

### 1.21 DeviceMatrixEntry

**Owner:** BS §59.2 · **Contract:** CONTRACT.RUNTIME.DEVICE_MATRIX · **Projected at:** —

```text
DeviceMatrixEntry
- deviceId
- kind: emulator
- apiLevel
- formFactor: phone | tablet | foldable
- density
- screenSize
- abi
- availability: available | unavailable | user_required
- role: primary | secondary | optional
```

### 1.22 ExternalTrigger

**Owner:** BS §60.2 · **Contract:** CONTRACT.RUNTIME.TRIGGER · **Projected at:** —

```text
ExternalTrigger
- triggerId
- source: schedule | filesystem | version_control | manual_api | external_webhook
- authenticationMethod
- projectScope
- allowedGoalKinds
- permissionCeiling
- rateLimit
- requiresApproval: true | false
- enabled
- lastFiredAt
```

### 1.23 RuntimeDirective

**Owner:** BS §61.2 · **Contract:** CONTRACT.RUNTIME.DIRECTIVE · **Projected at:** —

```text
RuntimeDirective
- directiveId
- issuedAt
- issuedBy: user | policy
- kind: constrain | reprioritize | forbid | require | refocus | halt_surface
- target: goal | task | worker | surface | capability
- statement
- bindingScope: remainder_of_session | current_task | until_revoked
- acknowledgedAt
- effectOnPlan
```

### 1.24 RegressionCase

**Owner:** BS §62.2 · **Contract:** CONTRACT.RUNTIME.LOCALIZATION · **Projected at:** —

```text
RegressionCase
- caseId
- failingAssertionOrScenario
- lastKnownPassingRevision
- currentFailingRevision
- candidateChanges: ordered mutation records between the two revisions
- affectedSurfaces
- localizationMethod: impact_graph | history_correlation | bisect
- identifiedCause
- confidence
```

### 1.25 ResourceProfile

**Owner:** BS §64.2 · **Contract:** CONTRACT.RUNTIME.PROFILING · **Projected at:** —

```text
ResourceProfile
- operationClass: gradle_build | gradle_incremental | emulator_boot | instrumentation_run | apk_package | provider_call | static_analysis
- projectFingerprint
- hostFingerprint
- samples
- medianDuration
- p90Duration
- peakMemory
- peakCpu
- diskDelta
- failureRate
- lastUpdatedAt
```

### 1.26 CandidateBranch

**Owner:** BS §65.2 · **Contract:** CONTRACT.RUNTIME.SPECULATION · **Projected at:** TA §88.2

```text
CandidateBranch
- branchId
- parentRevision
- approach
- isolatedWorkspace
- resourceRequirements
- validationPlan
- outcome: pending | validated | failed | abandoned
- comparableMetrics
- selectedAsWinner: true | false
```

### 1.27 ReasoningArtifact

**Owner:** BS §66.2 · **Contract:** CONTRACT.RUNTIME.REASONING · **Projected at:** TA §71.3

```text
ReasoningArtifact
- artifactId: uuid
- cycleId: uuid
- taskId: uuid
- producedAtEventId: int
- objective: text
- assumptions: text[]
- activeConstraints: constraintId[]
- lockedDecisions: decisionId[]
- hypotheses: hypothesisId[] (build spec §66.2: HypothesisRef[])
- alternativesConsidered: { strategy, rejectionReason }[]
- selectedStrategy: text
- selectionBasis: { kind: evidence | constraint | failure_signature | policy, ref }[]
- confidence: float
- uncertainties: text[]
- expectedEffect: text
- nextAction: { capabilityId, arguments }
- requiredCapabilities: capabilityId[]
- delegationPlan: grantId[]
- validationPlan: { method, targetSurface }[]
```

### 1.28 ReflectionRecord

**Owner:** BS §66.5 · **Contract:** CONTRACT.RUNTIME.REASONING · **Projected at:** —

```text
ReflectionRecord
- reflectionId
- cycleId
- actionRef
- outcome: SUCCESS | PARTIAL | FAILURE | UNKNOWN
- expected
- observed
- deviation
- evidenceRefs
- rootCauseHypothesis
- confidence
- planImpact: none | revise_step | replan | change_strategy | escalate
- nextAction
```

### 1.29 Hypothesis

**Owner:** BS §66.6 · **Contract:** CONTRACT.RUNTIME.REASONING · **Projected at:** TA §71.5

```text
Hypothesis
- hypothesisId
- taskId: (technical architecture §71.5 addition; build spec §67.11)
- statement
- predictedObservation
- discriminatingTest: { method, targetSurface }
- state: CREATED | TESTED | SUPPORTED | REJECTED | SUPERSEDED
- supportingEvidenceRefs
- refutingEvidenceRefs
- supersededBy
- resultingRepairKind
- createdAtEventId: (technical architecture §71.5 addition; build spec §67.11)
```

### 1.30 CapabilityInvocation

**Owner:** BS §66.7 · **Contract:** CONTRACT.RUNTIME.REASONING · **Projected at:** TA §71.7

```text
CapabilityInvocation
- invocationId
- cycleId
- capabilityId
- kind: skill | tool | worker | swarm | session | analysis | packaging
- arguments
- requestedPermissions
- authorityDecision: granted | denied | requires_approval
- denialReason
- resourceReservation
- resultRef
- evidenceRefs: (technical architecture §71.7 addition; build spec §67.11)
- startedAt: (technical architecture §71.7 addition; build spec §67.11)
- endedAt: (technical architecture §71.7 addition; build spec §67.11)
```

### 1.31 DelegationGrant

**Owner:** BS §66.8 · **Contract:** CONTRACT.RUNTIME.REASONING · **Projected at:** TA §71.7

```text
DelegationGrant
- grantId
- parentAgentId
- childAgentId
- depth
- maxDepth
- capabilityCeiling: capabilityId[]
- resourceRequirements
- executionTimeout
- workspaceScope
- terminationPolicy
- issuedAtEventId: (technical architecture §71.7 addition; build spec §67.11)
- revokedAtEventId: (technical architecture §71.7 addition; build spec §67.11)
```

### 1.32 ExtensionDeclaration

**Owner:** BS §67.7 · **Contract:** CONTRACT.RUNTIME.INVARIANTS · **Projected at:** —

```text
ExtensionDeclaration
- contractId
- authoritySection
- extendingSection
- extensionType: adds_clauses | adds_schema | adds_component | adds_verification
- extendedClauses
- nonOverriddenClauses
```

### 1.33 DeliberationRecord

**Owner:** BS §68.2 · **Contract:** CONTRACT.RUNTIME.DELIBERATION · **Projected at:** TA §72.3

```text
DeliberationRecord
- deliberationId: uuid
- cycleId: uuid
- taskId: uuid
- effortLevelRequested: NORMAL | EXTENDED | DEEP | EXHAUSTIVE
- effortLevelGranted: NORMAL | EXTENDED | DEEP | EXHAUSTIVE
- grantDecisionReason: text
- escalationTriggerEventId: eventId | null
- objective: text
- question: text
- passCount: int
- toollessPassCount: int
- evidenceAcquisitionTriggers: { pass, trigger }[]
- hypothesesConsidered: hypothesisId[]
- hypothesesRejected: hypothesisId[]
- evidenceAcquired: evidenceRef[]
- evidenceDeltaByPass: { pass, evidenceRefs }[]
- alternativesConsidered: { strategy, rejectionReason }[]
- selectedStrategy: text
- rejectedStrategies: { strategy, refutingEvidenceRef }[]
- strategyRevisionRefs: evidenceRef[]
- refutationAttemptedByPass: { pass, attempted: true | false }[]
- uncertaintyBefore: float
- uncertaintyAfter: float
- confidenceBefore: float
- confidenceAfter: float
- continuationReasons: { pass, reason }[]
- reasonForTermination: text
- modelProfilesUsed: profileId[]
- providerRequestRefs: requestId[]
- reasoningUsage: {
    reasoningTokensReported,
    reasoningTokensEstimated,
    accountingStatus
  }
- resourceUsage: {
    reasoningTimeMs,
    modelRequests,
    wallClockMs
  }
- outcome: SUFFICIENT | NO_PROGRESS | ESCALATED | ABANDONED
```

### 1.34 SkillDeliberationProfile

**Owner:** BS §68.15 · **Contract:** CONTRACT.RUNTIME.DELIBERATION · **Projected at:** —

```text
SkillDeliberationProfile
- skillId
- minimumEffortLevel
- requiredEvidenceKinds
- requiredCritique: true | false
- preferredModelCapabilities
- requiredExecutionCapacity
- allowedDelegation
- failureStrategies
```

### 1.35 PreviewRevision

**Owner:** BS §69.4 · **Contract:** CONTRACT.RUNTIME.PROMPT_CONTRACT · **Projected at:** TA §73.3

```text
PreviewRevision
- previewRevisionId
- projectId
- projectRevisionId
- activeBranchId
- promotionLineage
- checkpointId
- sourceFingerprint
- contractVersion
- technologyPlanVersion
- assetManifestVersion
- buildVariant
- artifactId
- artifactFingerprint
- deviceId
- androidApiLevel
- emulatorSessionId
- applicationProcessId
- launchSessionId
- runtimeObservationId
- deviceStateFingerprint
- applicationStateFingerprint
- environmentStateFingerprint
- previewMode: COMPOSE_RELOAD | INCREMENTAL_APK_INSTALL | FULL_APK_REINSTALL | CONSERVATIVE_FULL_REINSTALL | HEADLESS_SMOKE | DIAGNOSTIC_SOURCE_ONLY | USER_REQUIRED | BLOCKED
- previewAuthorityState: REQUESTED | BUILDING | INSTALLING | LAUNCHING | OBSERVING | CONNECTED | STALE | INVALIDATED | LOST | BLOCKED
- executionTruth
- buildStatus
- installStatus
- launchStatus
- runtimeStatus
- validationStatus
- latestFrameSequence
- latestFrameStampId
- renderTransportGeneration
- createdAt
- observedAt
- invalidatedAt
- invalidatedReason
- evidenceIds
```

### 1.36 IntegrationBoundaryContract

**Owner:** BS §70 · **Contract:** CONTRACT.RUNTIME.INTEGRATION_BOUNDARY · **Projected at:** TA §74

```text
IntegrationBoundaryContract
- boundaryId
- integrationBoundaryVersion
- capabilityId
- sourceEntityRef
- destinationEntityRef
- boundaryKind: ipc | process | worker | workspace | persistence |
                 provider | device | artifact | external_service |
                 credential | signing | documentation
- sourceContractRef
- payloadSchemaRef
- responseSchemaRef
- protocolVersion
- adapterOrBridgeRef
- adapterOrBridgeVersion
- authorityRefs
- stateProjectionRefs
- operationRef
- transactionDomain: local | device | local_or_device | external_effect | none
- correlationId
- causationId
- idempotencyKey
- permissionProfileRef
- credentialReference
- lifecyclePolicyRef
- timeoutPolicy
- cancellationPolicy
- retryPolicy
- compatibilityRef
- observationRefs
- evidenceRequirements
- validationPolicyVersion
- downstreamEffectRefs
- invalidationDependencyRefs
- failureRecoveryRef
- applicability: required | optional | not_applicable
- notApplicableReason
```

### 1.37 PreviewSyncEvent

**Owner:** BS §71.1 · **Contract:** CONTRACT.RUNTIME.PREVIEW_SYNC · **Projected at:** —

```text
PreviewSyncEvent
- eventId
- eventSchemaVersion
- eventSequence
- occurredAt
- projectId
- goalId
- taskId
- sessionId
- workerRunId
- correlationId
- causationId
- boundaryId
- branchId
- candidatePreviewRevisionId
- eventType: INTENT_ACCEPTED | CONTRACT_VALIDATED | PLAN_RECORDED |
             CHECKPOINT_CREATED | SOURCE_REVISION_COMMITTED |
             BUILD_REQUESTED | BUILD_OBSERVED | ARTIFACT_OBSERVED |
             INSTALL_REQUESTED | INSTALL_OBSERVED | LAUNCH_OBSERVED |
             INTERACTION_OBSERVED | OBSERVATION_CAPTURED |
             VALIDATION_OBSERVED | RECOVERY_STARTED | CANDIDATE_FAILED |
             PREVIEW_INVALIDATED | PREVIEW_PROMOTED | STREAM_GAP |
             STREAM_RECONNECTED
- eventTruth: PREDICTED | SIMULATED | REQUESTED | OBSERVED | VERIFIED |
               STALE | INVALIDATED
- projectRevisionId
- checkpointId
- sourceFingerprint
- assetManifestVersion
- contractVersion
- technologyPlanVersion
- artifactId
- artifactFingerprint
- runtimeSessionId
- deviceId
- deviceStateFingerprint
- applicationStateFingerprint
- environmentStateFingerprint
- operationRef
- observationRefs
- evidenceRefs
- validationRef
- failureRecoveryRef
- emittedBy
- authorityClass: DECLARATIVE | PLANNED | EXECUTION_OBSERVED |
                  RUNTIME_OBSERVED | EVIDENCE_BACKED | VALIDATED | CERTIFIED
- payload
- emittedAt
- previewSurfaceId
- previewSurfaceSessionId
- renderTransportId
- renderTransportVersion
- inputChannelId
- inputChannelVersion
- viewportStateFingerprint
```

### 1.38 PreviewProjection

**Owner:** BS §71.1 · **Contract:** CONTRACT.RUNTIME.PREVIEW_SYNC · **Projected at:** —

```text
PreviewProjection
- projectionRevision
- goalState
- executionState
- sourceState
- buildState
- artifactState
- installationState
- runtimeState
- deviceState
- interactionState
- validationState
- evidenceState
- recoveryState
- promotionState
- displayState
```

### 1.39 PreviewProjectionReducer

**Owner:** BS §71.1 · **Contract:** CONTRACT.RUNTIME.PREVIEW_SYNC · **Projected at:** —

```text
PreviewProjectionReducer
- reducerId
- reducerVersion
- projectId
- taskId
- lastAppliedEventSequence
- projectionRevision
- activePreviewRevisionId
- lastKnownGoodPreviewRevisionId
- candidatePreviewRevisionId
- lifecycleStage
- executionTruth
- buildStatus
- installStatus
- launchStatus
- runtimeStatus
- validationStatus
- streamStatus: CONNECTED | REPLAYING | STALE_STREAM | GAP_BLOCKED
- pendingEventSequences
- rejectedEventIds
- projectionDimensions
- quarantinedEventIds
- evidenceIds
- invalidationIds
- updatedAt
```

### 1.40 PreviewSyncEvidenceRecord

**Owner:** BS §71.1 · **Contract:** CONTRACT.RUNTIME.PREVIEW_SYNC · **Projected at:** —

```text
PreviewSyncEvidenceRecord
- evidenceId
- projectId
- taskId
- eventSequenceStart
- eventSequenceEnd
- projectionRevision
- previewRevisionId
- projectRevisionId
- checkpointId
- branchId
- deviceId
- runtimeSessionId: string | null
- artifactFingerprint
- stateFingerprints
- eventIds
- observationRefs
- evidenceRefs
- validationRefs
- invalidatedEvidenceIds
- recoveryEventIds
- promotionRecordRef: string | null
- certificationDecisionRef: string | null
- completionDecisionRef: string | null
- truth
- capturedAt
```

### 1.41 UIResponseEnvelope

**Owner:** BS §76.2 · **Contract:** CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE · **Projected at:** —

```text
UIResponseEnvelope
- responseId
- commandId
- correlationId
- causationId
- projectId
- taskIdOptional
- status: ACCEPTED | COMPLETED | REJECTED | DUPLICATE | STALE | CANCELLED | FAILED
- resultSchemaRefOptional
- resultRefOptional
- projectionSnapshotRefOptional
- eventRangeOptional
- authorityDecisionRef
- diagnosticRefOptional
- createdAt
```

### 1.42 UIErrorEnvelope

**Owner:** BS §76.2 · **Contract:** CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE · **Projected at:** —

```text
UIErrorEnvelope
- errorId
- commandId
- correlationId
- causationId
- code
- category: AUTHENTICATION | AUTHORIZATION | SCOPE | VALIDATION |
            STALE_PROJECTION | IDEMPOTENCY | NOT_FOUND | CONFLICT |
            ENVIRONMENT | PROVIDER | DEVICE | TIMEOUT | CANCELLATION |
            UNAVAILABLE | INTERNAL
- safeMessage
- retryable
- retryAfterOptional
- recoveryActionOptional
- diagnosticRef
- authorityDecisionRef
- sensitiveDataOmitted: boolean
- createdAt
```

### 1.43 EventSubscription

**Owner:** BS §76.3 · **Contract:** CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE · **Projected at:** —

```text
EventSubscription
- subscriptionId
- connectionId
- projectId
- taskIdOptional
- fromEventSequence
- snapshotRevisionOptional
- requestedProjectionKinds
- acknowledgedEventSequence
- heartbeatInterval
- maxBatchSize
- backpressurePolicy
- status: REQUESTED | ACTIVE | PAUSED | GAP | CLOSED
```

### 1.44 ContinuityDimensions

**Owner:** BS §77.1 · **Contract:** CONTRACT.RUNTIME.BACKGROUND_CONTINUITY · **Projected at:** —

```text
ContinuityDimensions
- uiConnectionState: CONNECTED | DISCONNECTED
- hostState: ONLINE | SUSPENDED | OFFLINE | RECOVERING
- deviceAvailabilityState: AVAILABLE | UNAVAILABLE | REATTACHING
- providerAvailabilityState: AVAILABLE | DEGRADED | UNAVAILABLE | USER_REQUIRED
- leaseState: HELD | EXPIRED | FENCED | REACQUIRING
- reconciliationState: NOT_REQUIRED | REQUIRED | IN_PROGRESS | RESOLVED | BLOCKED
```

### 1.45 BackgroundContinuityRecord

**Owner:** BS §77.2 · **Contract:** CONTRACT.RUNTIME.BACKGROUND_CONTINUITY · **Projected at:** —

```text
BackgroundContinuityRecord
- continuityId
- projectId
- taskId
- branchId
- lastDurableEventId
- lastCheckpointId
- supervisorInstanceId
- hostSessionId
- deviceSessionId
- providerSessionId
- productLifecycleStateRef
- continuityDimensions
- aggregateState: ACTIVE_BACKGROUND | UI_DISCONNECTED | HOST_SUSPENDED |
                  HOST_OFFLINE | EMULATOR_UNAVAILABLE | PROVIDER_UNAVAILABLE |
                  RECOVERING | RECONCILING | USER_REQUIRED | SAFELY_FAILED |
                  COMPLETED
- interruptionCause
- resumeEligibility: ELIGIBLE | WAIT_FOR_HOST | WAIT_FOR_EMULATOR |
                     WAIT_FOR_PROVIDER | RECONCILE_REQUIRED | USER_REQUIRED |
                     NOT_ELIGIBLE
- requiredRecoveryActions
- leaseReference
- fencingToken
- transitionEventId
- authorityDecisionId
- checkpointReference
- reconciliationReference
- lastKnownGoodReference
- evidenceStatus
- evidenceReferences
- stateVersion
- updatedAt
```

### 1.46 EnvironmentCapabilityRecord

**Owner:** BS §79.2 · **Contract:** CONTRACT.RUNTIME.PLATFORM_CAPABILITY · **Projected at:** —

```text
EnvironmentCapabilityRecord
- environment_id
- host_platform
- host_architecture
- target_platform
- target_architecture
- shell
- compiler, linker, sdk, runtime, build_tools, installer_tools
- native_dependencies
- tool_versions
- environment_fingerprint
- capability_results
- security_software_interference
- repair_attempts
- required_user_actions
- runtime_validation_available
- cross_compilation_available
- evidence_ids
```

### 1.47 ValidationEnvironment

**Owner:** BS §79.8 · **Contract:** CONTRACT.RUNTIME.PLATFORM_CAPABILITY · **Projected at:** —

```text
ValidationEnvironment
- environment_id
- platform
- architecture
- toolchain
- runtime
- available_tools
- available_emulator_profiles
- isolation_profile
- network_policy
- fingerprint
- health
- lease
```

### 1.48 AndroidTechnologyPlan

**Owner:** BS §80.5.1 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** TA §10.5

```text
AndroidTechnologyPlan
- planId: string (uuid)
- projectId: string (uuid)
- revision: string (hash)
- capabilityProfileId: string (AndroidCapabilityProfile identity, build spec §5.7.1; the composition and toolchainLock this plan resolves to)
- requestedCapabilities: string[] (CAP.ANDROID.* identifiers the goal requires)
- selectedLanguages: ("kotlin" | "java" | "cpp" | "c")[]
- uiSystem: ("jetpack_compose" | "android_views" | "mixed")?
- nativeModules: string[] (Maven coordinates)
- buildSystem: ("gradle_kotlin" | "gradle_groovy")?
- gradleVersion: string (semver)?
- agpVersion: string (semver)?
- kotlinVersion: string (semver)?
- compileSdk: integer?
- targetSdk: integer?
- minSdk: integer?
- ndkVersion: string (semver)?
- cmakeVersion: string (semver)?
- packageId: string (reverse-domain)?
- versionCode: integer?
- versionName: string (semver)?
- permissions: string[] (Android permission names)
- features: string[] (Android feature names)
- services: string[] (service class names)
- dependencies: string[] (Maven coordinates)
- testFrameworks: string[] (e.g., "junit", "espresso", "compose_ui_test")
- validationPlan: string? (ValidationPlanner plan identity, TA §58.9)
- rationale: string (human-readable explanation of technology choices)
- confidence: float (0.0-1.0)
- alternativesConsidered: { technology: string, rejectionReason: string }[]
- lockedAt: timestamp
- lockedBy: string (worker or authority ID)
```

### 1.49 VisualSpecification

**Owner:** BS §80.5.2 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** —

```text
VisualSpecification
- specId: string (uuid)
- projectId: string (uuid)
- revision: string (hash)
- sourceScreenshotRefs: string[] (screenshot IDs)
- screens: ScreenSpec[]
- colorSystem: ColorSystem?
- typography: TypographySpec?
- spacing: SpacingSpec?
- componentLibrary: string?
- interactionPatterns: string[]
- accessibilityRequirements: string[]
- uncertainty: { area: string, confidence: float, question: string }[]
- lockedAt: timestamp
- lockedBy: string (worker or authority ID)
```

### 1.50 ScreenSpec

**Owner:** BS §80.5.2 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** —

```text
ScreenSpec
- screenId: string (uuid)
- name: string
- route: string?
- components: ComponentSpec[]
- layout: LayoutSpec?
- interactions: InteractionSpec[]
- states: ScreenState[]
```

### 1.51 ComponentSpec

**Owner:** BS §80.5.2 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** —

```text
ComponentSpec
- componentId: string (uuid)
- type: string (e.g., "button", "text", "image", "list")
- label: string?
- position: { x: float, y: float, width: float, height: float }
- style: string (style reference)
- behavior: string?
- accessibilityLabel: string?
```

### 1.52 InteractionSpec

**Owner:** BS §80.5.2 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** —

```text
InteractionSpec
- interactionId: string (uuid)
- trigger: string (e.g., "tap", "swipe", "long_press")
- action: string (e.g., "navigate", "toggle", "submit")
- target: string (screen or component ID)
```

### 1.53 ScreenState

**Owner:** BS §80.5.2 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** —

```text
ScreenState
- stateId: string (uuid)
- name: string (e.g., "loading", "empty", "error", "loaded")
- conditions: string[]
- components: ComponentSpec[] (overrides for this state)
```

### 1.54 AndroidConstructionContract

**Owner:** BS §80.5.3 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** —

```text
AndroidConstructionContract
- contractId: string (uuid)
- projectId: string (uuid)
- revision: string (hash)
- displayName: string
- packageId: string (reverse-domain)
- namespace: string
- versionCode: integer
- versionName: string (semver)
- description: string
- brandingIntent: string?
- privacyClassification: ("public" | "internal" | "confidential" | "restricted")
- originalRequest: string
- screenshotRefs: string[]
- explicitConstraints: string[]
- requirementIds: string[] (canonical ConstraintRegistry requirement IDs)
- assumptions: string[]
- unresolvedAmbiguities: string[]
- features: FeatureModel[]
- screens: ScreenSpec[]
- dataModel: DataModel?
- integrations: IntegrationSpec[]
- technologyPlanRef: string (planId)
- validationModel: ValidationModel?
- artifactModel: ArtifactModel?
- lockedAt: timestamp
- lockedBy: string (worker or authority ID)
```

### 1.55 FeatureModel

**Owner:** BS §80.5.3 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** —

```text
FeatureModel
- featureId: string (uuid)
- name: string
- description: string
- userStory: string
- dependencies: string[] (feature IDs)
- mandatory: boolean
- acceptanceTests: string[]
- affectedScreens: string[] (screen IDs)
```

### 1.56 DataModel

**Owner:** BS §80.5.3 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** —

```text
DataModel
- entities: EntitySpec[]
- relationships: RelationshipSpec[]
- persistenceStrategy: ("room" | "sqlite" | "datastore" | "encrypted" | "network_cache" | "composed")
- migrationRules: string[]
- corruptionRecovery: string?
- seedDataPolicy: ("empty" | "fixture" | "none")
- encryptionRequirements: string?
```

### 1.57 IntegrationSpec

**Owner:** BS §80.5.3 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** —

```text
IntegrationSpec
- integrationId: string (uuid)
- name: string
- kind: ("api" | "auth" | "notification" | "storage" | "camera" | "location" | "bluetooth" | "nfc" | "payment" | "maps" | "biometric")
- endpointIdentity: string?
- authState: ("not_required" | "configured" | "authenticated")
- credentialReference: string? (keychain ref)
- requestSchemaRef: string?
- responseSchemaRef: string?
- errorSchemaRef: string?
- offlinePolicy: string?
- retryPolicy: string?
- timeoutPolicy: string?
- idempotencyPolicy: string?
- privacyPolicy: string?
- networkPolicy: string?
- functionalScenarioIds: string[]
```

### 1.58 TaskGraph

**Owner:** BS §80.5.4 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** TA §23.1

```text
TaskGraph
- graphId: string (uuid)
- projectId: string (uuid)
- sessionId: string (uuid)
- goalContractId: string (AndroidConstructionContract identity)
- revision: string (hash)
- phases: TaskPhase[]
- dependencies: { fromPhase: string, toPhase: string }[]
- workers: WorkerAssignment[]
- completionConditions: string[]
- lastValidatedCheckpoint: string? (checkpoint id)
- completionEvaluation: string? (CompletionDecision reference)
- createdAt: timestamp
- updatedAt: timestamp
- lockedAt: timestamp
- lockedBy: string (worker or authority ID)
- dependencySemantics: { toPhase: string, dependencyMode: ALL | ANY | QUORUM, quorumCount: integer?, failurePolicy: HARD | SOFT | INDEPENDENT }[]
- cancellationPolicy
- planRevision
- graphFence
```

The glossary identity for the field is `DependencySemantics`.


### 1.59 TaskPhase

**Owner:** BS §80.5.4 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** —

```text
TaskPhase
- phaseId: string (uuid)
- name: string
- description: string
- order: integer
- status: ("pending" | "active" | "completed" | "failed" | "blocked")
- tasks: TaskNode[]
- entryCriteria: string[]
- exitCriteria: string[]
```

### 1.60 TaskNode

**Owner:** BS §80.5.4 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** —

```text
TaskNode
- taskId: string (uuid)
- phaseId: string (uuid)
- kind: ("goal" | "requirement" | "worker_task" | "validation" | "checkpoint" | "approval" | "recovery_attempt" | "evidence")
- name: string
- description: string
- role: string (worker role)
- status: ("pending" | "ready" | "running" | "waiting_approval" | "waiting_resource" | "completed" | "failed" | "blocked" | "skipped" | "cancelled")
- dependencies: string[] (task IDs)
- inputRefs: string[]
- outputRefs: string[]
- validationPlan: string?
- attemptCount: integer
- maxAttempts: integer
- failureFingerprint: string?
- assignedWorker: string? (worker ID)
- startedAt: timestamp?
- completedAt: timestamp?
- joinPolicy: ALL | ANY | QUORUM | OPTIONAL
- quorumCount: integer?
- dependencyFailurePolicy: PROPAGATE | ISOLATE | ESCALATE
- deliveryAttemptPolicy: integer (1-8; default 3)
- planRevision
- executionEpochId
- staleOutcomePolicy: REJECT | REVALIDATE
```

The glossary identity for the field is `DeliveryAttemptPolicy`.


### 1.61 WorkerAssignment

**Owner:** BS §80.5.4 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** —

```text
WorkerAssignment
- assignmentId: string (uuid)
- workerId: string (uuid)
- taskId: string (uuid)
- role: string
- workspaceLease: string (lease ID)
- modelProfile: string (profile ID)
- status: ("assigned" | "active" | "completed" | "failed" | "released")
- attemptId: integer (monotonic assignment-attempt counter; 1 for the first assignment; incremented on re-lease)
- planRevision
- taskGraphRevision
- taskRevisionId
- assignmentValidity: CURRENT | INVALIDATED | REVALIDATION_REQUIRED
- invalidatedByRecordId?
- fencingEpoch
```


### 1.62 ProviderProfile

**Owner:** BS §80.5.5 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** BS §11.2, TA §24.2

```text
ProviderProfile
- providerProfileId: string (uuid)
- displayName: string
- compatibilityMode: ("openai_compatible" | "anthropic_compatible") (technical architecture §24.2: OPENAI_COMPATIBLE | ANTHROPIC_COMPATIBLE)
- protocol: ("chat_completions" | "responses" | "messages" | "custom")
- baseUrl: string (URL)
- apiKeySecretRef: string (credential ref, NOT the actual key)
- customHeadersSecretRefs: string[] (credential refs for sensitive headers, never header values)
- modelId: string
- visionModelId: string?
- reasoningModelId: string?
- organizationId: string?
- projectId: string?
- capabilities: ("text" | "vision" | "structured_output" | "tool_calling" | "reasoning")[]
- capabilityOverrides: { capability: string, enabled: boolean }[] (user overrides of discovered capabilities)
- attentionCapabilities: AttentionReliabilityProfile (TA §19.2; BS §53.11; carries declaredContextTokens, the physical context capacity)
- reasoningCapabilityProfile: ReasoningCapabilityProfile
- defaultReasoningEffort: ("normal" | "extended" | "deep" | "exhaustive")
- requestSettings: RequestSettings
- privacyPolicy: string?
- networkPolicy: string?
- enabled: boolean
- status: ("configured" | "reachable" | "authenticated" | "degraded" | "unavailable")
- lastConnectionTest: timestamp?
- createdAt: timestamp
- updatedAt: timestamp
- providerCircuitState: CLOSED | OPEN | HALF_OPEN
```


### 1.63 ReasoningCapabilityProfile

**Owner:** BS §80.5.5 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** TA §24.2

```text
ReasoningCapabilityProfile
- supportsNativeReasoning: (true | false | "unknown")
- supportedEffortLevels: ("normal" | "extended" | "deep" | "exhaustive")[] (technical architecture §24.2: NORMAL | EXTENDED | DEEP | EXHAUSTIVE[])
- maxReasoningTokens: integer? (provider capability metadata only — never a Nirman execution budget, authorization ceiling, or termination condition; usage against it is telemetry per build spec §72)
- reasoningUsage: ("reported" | "estimated" | "unavailable")
- effortParameterMapping: { effortLevel: string, providerParameters: object }[] (configuration metadata, never authority) (technical architecture §24.2: provider-specific normalized mapping)
- supportsPerRequestEffortChange: boolean
- supportsContinuation: (true | false | "unknown")
```

### 1.64 RequestSettings

**Owner:** BS §80.5.5 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** —

```text
RequestSettings
- temperature: float (0.0-2.0, default 0.7)
- maxTokens: integer?
- timeoutSeconds: integer (default 120)
- retryPolicy: RetryPolicy?
```

### 1.65 RetryPolicy

**Owner:** BS §80.5.5 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** —

```text
RetryPolicy
- maxRetries: integer (default 3)
- initialBackoffSeconds: float (default 1.0)
- maxBackoffSeconds: float (default 60.0)
- backoffMultiplier: float (default 2.0)
```

### 1.66 Content

**Owner:** BS §81.1 · **Contract:** CONTRACT.RUNTIME.CONTENT_INTELLIGENCE · **Projected at:** TA §85.1

```text
Content
- contentId
- projectId
- canonicalKey
- contentType
- sourceLocale
- supportedLocales
- currentRevisionId
- createdAt
- updatedAt
```

### 1.67 ContentRevision

**Owner:** BS §81.1 · **Contract:** CONTRACT.RUNTIME.CONTENT_INTELLIGENCE · **Projected at:** TA §85.1

```text
ContentRevision
- contentRevisionId
- contentId
- projectRevisionId
- requirementIds
- contentType
- locale
- key
- previousValue
- proposedValue
- placeholderSchema
- pluralizationModel
- localeFallback
- sourceLocale
- translationStatus
- terminologyReferences
- toneProfile
- brandVoiceProfile
- accessibilityContext
- sourceEvidenceIds
- transactionId
- validationStatus
- invalidatedBy
- contentProvenance
- approvalState
```

### 1.68 ContentDependency

**Owner:** BS §81.1 · **Contract:** CONTRACT.RUNTIME.CONTENT_INTELLIGENCE · **Projected at:** TA §85.1

```text
ContentDependency
- dependencyId
- contentId
- dependencyType
- dependencyIdentity
- dependencyRevision
- invalidationPolicy
```

### 1.69 Conversation

**Owner:** BS §82 · **Contract:** CONTRACT.RUNTIME.CONVERSATION_CONTEXT · **Projected at:** TA §86.1

```text
Conversation
- conversationId
- projectId
- messages
- attachments
- requirements: List<ConversationRequirementIndex>  // lineage index referencing canonical MemoryStore/ConstraintRegistry records
- requirementProposals: List<ConversationRequirement>  // conversation-local proposals; never canonical requirements
- decisions: List<ConversationDecisionIndex>        // lineage index referencing canonical ConstraintRegistry records
- decisionProposals: List<ConversationDecision>     // conversation-local proposals; never canonical locked decisions
- acceptedSuggestions
- rejectedSuggestions
- activeGoal
- projectRevisionId
- expectedProjectRevision
- conversationRevision
- taskLineage
- createdAt
- updatedAt
```

### 1.70 ConversationRequirement

**Owner:** BS §82 · **Contract:** CONTRACT.RUNTIME.CONVERSATION_CONTEXT · **Projected at:** TA §86.1

```text
ConversationRequirement
- proposalId
- proposedStatement
- proposedAcceptanceCriteria
- proposalStatus: PROPOSED | SUBMITTED | ADMITTED | REJECTED | WITHDRAWN
- canonicalRequirementId: string | null
- sourceMessageId
- sourceEvidenceIds
- proposedParentRequirementIds
- proposedDerivationKinds
- proposedBy
- submittedAt: timestamp | null
- resolvedAt: timestamp | null
```

### 1.71 ConversationDecision

**Owner:** BS §82 · **Contract:** CONTRACT.RUNTIME.CONVERSATION_CONTEXT · **Projected at:** TA §86.1

```text
ConversationDecision
- proposalId
- proposedStatement
- proposedRationale
- proposalStatus: PROPOSED | SUBMITTED | ADMITTED | REJECTED | WITHDRAWN
- canonicalDecisionId: string | null
- sourceMessageId
- sourceEvidenceIds
- proposedSupersedesDecisionIds
- proposedBy
- submittedAt: timestamp | null
- resolvedAt: timestamp | null
```

### 1.72 ConversationSuggestion

**Owner:** BS §82 · **Contract:** CONTRACT.RUNTIME.CONVERSATION_CONTEXT · **Projected at:** TA §86.1

```text
ConversationSuggestion
- suggestionId
- status
- proposedBy
- acceptedAt
- rejectedAt
- resultingTaskIds
```

### 1.73 ConversationAttachment

**Owner:** BS §82 · **Contract:** CONTRACT.RUNTIME.CONVERSATION_CONTEXT · **Projected at:** TA §86.1

```text
ConversationAttachment
- attachmentId
- contentHash
- mimeType
- sizeBytes
- storageOwner
- privacyClassification
- deletionStatus
- projectIsolation
- providerTransmissionPolicy
- revisionBinding
- createdAt
```

### 1.74 ChangeReportRecord

**Owner:** BS §83.1 · **Contract:** CONTRACT.RUNTIME.CHANGE_INTELLIGENCE · **Projected at:** TA §87.1

```text
ChangeReportRecord
- recordId
- transactionId
- projectId
- projectRevisionBefore
- projectRevisionAfter
- status: INCOMPLETE | COMPLETE | UNRESOLVED
- report: ChangeImpactReport | null
- failureDiagnostics: string | null
- createdAt
- updatedAt
```

### 1.75 ChangeImpactReport

**Owner:** BS §83.1 · **Contract:** CONTRACT.RUNTIME.CHANGE_INTELLIGENCE · **Projected at:** TA §87.1

```text
ChangeImpactReport
- reportId
- transactionId
- projectionStatus: COMPLETE
- projectRevisionBefore
- projectRevisionAfter
- requirementIds
- causeType: REQUIREMENT | GOAL | DIRECTIVE | REPAIR_CAUSE | APPROVED_ACTION
- causeId
- changed
- why
- files
- runtimeEffects
- testsAffected
- testsRun
- previewAffected
- evidenceInvalidated
- evidenceRetained
- verified
- unresolvedIssues
- recoveryActions
- recommendedNextStep
- recommendationSource
- recommendationBasis
- requiredAuthority
- generatedAt
- projectionVersion
```

### 1.76 ClarificationRecord

**Owner:** BS §69.11 · **Contract:** CONTRACT.RUNTIME.PROMPT_CONTRACT · **Projected at:** —

```text
ClarificationRecord
- clarificationId
- sessionId
- taskId
- category: PRIMARY_GOAL | NAVIGATION_STRUCTURE | DISTINGUISHING_BEHAVIOR | SECURITY_OR_PERSONAL_DATA
- question
- options
- recordedDefault
- defaultBasis: CONSERVATIVE | CONVENTIONAL | DERIVED_FROM_REFERENCE
- dependentRequirementIds
- askedAt
- answerWaitPolicyId
- answeredAt
- answer
- outcome: ANSWERED | PROCEEDED_ON_DEFAULT | USER_REQUIRED | WITHDRAWN
- automaticPathsAttempted: required when outcome is USER_REQUIRED; otherwise absent. list of { path: SCREEN_MODEL_PERCEPTION | SCREEN_GRAPH_DERIVATION | DEVICE_HYGIENE_DIALOG_HANDLING | GOLDEN_SNAPSHOT_DETERMINISM | CLARIFICATION_ANSWER_OR_PROCEED | CONTRACT_DOUBLE_BACKED_SERVICE | REPAIR_PATTERN_BEFORE_REASONING | SINGLE_WRITER_SHARED_SURFACE | PREVIEW_VALIDATION_DEVICE_RULE, reason: UNAVAILABLE | UNAUTHORIZED | UNSAFE | UNSUCCESSFUL, detail } (one entry per applicable automatic path actually attempted or evaluated before this decision, carrying the reason it did not apply; never a default enumeration of all nine)
- proceededAt
- replanDirectiveId
- createdAt
```

### 1.77 SharedSurfaceChangeRequest

**Owner:** BS §54.2 · **Contract:** CONTRACT.RUNTIME.RESERVATION · **Projected at:** —

```text
SharedSurfaceChangeRequest
- changeRequestId
- taskId
- requestingWorkerId
- sharedSurface: VERSION_CATALOG | SETTINGS_GRADLE | MODULE_BUILD_FILE | ANDROID_MANIFEST | NAVIGATION_GRAPH | DI_GRAPH | THEME | STRING_RESOURCES | PROGUARD_RULES
- changeKind: ADD_DEPENDENCY | BUMP_DEPENDENCY | ADD_MODULE | ADD_PERMISSION | ADD_COMPONENT | ADD_INTENT_FILTER | ADD_DESTINATION | ADD_BINDING | ADD_THEME_TOKEN | ADD_STRING | ADD_KEEP_RULE
- payload
- justification
- dependsOnChangeRequestIds
- state: REQUESTED | APPLIED | REJECTED | SUPERSEDED
- appliedByWorkerId
- appliedInTransactionId
- rejectionReason
- createdAt
- resolvedAt
```

### 1.78 LoopHeartbeat

**Owner:** BS §29.4 · **Contract:** — · **Projected at:** TA §57.4

```text
LoopHeartbeat
- heartbeatId
- taskId
- sessionId
- agentInstanceId
- loopId
- stateEntered: OBSERVE | UNDERSTAND | PLAN | SELECT_ACTION | AUTHORIZE | EXECUTE | OBSERVE_RESULT | UPDATE_STATE | EVALUATE_PROGRESS
- eventSequence
- progressDelta
- consecutiveEvidenceNotAcquired
- stampedAt
```

`stateEntered` carries the **coarse durable-projection vocabulary** of build spec §52.2, not the fine-grained cycle states of technical architecture §71.4. Every technical architecture §71.4 cycle state projects onto exactly one of these nine names through the total, surjective table in build spec §52.2, so a heartbeat exists for every cycle transition and `LOOP_HUNG` can always name a last coarse state. The fine state is recoverable from the accompanying kernel event, which records the technical architecture §71.4 state; the heartbeat is the supervisor's liveness projection and is deliberately coarser (ADR-230).

### 1.81 ConstructionRequirement

**Owner:** BS §42.1 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** TA §59.1

```text
ConstructionRequirement
- requirementId: string (uuid; canonical ConstraintRegistry identity)
- projectId: string
- contractId: string
- requirementRevision: integer
- applicableContractRevisions: string[] (AndroidConstructionContract.revision values)
- statement: string
- mandatory: boolean
- originKind: EXPLICIT | INFERRED
- sourceFeatureIds: string[]
- sourceMessageIds: string[]
- sourceEvidenceIds: string[]
- parentRequirementIds: string[]
- derivationKinds: (INFERRED_COMPANION | SPLIT | MERGE)[]
- acceptanceCriteria: string[]
- admissionSourceId: string
- admittedByAuthority: string (ConstraintRegistry)
- admittedAt: timestamp
- state: ACTIVE | SUPERSEDED | INVALIDATED
- supersedes: string[]
- supersededBy: string[]
- createdAt: timestamp
- updatedAt: timestamp
```


### 1.82 LockedDecision

**Owner:** BS §42.1 · **Contract:** CONTRACT.RUNTIME.AUTHORITY · **Projected at:** TA §59.1

```text
LockedDecision
- decisionId: string (uuid; canonical ConstraintRegistry identity)
- decisionRevision: integer
- projectId: string
- statement: string
- rationale: string
- scope: PROJECT | CONTRACT | REQUIREMENT | EXECUTION_POLICY
- sourceMessageIds: string[]
- sourceEvidenceIds: string[]
- sourceProposalIds: string[]
- state: ACTIVE | SUPERSEDED | INVALIDATED
- supersedes: string[]
- supersededBy: string[]
- admittedByAuthority: string (ConstraintRegistry)
- admittedAt: timestamp
- createdAt: timestamp
- updatedAt: timestamp
```

### 1.87 CycleDecisionTrace

**Owner:** BS §80.4.6 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** TA §58.1

```text
CycleDecisionTrace
- traceId: uuid
- cycleId: uuid
- taskId: uuid
- sessionId: uuid
- decidedAtEventId: integer
- inputsUsed:
    reflectionOutcome: SUCCESS | PARTIAL | FAILURE | UNKNOWN
    reflectionPlanImpact: none | revise_step | replan | change_strategy | escalate
    evidenceFrontierHash: string
    recoveryAttemptCount: integer
    recoveryLevelApplicable: integer
    pendingDirectiveIds: string[]
    openHypothesisIds: string[]
    untestedDiscriminatingTestRefs: string[]
    trajectoryAssessmentRef: string?
    trajectoryTriggerKind: string?
    premiseInvalidationRef: string?
    resourcePressureResponse: string
    decisionNodeRef: string?
    cancelRequested: boolean
- orderedCriteriaEvaluated: integer[]
- firstMatchingCriterion: integer
- selectedBranch: continue | repair | replan | delegate | branch | terminate
- terminalOutcome: COMPLETED | BLOCKED | WAITING | RECOVERED | SAFELY_FAILED | ESCALATED
- terminatesGoal: boolean
- goalLevelTerminalConditionRef: integer?
- cycleTerminationReason: string?
- decisionProcedureId: string
- decisionProcedureVersion: string
- recordedAt: timestamp
```

`orderedCriteriaEvaluated` is the list of criterion numbers tested, in order, before the match, which makes the ordering claim of build spec §80.4.6 auditable after the fact. `firstMatchingCriterion` is the row that matched, and it is the only row consulted after the match. `terminalOutcome` is populated only when `selectedBranch == terminate`. Exactly one of `goalLevelTerminalConditionRef` and `cycleTerminationReason` is populated: the former is required when `terminatesGoal` is true and carries a build spec §27.10 condition number 1–5; the latter is required when `terminatesGoal` is false and is `USER_DECISION_PENDING` for the unresolved-`DecisionNode` row or `RECOVERED_AWAITING_NEXT_CYCLE` for the recovered row. This is what makes the two-anchor terminal obligation checkable: a terminal that ends the goal names the condition that ended it, and a terminal that ends only the cycle names the reason it stopped.

## 2. Schemas owned by the Technical Architecture

### 2.1 TaskContract

**Owner:** TA §6.1 · **Contract:** — · **Projected at:** —

```text
TaskContract
- contractId
- parentTaskId
- workerRole
- objective
- acceptanceCriteria
- allowedPaths
- forbiddenPaths
- allowedTools
- deniedTools
- modelProfile
- resourceRequirements
- inputReferences
- dependencyContracts
- expectedOutputSchema
- deadline
```

### 2.2 AndroidDeviceProfile

**Owner:** TA §10.2 · **Contract:** — · **Projected at:** —

```text
AndroidDeviceProfile
- name
- platformVersion
- apiLevel
- architecture
- width
- height
- density
- orientation
- locale
- permissions
- networkProfile
```

### 2.3 InteractionExecutor

**Owner:** TA §10.2 · **Contract:** — · **Projected at:** —

```text
InteractionExecutor
- interactionId
- scenarioId
- deviceId
- artifactFingerprint
- applicationStateFingerprintBefore
- action
- interactionMethod
- targetIdentity
- inputDataClass
- observedResult
- applicationStateFingerprintAfter
- screenshotEvidenceId
- uiHierarchyEvidenceId
- logEvidenceId
- createdAt
```

### 2.4 Device

**Owner:** TA §10.3 · **Contract:** — · **Projected at:** —

```text
Device
- id
- name
- kind: emulator
- platformVersion
- architecture
- connectionState
- availableStorage
- hotReloadState
- logStream
- installState
```

### 2.5 VisualReference

**Owner:** TA §10.4 · **Contract:** — · **Projected at:** —

```text
VisualReference
- referenceId
- taskId
- sourcePath
- imageHash
- deviceHypothesis
- screenStateHypothesis
- extractedLayout
- extractedTypography
- extractedColorTokens
- extractedComponents
- interactionClues
- uncertaintyNotes
- privacyStatus
- createdAt
```

### 2.6 PreviewSurface

**Owner:** TA §10.8 · **Contract:** — · **Projected at:** —

```text
PreviewSurface
- previewSurfaceId
- previewSurfaceSessionId
- projectId
- taskId
- previewRevisionId
- deviceSessionId
- runtimeSessionId
- renderTransportId
- renderTransportVersion
- inputChannelId
- viewportStateFingerprint
- drivenBy: USER | SCENARIO | EXPLORATION | RESTORE
- drivenByScenarioId
- queuedUserInputCount
- status
- createdAt
```

### 2.7 PreviewInteraction

**Owner:** TA §10.8 · **Contract:** — · **Projected at:** —

```text
PreviewInteraction
- interactionId
- previewRevisionId
- emulatorSessionId
- applicationProcessId
- previewSurfaceId
- deviceId
- runtimeSessionId
- action
- targetIdentity
- inputDataClass
- expectedObservation
- preActionApplicationStateFingerprint
- interactionCausalityId
- issuedAt
```

### 2.8 EnvironmentRecord

**Owner:** TA §11.1 · **Contract:** — · **Projected at:** —

```text
EnvironmentRecord
- projectId
- operatingSystem
- executablePaths
- detectedVersions
- requestedVersions
- resolutionSource
- compatibilityStatus
- reproducibilityStatus
- maxPathLength
- longPathPolicyEnabled
- lastVerifiedAt
```

### 2.9 TerminalSession

**Owner:** TA §11.4 · **Contract:** — · **Projected at:** —

```text
TerminalSession
- sessionId
- taskId
- workerId
- workspaceId
- shellProfile
- workingDirectory
- environmentFingerprint
- processGroupId
- ptySupported
- stdinPolicy
- outputLogPath
- rotationPolicy
- status
- createdAt
- lastActivityAt
```

### 2.10 GoalContract

**Owner:** TA §16.1 · **Contract:** — · **Projected at:** —

```text
GoalContract
- goalId
- taskId
- statement
- completionConditions
- validationPlan
- scope
- resourceRequirements
- stopConditions
- progressSummary
- lastEvaluatedAt
- status
```

### 2.11 Schedule

**Owner:** TA §16.4 · **Contract:** — · **Projected at:** —

```text
Schedule
- scheduleId
- projectId
- goalDefinition
- triggerType
- triggerExpression
- enabled
- allowedMode
- approvalPolicy
- resourceRequirements
- notificationPolicy
- lastRunId
- nextRunAt
- failureCount
```

### 2.12 FileCheckpoint

**Owner:** TA §18 · **Contract:** — · **Projected at:** —

```text
FileCheckpoint
- checkpointId
- taskId
- filePaths
- contentHashes
- parentRevision
- createdAt
```

### 2.13 TaskCheckpoint

**Owner:** TA §18 · **Contract:** — · **Projected at:** —

```text
TaskCheckpoint
- checkpointId
- taskId
- projectRevision
- workerWorkspaces
- metadataSnapshot
- previewRevision
- validationSnapshot
- createdAt
```

### 2.14 RecoveryAttempt

**Owner:** TA §18 · **Contract:** — · **Projected at:** —

```text
RecoveryAttempt
- attemptId
- taskId
- failureFingerprint
- strategyFingerprint
- recoveryLevel
- checkpointId: string (uuid)?
- checkpointRestored
- strategyDescription
- workerRole
- modelProfile
- actionsTaken
- evidenceBefore: string[]
- evidenceAfter: string[]
- outcome: SUCCESS | PARTIAL | FAILURE | ESCALATED
- nextStrategy
- continuationDecision: CONTINUE | DELEGATE | BACKTRACK | BRANCH | ESCALATE | TERMINATE
- validationResult
- createdAt
```

`continuationDecision` is closed and each value has exactly one legal precondition set:

| Value | Legal only when |
|---|---|
| `CONTINUE` | The recovery produced new evidence or a materially different strategy and the requirement can advance |
| `DELEGATE` | TA §28.1 level 6 applies and a different review or specialist role is required |
| `BACKTRACK` | TA §28.1 level 4 applies and a known-good checkpoint exists in the task's lineage |
| `BRANCH` | TA §28.1 level 7 applies and the workspace permits an isolated alternative |
| `ESCALATE` | TA §28.1 level 8 or 9 applies; records `USER_REQUIRED` or `BLOCKED` per build spec §27.10 and the goal continues independent work |
| `TERMINATE` | The attempt records **one of the five goal-level terminal conditions of build spec §27.10**, and only that |

`TERMINATE` MUST NOT be selected because materially equivalent recovery attempts were exhausted, because a provider failed, because an environment capability is missing, because a human decision is required, or because a retry or `recoveryAttemptPolicy` bound was reached. Those cases select `ESCALATE`, `DELEGATE`, `BACKTRACK`, `BRANCH`, or `CONTINUE` and record a requirement-level decision. A `TERMINATE` maps onto exactly one technical architecture §71.4 terminal cycle outcome: goal-level condition 1 maps to `COMPLETED`; condition 2 maps to `SAFELY_FAILED`; condition 3 maps to `ESCALATED`, or `SAFELY_FAILED` where the limit forced a safe halt; condition 4 maps to `SAFELY_FAILED`; condition 5 maps to `BLOCKED` or `ESCALATED` with the goal reporting `PARTIALLY_BLOCKED` per build spec §29.4. A `RecoveryAttempt` whose `continuationDecision` is `TERMINATE` and whose recorded terminal condition is absent from build spec §27.10 is a defect, not a recovery.

### 2.15 SkillAdmission

**Owner:** TA §19.1 · **Contract:** CONTRACT.RUNTIME.SKILL · **Projected at:** —

```text
SkillAdmission
- admissionId
- skillId
- skillVersion
- sessionId
- taskId
- environmentFingerprint
- environmentCapabilityRecordId
- requiredCapabilities
- capabilityResolution: per required capability, AVAILABLE | REPAIRABLE | USER_REQUIRED | UNAVAILABLE
- decision: ADMITTED | BLOCKED | NOT_FOUND | NOT_INVOCABLE
- decisionReason
- scanStatus
- trustStatus
- policyDecisionId
- decidedAt
```

### 2.16 SkillInvocationRecord

**Owner:** TA §19.1 · **Contract:** CONTRACT.RUNTIME.SKILL · **Projected at:** —

```text
SkillInvocationRecord
- invocationId
- admissionId
- skillId
- skillVersion
- sessionId
- taskId
- workerId
- projectRevision
- environmentFingerprint
- inputRef
- outputRef
- toolCallIds
- evidenceIds
- outcome: COMPLETED | FAILED | CANCELLED | BLOCKED
- invalidatedBy
- startedAt
- completedAt
```

### 2.17 PositionalRecallCell

**Owner:** TA §19.2 · **Contract:** CONTRACT.RUNTIME.CONTEXT · **Projected at:** —

```text
PositionalRecallCell
- fillBucket: float
- positionBucket: HEAD | EARLY | MIDDLE | LATE | TAIL
- literalPassRate: float
- gistPassRate: float
- samples: usize
```

### 2.18 ExternalToolConnection

**Owner:** TA §20 · **Contract:** — · **Projected at:** —

```text
ExternalToolConnection
- connectionId
- projectScope
- serverIdentity
- declaredTools
- networkPolicy
- dataPolicy
- allowedWorkers
- approvalPolicy
- enabled
- lastHealthCheck
```

### 2.19 EvidenceRecord

**Owner:** TA §23.3 · **Contract:** CONTRACT.RUNTIME.EVIDENCE · **Projected at:** —

```text
EvidenceRecord
- evidenceId
- taskId
- nodeId
- type
- command or source
- inputsHash
- outputPath
- result
- exitCode
- artifactReferences
- capturedAt
- reproducibilityStatus
- sourceEventId
- operationId
- sessionId
- projectRevision
- checkpointId
- artifactId
- previewRevisionId
- deviceIdentity
- toolchainLockId
- environmentIdentityId
- validationPolicyVersion
- freshnessInterval
- dependencyIds
- supersedes
- supersededBy
- invalidationReason
```

### 2.20 ModelRequest

**Owner:** TA §24.4 · **Contract:** — · **Projected at:** —

```text
ModelRequest
- requestId
- taskId
- workerId
- sessionId
- conversationId
- traceId
- modelId
- systemInstructions
- messagesOrInputItems
- tools
- responseSchemaOptional
- modalities
- contextReferences
- contextClassification
- toolPolicy
- maximumContextLimit
- temperatureOptional
- reasoningSettings
- serviceTierOptional
- stream
- providerBackgroundOptional
- cancellationSignal
- privacyLabels
```

### 2.21 ReasoningSettings

**Owner:** TA §24.4 · **Contract:** — · **Projected at:** —

```text
ReasoningSettings
- effortLevel: NORMAL | EXTENDED | DEEP | EXHAUSTIVE
- maxReasoningTokensOptional
- maxReasoningTimeMsOptional
- providerNativeParameters
- deliberationId
- passNumber
- effortGrantId
```

### 2.22 ModelEvent

**Owner:** TA §24.4 · **Contract:** — · **Projected at:** —

```text
ModelEvent
- requestId
- sequence
- type: started | text_delta | reasoning_delta | tool_call_delta |
        tool_call_complete | usage | completed | failed | cancelled
- providerEventTypeOptional
- contentOptional
- toolCallOptional
- usageOptional
- finishReasonOptional
- requestIdFromProviderOptional
- errorOptional
- createdAt
```

### 2.23 ToolCallRequest

**Owner:** TA §24.5 · **Contract:** — · **Projected at:** —

```text
ToolCallRequest
- callId
- toolName
- argumentsJson
- taskId
- workerId
- policyContext
- providerRequestId
```

### 2.24 SelfDevContract

**Owner:** TA §25.3 · **Contract:** — · **Projected at:** —

```text
SelfDevContract
- taskId
- sourceRevision
- targetGoal
- allowedSourcePaths
- forbiddenPaths
- allowedTools
- testPlan
- buildProfiles
- promotionPolicy
- rollbackPolicy
- healthChecks
- compatibilityChecks
- releaseNotesRequired
```

### 2.25 EpisodeRecord

**Owner:** TA §29.1 · **Contract:** — · **Projected at:** —

```text
EpisodeRecord
- episodeId
- taskId
- projectFingerprint
- goalClass
- stackProfile
- providerProfile
- planRevision
- workerRoles
- actionsSummary
- checkpoints
- failures
- recoveryStrategies
- validationResults
- finalClassification
- resourceTelemetry
- userCorrections
- privacyClassification
- createdAt
```

### 2.26 ImprovementProposal

**Owner:** TA §30.2 · **Contract:** — · **Projected at:** —

```text
ImprovementProposal
- proposalId
- sourceEpisodes
- problemStatement
- hypothesis
- affectedComponents
- proposedChanges
- expectedMetrics
- safetyImpact
- testPlan
- rollbackPlan
- approvalPolicy
- status
```

### 2.27 DeviceStateFingerprint

**Owner:** TA §34.2 · **Contract:** — · **Projected at:** —

```text
DeviceStateFingerprint
- deviceIdentity
- apiLevel
- locale
- orientation
- permissionsSnapshot
- systemSettingsSnapshot
- networkMode
- installedPackageState
```

### 2.28 ApplicationStateFingerprint

**Owner:** TA §34.2 · **Contract:** — · **Projected at:** —

```text
ApplicationStateFingerprint
- packageName
- processState
- databaseSnapshot
- preferencesSnapshot
- appPermissions
- accountSessionState
```

### 2.29 EnvironmentStateFingerprint

**Owner:** TA §34.2 · **Contract:** — · **Projected at:** —

```text
EnvironmentStateFingerprint
- toolchainLock
- environmentIdentity
- dependencySnapshot
- providerProfile
- validationPolicyVersion
```

### 2.30 EvidenceDependency

**Owner:** TA §36.4 · **Contract:** — · **Projected at:** —

```text
EvidenceDependency
- dependencyId
- evidenceId
- dependencyType: source | asset | toolchain | device | artifact |
                    integration | policy | checkpoint | environment
- dependencyIdentity
- validFromEventId
- invalidatedByEventId
- invalidationReason
```

### 2.31 ArtifactSet

**Owner:** TA §36.4 · **Contract:** — · **Projected at:** —

```text
ArtifactSet
- artifactSetId
- requiredArtifacts: APK | APK_AND_AAB
- sourceRevision
- assetManifestVersion
- toolchainLockId
- environmentIdentityId
- validationPolicyVersion
- artifactRecordIds
- signingState
- reproducibilityLevel
- deliveryState
```

### 2.32 ExternalEffectRecord

**Owner:** TA §36.4 · **Contract:** — · **Projected at:** —

```text
ExternalEffectRecord
- effectId
- operationType
- targetIdentity
- requestFingerprint
- authorityGrantId
- idempotencyKey
- requestState: NOT_SENT | SENT | ACKNOWLEDGED | UNKNOWN | FAILED
- responseReference
- compensationPlan
- compensationState
- localTransactionId
- reconciliationState: KNOWN_SUCCESS | KNOWN_FAILURE | UNKNOWN | RECONCILING | RESOLVED
```

### 2.33 UsageRecord

**Owner:** TA §36.4 · **Contract:** — · **Projected at:** —

```text
UsageRecord
- usageId
- parentUsageId
- taskId
- workerId
- providerRequestId
- processGroupId
- resourceClass
- reservedAmount
- observedAmount
- attributionStatus: DIRECT | INHERITED | SHARED | ESTIMATED | UNAVAILABLE
- startEventId
- endEventId
```

### 2.34 LocalTransaction

**Owner:** TA §36.5 · **Contract:** — · **Projected at:** —

```text
LocalTransaction
- stagedSourceRevision
- changedPaths
- checkpointId
- commitState: STAGED | VALIDATED | COMMITTED | ROLLED_BACK
```

### 2.35 DeviceTransaction

**Owner:** TA §36.5 · **Contract:** — · **Projected at:** —

```text
DeviceTransaction
- deviceSessionId
- installedArtifactFingerprint
- appStateFingerprint
- observationState: REQUESTED | INSTALLED | LAUNCHED | OBSERVED | UNKNOWN
- cleanupPolicy
```

### 2.36 ExternalEffectTransaction

**Owner:** TA §36.5 · **Contract:** — · **Projected at:** —

```text
ExternalEffectTransaction
- externalEffectId
- idempotencyKey
- requestState
- reconciliationState
- compensationState
```

### 2.37 SigningOperation

**Owner:** TA §36.5 · **Contract:** — · **Projected at:** —

```text
SigningOperation
- operationId
- artifactId
- artifactHashBeforeSigning
- keystoreIdentityReference
- requestedCertificateFingerprint
- buildVariant
- signingScheme
- policyDecisionId
- operationState: REQUESTED | AUTHORIZED | IN_PROGRESS | OBSERVED |
                 FAILED | BLOCKED
- startedAt
- completedAt
- evidenceId
```

### 2.38 CertificateInspection

**Owner:** TA §36.5 · **Contract:** — · **Projected at:** —

```text
CertificateInspection
- inspectionId
- artifactId
- artifactHash
- applicationId
- versionCode
- observedCertificateFingerprint
- signingSchemesObserved
- expectedBindingRef
- result: PASSED | FAILED | UNKNOWN
- inspectedAt
- evidenceId
```

### 2.39 AndroidLanguageAdapter

**Owner:** TA §47.3 · **Contract:** CONTRACT.RUNTIME.SCOPE · **Projected at:** —

```text
AndroidLanguageAdapter
- detect(path: str) -> LanguageDetectionResult
  - params: path: str (file path to detect language for)
  - returns: languageId, confidence, fileExtensions
  - errors: LanguageDetectionError
- parse(path: str, content: str) -> ParsedUnit
  - params: path: str, content: str (file content)
  - returns: languageId, ast, symbols, references, imports, metadata
  - errors: ParseError, UnsupportedLanguageError
- index_symbols(parsed_unit: ParsedUnit) -> SymbolIndex
  - params: parsed_unit: ParsedUnit
  - returns: symbols: list of SymbolEntry, references: list of ReferenceEntry
  - errors: IndexingError
- resolve_references(index: SymbolIndex) -> ResolvedIndex
  - params: index: SymbolIndex
  - returns: resolved: list of ResolvedReference, unresolved: list of UnresolvedReference
  - errors: ResolutionError
- calculate_affected_nodes(change: StructuredPatch) -> AffectedNodeSet
  - params: change: StructuredPatch
  - returns: affectedFiles: list, affectedSymbols: list, affectedModules: list
  - errors: ImpactAnalysisError
- validate_structured_patch(patch: StructuredPatch) -> PatchValidationResult
  - params: patch: StructuredPatch (BS §43.2: contextId, baseRevision, targetSymbolIds, anchorHashes, premises, operations)
  - returns: valid: bool, violations: list, affectedNodes: list, premiseMismatches: list
  - errors: PatchValidationError, PremiseMismatchError
- format_or_serialize(updated_unit: ParsedUnit) -> SerializedUnit
  - params: updated_unit: ParsedUnit
  - returns: content: str, format: str, encoding: str
  - errors: SerializationError
```

### 2.40 ProviderAdapter

**Owner:** TA §57.8.1 · **Contract:** — · **Projected at:** —

```text
ProviderAdapter
- adapterId
- adapterVersion
- providerId
- compatibilityMode: OPENAI_COMPATIBLE | ANTHROPIC_COMPATIBLE
- protocol: chat_completions | responses | messages | custom
- supportedInputModalities: text | image | audio | tool_call | structured_output
- supportedOutputModalities: text | tool_call | structured_output | reasoning
- streamingSupported: bool
- capabilityProfile: the `capabilities`, `capabilityOverrides`, `attentionCapabilities`, and `reasoningCapabilityProfile` fields of the bound `ProviderProfile` (build spec §80.5.5), refreshed by `detectCapability` (no separate `ProviderCapabilityProfile` record)

ProviderAdapter operations
- initialize(profile: ProviderProfile) -> AdapterInitializationResult
  - params: profile: ProviderProfile
  - returns: adapterId, adapterVersion, protocol, capabilities, healthCheck
  - errors: AdapterInitializationError, UnsupportedProtocolError
- healthCheck() -> AdapterHealthResult
  - params: none
  - returns: healthy: bool, latencyMs, modelReachable, capabilitiesValid, checkedAt
  - errors: HealthCheckError
- buildRequest(request: ModelRequest) -> ProviderRequest
  - params: request: ModelRequest (messages, tools, schema, context, cancellation)
  - returns: providerRequest: dict, requestHash, estimatedTokens
  - errors: RequestBuildError, UnsupportedFeatureError
- sendRequest(providerRequest: ProviderRequest) -> ProviderResponse
  - params: providerRequest: ProviderRequest
  - returns: rawResponse: dict, responseId, modelId, finishReason, usage, latencyMs
  - errors: ProviderRequestError, TimeoutError, RateLimitError, AuthenticationError
- normalizeResponse(rawResponse: dict) -> NormalizedResponse
  - params: rawResponse: dict (raw provider response envelope)
  - returns: textBlocks, imageBlocks, toolCalls, structuredOutput, usage, finishReason, reasoningMetadata
  - errors: NormalizationError, MalformedResponseError
- streamRequest(providerRequest: ProviderRequest) -> StreamEvent
  - params: providerRequest: ProviderRequest
  - returns: StreamEvent (token, tool_call_delta, structured_output_delta, done, error)
  - errors: StreamError, TimeoutError
- cancelRequest(requestId: str) -> CancelResult
  - params: requestId: str
  - returns: cancelled: bool, cancelTimestamp
  - errors: CancelError
- detectCapability(modelId: str) -> CapabilityDetectionResult
  - params: modelId: str
  - returns: modelId, capabilities: list, confidence, detectedAt
  - errors: CapabilityDetectionError
- validateResponse(rawResponse: dict) -> ResponseValidationResult
  - params: rawResponse: dict
  - returns: valid: bool, violations: list, toolCallIds: list, schemaCompliant: bool
  - errors: ResponseValidationError
```

### 2.41 AgentExecutionKernel

**Owner:** TA §58.2 · **Contract:** — · **Projected at:** —

```text
AgentExecutionKernel
- start(goal_id, session_id)
- observe(observation)
- propose(proposal)
- authorize(proposal)
- execute(authorized_action)
- observe_result(result)
- evaluate_progress()
- continue_or_recover()
- delegate(request)
- validate(plan)
- replan(trigger)
- complete(evidence_set)
```

### 2.42 AgentLoopRecord

**Owner:** TA §58.3 · **Contract:** — · **Projected at:** —

```text
AgentLoopRecord
- loop_id
- session_id
- task_id
- agent_instance_id
- state: OBSERVE | UNDERSTAND | HYPOTHESIZE | STRATEGIZE | SELECT |
          AUTHORIZE | EXECUTE | OBSERVE_RESULT | REFLECT | UPDATE |
          DECIDE | DELEGATE | SPECULATE | COMPLETED | BLOCKED |
          WAITING | RECOVERED | SAFELY_FAILED | ESCALATED
- state_version
- goal_revision
- plan_revision
- project_revision
- last_observation_id
- last_proposal_id
- progress_status: CONTINUE | RECOVER | REPLAN | DELEGATE | COMPLETE
- retry_strategy
- cancellation_scope
- created_at
- updated_at
```

`state` is the durable projection of the technical architecture §71.4 cycle state machine and carries exactly that section's thirteen cycle states plus its six terminal cycle outcomes. It introduces no new vocabulary: the first thirteen values are the technical architecture §71.4 states and the last six are the technical architecture §71.4 kernel cycle outcomes that build spec §26.14 already names. Transitions are legal only along technical architecture §71.4 edges, so `EXECUTE` is reachable only from a granted `AUTHORIZE`. `state` is neither a `TaskExecutionState` (build spec §26.14) nor a `ProductLifecycleState` (build spec §33.2); the build spec §33.2 mapping table fixes how each terminal value projects onto those sets. `state` holds the **fine-grained** technical architecture §71.4 cycle state; the coarser `LoopHeartbeat.stateEntered` of nirman-schemas.md §1.78 holds the build spec §52.2 projection of that same state, through the total, surjective table in build spec §52.2 (ADR-230). The two are one machine observed at two resolutions, never two machines: the fine value is authoritative for transitions, and the coarse value is authoritative for supervisor liveness.

### 2.43 AgentProposal

**Owner:** TA §58.3 · **Contract:** — · **Projected at:** —

```text
AgentProposal
- proposal_id
- source_provider
- source_worker
- input_revision
- action_type
- action_arguments
- expected_observation
- target_frontier_item_id
- motivating_evidence_id
- required_capabilities
- risk_class
- schema_status
- policy_status
- transaction_status
- evidence_status
```

### 2.44 AgentProfile

**Owner:** TA §58.3 · **Contract:** — · **Projected at:** —

```text
AgentProfile
- profile_id
- model_profile
- reasoning_mode
- context_strategy
- skill_ids
- tool_capabilities
- permission_profile
- generation_parameters
- max_children
- resource_policy
- recovery_policy
- validation_policy
- memory_policy
```

### 2.45 SkillExecutionRecord

**Owner:** TA §58.4 · **Contract:** CONTRACT.RUNTIME.SKILL · **Projected at:** —

```text
SkillExecutionRecord
- execution_id
- invocation_id
- skill_id
- skill_version
- task_id
- worker_id
- agent_instance_id
- input_hash
- context_references
- tools_used
- permissions_used
- files_changed
- evidence_ids
- duration_ms
- model_usage
- result_status
- rollback_reference
```

### 2.46 KnowledgeRelation

**Owner:** TA §58.6 · **Contract:** — · **Projected at:** —

```text
KnowledgeRelation
- relationId
- fromArtifactId
- toArtifactId
- relationType: derived_from | supports | contradicts | invalidates |
                supersedes | depends_on
- sourceEventId
- projectScope
- createdAt
- invalidatedAt
```

### 2.47 KnowledgeArtifact

**Owner:** TA §58.6 · **Contract:** — · **Projected at:** —

```text
KnowledgeArtifact
- artifact_id
- kind: finding | decision | constraint | assumption | architecture_fact |
        failure_pattern | test_result | artifact | environment_fact
- source_worker
- source_task
- project_revision
- confidence
- evidence_ids
- valid_from
- valid_until
- scope
- supersedes
- promotionDecision: PROPOSED | ADMITTED | REJECTED | SUPERSEDED
- promotionRationale
- supersededBy
- selectionRegime: SOLE_SOURCE | COMPETITIVE_SELECTION | EVICTION | SUPERSESSION
```

### 2.48 ToolSession

**Owner:** TA §58.7 · **Contract:** — · **Projected at:** —

```text
ToolSession
- session_id
- tool_type
- owner_worker
- task_id
- project_id
- environment_fingerprint
- process_group
- state
- capability_scope
- input_policy
- output_reference
- heartbeat
- reconnect_policy
- cleanup_policy
- evidence_ids
```

### 2.49 ValidationPlan

**Owner:** TA §58.9 · **Contract:** — · **Projected at:** —

```text
ValidationPlan
- plan_id
- task_id
- project_revision
- affected_nodes
- required_checks
- focused_checks
- expanded_checks
- risk_score
- device_matrix
- resource_reservations
- stop_conditions
- evidence_requirements
- program: executable program of the check declared by this plan
- args: argument vector passed to program
- expected_outcome: success | failure; whether the check command is expected to exit zero (success) or non-zero (failure); empty means success
- owner: the authority or task scope that owns the declared check
- check_bindings: for every mandatory check named by required_checks, focused_checks, and expanded_checks, one record binding the check to its skill-resolution outcome (build spec §52.10.1)
- unresolved_mandatory_checks: check ids with no admitted skill, each carrying its canonical incomplete state (build spec §52.10.1)
```

### 2.50 MemoryRecord

**Owner:** TA §59.5 · **Contract:** CONTRACT.RUNTIME.MEMORY · **Projected at:** —

```text
MemoryRecord
- recordId
- projectId
- sessionId
- class: DECISION | CONSTRAINT | FACT | FAILURE | ARTIFACT
- statement
- sourceEventIds
- sourceRevision
- confidence
- scope: session | project | runtime_improvement
- retentionPolicy
- supersededBy
- createdAt
```

### 2.51 ScenarioStep

**Owner:** TA §62.2 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
ScenarioStep
- stepIndex
- kind: ui_action | system_event | wait_for | assert | probe_state
- target
- input
- timeoutMs
- expected
- result: passed | failed | skipped | error
- screenshotRef
- logcatRange
```

### 2.52 FailureSignature

**Owner:** TA §63.4 · **Contract:** CONTRACT.RUNTIME.LOCALIZATION · **Projected at:** —

```text
FailureSignature
- signatureId
- symptomKind: compile | lint | assertion | scenario | runtime_crash | performance
- symptomFingerprint
- causeClass
- causeSurfaceKind
- successfulRepairKind
- occurrences
- lastSeenAt
```

### 2.53 VerificationRun

**Owner:** TA §64.5 · **Contract:** CONTRACT.RUNTIME.VERIFICATION · **Projected at:** —

```text
VerificationRun
- runId
- mutationId
- method: diagnostics | lint | incremental_compile | unit | scenario | screenshot | mutation_probe | property_probe | performance
- surfaces
- outcome: passed | failed | vacuous | skipped
- evidenceRefs
- durationMs
- ranAtRevision
- authoredAtRevision
- assertionTiming: pre | post_hoc
```

### 2.54 ScenarioDivergence

**Owner:** TA §65.4 · **Contract:** CONTRACT.RUNTIME.DEVICE_MATRIX · **Projected at:** —

```text
ScenarioDivergence
- divergenceId
- scenarioId
- passingEmulatorProfiles
- failingEmulatorProfiles
- differingAttributes: apiLevel | density | formFactor | abi | orientation | permissions | networkProfile
- classification: defect | environment_limitation
- evidenceRefs
```

### 2.55 DirectiveEffect

**Owner:** TA §66.4 · **Contract:** CONTRACT.RUNTIME.DIRECTIVE · **Projected at:** —

```text
DirectiveEffect
- directiveId
- appliedAtEventId
- planRevisionBefore
- planRevisionAfter
- stepsUnchanged
- stepsInvalidated
- stepsAbandoned
- evidenceInvalidated
- workPreserved
```

### 2.56 RuntimeSnapshot

**Owner:** TA §67.2 · **Contract:** CONTRACT.RUNTIME.DEBUGGER · **Projected at:** —

```text
RuntimeSnapshot
- snapshotId
- capturedAtEventId
- kernelState
- activePlanRevision
- activeConstraints
- lockedDecisions
- contextPackageManifest
- pendingToolCalls
- completedToolCalls
- heldReservations
- heldLeases
- evidenceLedgerSlice
- recoveryLadderPosition
- resourceReservations
```

### 2.57 TriggerFiring

**Owner:** TA §68.4 · **Contract:** CONTRACT.RUNTIME.TRIGGER · **Projected at:** —

```text
TriggerFiring
- firingId
- triggerId
- firedAt
- source
- authenticationResult
- requestedGoal
- admissionDecision: admitted | rejected
- rejectionReason
- createdTaskId
- effectivePermissionCeiling
```

### 2.58 ResourceExecutionProfile

**Owner:** TA §69.3 · **Contract:** CONTRACT.RUNTIME.PROFILING · **Projected at:** —

```text
ResourceExecutionProfile
- planRevision
- perOperationProfiles
- expectedCpu
- expectedMemory
- expectedDisk
- expectedEmulatorSlots
- expectedConcurrency
- expectedBuildPressure
- expectedDurationObserved
- confidence: profiled | sparse | unprofiled
- sampleCounts
- capacityVerdict: fits | exceeds_declared_time_bound | exceeds_memory | exceeds_disk |
                   exceeds_emulator_slots | exceeds_concurrency
```

### 2.59 ResolvedDependency

**Owner:** TA §70.2 · **Contract:** CONTRACT.RUNTIME.SUPPLY_CHAIN · **Projected at:** —

```text
ResolvedDependency
- coordinate
- resolvedVersion
- integrityHash
- resolutionSource
- previouslyRecordedHash
- verdict: verified | hash_mismatch | unresolvable | substitution_suspected
```

### 2.60 ArtifactProvenance

**Owner:** TA §70.4 · **Contract:** CONTRACT.RUNTIME.SUPPLY_CHAIN · **Projected at:** —

```text
ArtifactProvenance
- artifactId
- artifactKind: apk | aab
- artifactChecksum
- sourceRevision
- toolchainVersions
- signingIdentityClass
- dependencies: ResolvedDependency[]
- securityFindings
- dispositions
- builtAt
- reproducibilityInputs
```

### 2.61 CapabilityDescriptor

**Owner:** TA §71.6 · **Contract:** CONTRACT.RUNTIME.REASONING · **Projected at:** —

```text
CapabilityDescriptor
- capabilityId
- kind: skill | tool | worker | swarm | session | analysis | packaging
- inputSchema
- outputSchema
- requiredPermissions
- requiredEnvironment
- resourceProfileRef
- validationContract
- evidenceKinds
- failureStrategy
- rollbackStrategy
- availability: AVAILABLE | REPAIRABLE | USER_REQUIRED | UNAVAILABLE
```

### 2.62 DeliberationSession

**Owner:** TA §72.3 · **Contract:** CONTRACT.RUNTIME.DELIBERATION · **Projected at:** —

```text
DeliberationSession
- sessionId
- deliberationId
- revision
- activeHypotheses: hypothesisId[]
- rejectedStrategies: { strategy, refutingEvidenceRef }[]
- evidenceAcquired: evidenceRef[]
- effortLevelGranted
- effortGrantId
- pendingEvidenceAcquisitionTrigger: trigger | null
- providerContinuationState
- lastCheckpointEventId
```

### 2.63 PreviewRequest

**Owner:** TA §73.3 · **Contract:** CONTRACT.RUNTIME.PROMPT_CONTRACT · **Projected at:** —

```text
PreviewRequest
- schemaVersion
- requestId
- projectId
- taskId
- projectRevisionId
- checkpointId
- sourceFingerprint
- contractVersion
- technologyPlanVersion
- assetManifestVersion
- buildVariant
- deviceId
- androidApiLevel
- requestedMode
- selectedLanguage
- selectedUiFramework
- changedPaths
- requiredEvidenceKinds
- policyDecisionId
- workspaceRoot
- buildIdentity
```

### 2.64 AndroidTechnologyAdapter

**Owner:** TA §73.10 · **Contract:** CONTRACT.RUNTIME.PROMPT_CONTRACT · **Projected at:** —

```text
AndroidTechnologyAdapter
- adapterId
- adapterVersion
- technologyIds
- supportedCompositions
- requiredToolchainCapabilities
- requiredDeviceCapabilities
- compatibilityRules
```

### 2.65 AndroidTechnologyAdapterResolution

**Owner:** TA §73.10 · **Contract:** CONTRACT.RUNTIME.PROMPT_CONTRACT · **Projected at:** —

```text
AndroidTechnologyAdapterResolution
- resolutionId
- adapterId
- adapterVersion
- technologyPlanHash
- toolchainLockId
- buildAdapterIdentity
- deviceAdapterIdentity
- compatibilityDecision: COMPATIBLE | COMPATIBLE_WITH_REPAIR | INCOMPATIBLE
- decisionReason
- resolvedAt
```

### 2.66 PreviewModeResolverInput

**Owner:** TA §73.11 · **Contract:** CONTRACT.RUNTIME.PROMPT_CONTRACT · **Projected at:** —

```text
PreviewModeResolverInput
- technologyPlanHash
- changedPaths
- impactGraphRevision
- sourceRevisionId
- buildIdentity
- artifactIdentity
- deviceSessionId
- runtimeSessionId
- environmentFingerprint
- toolchainLockId
- nativeIdentityFingerprint
- runtimeHealthObservationRef
```

### 2.67 PreviewModeResolverOutput

**Owner:** TA §73.11 · **Contract:** CONTRACT.RUNTIME.PROMPT_CONTRACT · **Projected at:** —

```text
PreviewModeResolverOutput
- previewMode: COMPOSE_RELOAD |
                INCREMENTAL_APK_INSTALL | FULL_APK_REINSTALL |
                CONSERVATIVE_FULL_REINSTALL |
                HEADLESS_SMOKE | DIAGNOSTIC_SOURCE_ONLY |
                USER_REQUIRED | BLOCKED
- decisionReason
- requiredOperations
- invalidationSet
```

### 2.68 AndroidDeviceAdapter

**Owner:** TA §73.12 · **Contract:** CONTRACT.RUNTIME.PROMPT_CONTRACT · **Projected at:** —

```text
AndroidDeviceAdapter
- adapterId
- adapterVersion
- supportedAbiFamilies
- supportedAndroidApiLevels
- supportedDeviceKinds: [EMULATOR]

AndroidDeviceAdapter operations
- enumerate() -> DeviceEnumerationResult
  - params: none
  - returns: list of DeviceDescriptor (Nirman-managed local Android emulator)
  - errors: DeviceEnumerationError
- acquire(deviceDescriptor: DeviceDescriptor) -> DeviceAcquisitionResult
  - params: deviceDescriptor: DeviceDescriptor
  - returns: deviceSessionId, runtimeSessionId, environmentFingerprint
  - errors: DeviceAcquisitionError, DeviceUnavailableError
- prepare() -> DevicePreparationResult
  - params: none
  - returns: prepared: bool, deviceStateFingerprint, toolchainLockId
  - errors: DevicePreparationError
- boot() -> DeviceBootResult
  - params: none
  - returns: booted: bool, bootTimestamp, apiLevel, abiFamily
  - errors: DeviceBootError, BootTimeoutError
- waitReady(timeoutMs: int = 30000) -> DeviceReadyResult
  - params: timeoutMs: int (default 30000)
  - returns: ready: bool, readyTimestamp, healthObservation
  - errors: DeviceBootError, BootTimeoutError
- install(apkPath: str) -> DeviceInstallResult
  - params: apkPath: str (absolute path to APK)
  - returns: installed: bool, installTimestamp, packageId
  - errors: DeviceInstallError, InstallTimeoutError
- uninstall(packageId: str) -> DeviceUninstallResult
  - params: packageId: str
  - returns: uninstalled: bool, uninstallTimestamp
  - errors: DeviceUninstallError
- launch(packageId: str, activity: str) -> DeviceLaunchResult
  - params: packageId: str, activity: str
  - returns: launched: bool, launchTimestamp, processId
  - errors: DeviceLaunchError, LaunchTimeoutError
- forceStop(packageId: str) -> DeviceForceStopResult
  - params: packageId: str
  - returns: stopped: bool, stopTimestamp
  - errors: DeviceForceStopError
- reload() -> DeviceReloadResult
  - params: none
  - returns: reloaded: bool, reloadTimestamp
  - errors: DeviceReloadError
- interact(input: InteractionInput) -> DeviceInteractionResult
  - params: input: InteractionInput (tap, longPress, swipe, scroll, text, key, back, home)
  - returns: interactionId, result: bool, screenshotRef, uiHierarchyRef
  - errors: DeviceInteractionError, InteractionTimeoutError
- setOrientation(orientation: PORTRAIT | LANDSCAPE) -> DeviceOrientationResult
  - params: orientation
  - returns: orientation, configurationChangeObserved: bool, screenshotRef, uiHierarchyRef
  - errors: DeviceOrientationError
- setNetworkState(state: ONLINE | OFFLINE | AIRPLANE | THROTTLED) -> DeviceNetworkStateResult
  - params: state
  - returns: state, appliedAt
  - errors: DeviceNetworkStateError
- sendToBackground(packageId: str, durationMs: int) -> DeviceBackgroundResult
  - params: packageId, durationMs
  - returns: processSurvived: bool, resumedActivity, screenshotRef
  - errors: DeviceBackgroundError
- seedClock(isoTime: str) -> DeviceClockSeedResult
  - params: isoTime: str (UTC instant the scenario clock starts from)
  - returns: clockBasis, appliedAt, deviceStateFingerprint
  - errors: DeviceClockError
- advanceClock(durationMs: int) -> DeviceClockAdvanceResult
  - params: durationMs: int (virtual milliseconds to advance)
  - returns: advancedMs, alarmsFired: list, notificationsPosted: list, deviceStateFingerprint
  - errors: DeviceClockError
- waitFor(condition: WaitCondition, timeoutMs: int) -> DeviceWaitResult
  - params: condition: WaitCondition (element present, element absent, text present, activity resumed, idle, notification present)
  - returns: satisfied: bool, elapsedMs, screenModelId
  - errors: DeviceWaitTimeout
- runInstrumentation(packageId: str, testPackageId: str) -> InstrumentationResult
  - params: packageId: str, testPackageId: str
  - returns: testsRun, testsPassed, testFailures: list, logcatRef
  - errors: InstrumentationError
- captureScreenshot() -> ScreenshotResult
  - params: none
  - returns: screenshotId, screenshotRef, capturedAt, deviceStateFingerprint
  - errors: ScreenshotCaptureError
- captureUiHierarchy() -> UiHierarchyResult
  - params: none
  - returns: uiHierarchyId, uiHierarchyRef, capturedAt
  - errors: UiHierarchyCaptureError
- collectLogcat(filter: str = "", since: str = "") -> LogcatResult
  - params: filter: str (default ""), since: str (default "")
  - returns: logcatId, logcatRef, lineCount, capturedAt
  - errors: LogcatCollectionError
- collectCrash() -> CrashResult
  - params: none
  - returns: crashId, crashRef, crashType, stackTrace, capturedAt
  - errors: CrashCollectionError
- collectPermissionState() -> PermissionStateResult
  - params: none
  - returns: permissionStateId, permissions: list, capturedAt
  - errors: PermissionStateCollectionError
- collectNotifications(packageId: str = "") -> NotificationCollectionResult
  - params: packageId: str (default "" for all packages)
  - returns: notificationId, notifications: list, capturedAt
  - errors: NotificationCollectionError
- reset() -> DeviceResetResult
  - params: none
  - returns: reset: bool, resetTimestamp
  - errors: DeviceResetError
- snapshot() -> DeviceSnapshotResult
  - params: none
  - returns: snapshotId, snapshotRef, deviceStateFingerprint
  - errors: DeviceSnapshotError
- restore(snapshotId: str) -> DeviceRestoreResult
  - params: snapshotId: str
  - returns: restored: bool, restoreTimestamp
  - errors: DeviceRestoreError
- release() -> DeviceReleaseResult
  - params: none
  - returns: released: bool, releaseTimestamp
  - errors: DeviceReleaseError
```

### 2.69 AndroidBuildAdapter

**Owner:** TA §73.13 · **Contract:** CONTRACT.RUNTIME.PROMPT_CONTRACT · **Projected at:** —

```text
AndroidBuildAdapter
- adapterId
- adapterVersion
- technologyPlanHash
- toolchainLockId
- buildVariant
- workingDirectory
- environmentFingerprint
- commandPlan
- artifactRules

AndroidBuildAdapter operations
- build() -> AndroidBuildObservation
  - params: none (uses locked adapter state: technologyPlanHash, toolchainLockId, buildVariant)
  - returns: buildId, exitCode, artifactIds, artifactFingerprints, diagnostics, logs, reproducibilityStatus
  - errors: BuildError, ToolchainError, BuildTimeoutError
- inspectArtifact(artifactId: str) -> ArtifactInspectionResult
  - params: artifactId: str
  - returns: artifactId, fingerprint, sizeBytes, signingState, manifestSummary
  - errors: ArtifactInspectionError, ArtifactNotFoundError
- sign(packageId: str, signingConfig: SigningConfig) -> SigningResult
  - params: packageId: str, signingConfig: SigningConfig
  - returns: signingId, certificateFingerprint, signingScheme, artifactFingerprint
  - errors: SigningError, SigningPolicyViolationError
- export(artifactId: str, destination: ExportDestination) -> ExportResult
  - params: artifactId: str, destination: ExportDestination
  - returns: exportId, destinationPath, byteCount, contentHash, reconciliationReference
  - errors: ExportError, ExportTimeoutError, DestinationUnavailableError
```

### 2.70 AndroidBuildObservation

**Owner:** TA §73.13 · **Contract:** CONTRACT.RUNTIME.PROMPT_CONTRACT · **Projected at:** —

```text
AndroidBuildObservation
- buildId
- sourceRevisionId
- toolchainLockId
- adapterId
- adapterVersion
- environmentFingerprint
- exitCode
- artifactIds
- artifactFingerprints
- diagnostics
- logs
- reproducibilityStatus
- capturedAt
```

### 2.71 BoundaryOperationProjection

**Owner:** TA §74 · **Contract:** CONTRACT.RUNTIME.INTEGRATION_BOUNDARY · **Projected at:** —

```text
BoundaryOperationProjection
- operationRef
- boundaryId
- state: PLANNED | AUTHORIZED | DISPATCHED | RUNNING | WAITING |
          OBSERVED | VALIDATED | APPLIED | RETRYABLE_FAILURE |
          CANCEL_REQUESTED | CANCELLED | BLOCKED | SAFELY_FAILED
- specializedStateRef
- timeoutPolicyRef
- cancellationPolicyRef
- retryAttempt
- idempotencyKey
- transactionRef
- observationRefs
- evidenceRefs
- validationRef
- downstreamEffectRefs
- invalidationRefs
```

### 2.72 AndroidServiceIntegration

**Owner:** TA §74.1 · **Contract:** CONTRACT.RUNTIME.INTEGRATION_BOUNDARY · **Projected at:** —

```text
AndroidServiceIntegration
- integrationId
- appBoundaryRef
- endpointIdentity
- requestSchemaRef
- responseSchemaRef
- protocolVersion
- adapterRef
- authenticationProfileRef
- credentialReference
- datastoreOwner: local_android | external_service |
                  user_managed_supporting_service
- persistenceSchemaRef
- offlineAndCachePolicy
- idempotencyPolicy
- requiredOperationality: IntegrationState (build spec §5.7.2; the minimum acceptable `IntegrationOperationality.aggregateState`, build spec §5.7.5)
- functionalScenarioRefs
- acceptanceEvidenceRefs
- privacyAndNetworkPolicy
```

### 2.73 UiHierarchyObservation

**Owner:** TA §74.2 · **Contract:** CONTRACT.RUNTIME.INTEGRATION_BOUNDARY · **Projected at:** —

```text
UiHierarchyObservation
- observationId
- taskId
- previewRevisionId
- deviceSessionId
- projectRevisionId
- applicationStateFingerprint
- hierarchyFormat
- hierarchyReference
- redactionPolicyId
- capturedAt
- truth: REQUESTED | OBSERVED | VERIFIED | STALE | INVALIDATED
- evidenceId
```

### 2.74 ExportVerificationRecord

**Owner:** TA §74.3 · **Contract:** CONTRACT.RUNTIME.INTEGRATION_BOUNDARY · **Projected at:** —

```text
ExportVerificationRecord
- exportId
- artifactId
- sourcePathReference
- destinationPathReference
- sourceArtifactHash
- destinationHash
- byteCount
- destinationFileIdentity
- exportOperationState: REQUESTED | COPYING | COPIED | UNKNOWN |
                        RECONCILING | VERIFIED | FAILED | BLOCKED
- postCopyCheck
- policyDecisionId
- packagingProfileId
- artifactKind: APK | AAB | SOURCE
- sourceRevision
- checkpointId
- sourceFileIdentity
- requestFingerprint
- idempotencyKey
- signingIdentityBindingId
- validationDecisionId
- promotionDecisionId
- reconciliationReference
- failureEvidenceId
- deploymentDelivery: REQUIRED_APK | DECLARED_AAB_OPTIONAL | SOURCE_ACCESS_ONLY
- destinationKind: LOCAL_WINDOWS_FILESYSTEM | USER_APPROVED_SOURCE_LOCATION
- evidenceId
- verifiedAt
```

### 2.75 DocumentationCertificationReport

**Owner:** TA §74.5 · **Contract:** CONTRACT.RUNTIME.INTEGRATION_BOUNDARY · **Projected at:** —

```text
DocumentationCertificationReport
- reportId
- documentSnapshotHash
- verifierVersion
- registryVersion
- checksExecuted
- graphClassesChecked
- semanticRulesChecked
- checksUnevaluated
- unevaluatedSubjects
- defectCount
- defects
- result: FAIL | DOCUMENTATION_CERTIFIED_WITH_RUNTIME_SOURCE_SKIPS | DOCUMENTATION_CERTIFIED
- evidenceId
- generatedAt
```

### 2.76 ContentRevisionDraft

**Owner:** TA §85.1 · **Contract:** CONTRACT.RUNTIME.CONTENT_INTELLIGENCE · **Projected at:** —

```text
ContentRevisionDraft
- contentType
- locale
- key
- proposedValue
- placeholderSchema
- pluralizationModel
- localeFallback
- sourceLocale
- terminologyReferences
- toneProfile
- brandVoiceProfile
- accessibilityContext
```

### 2.77 ContentMutation

**Owner:** TA §85.1 · **Contract:** CONTRACT.RUNTIME.CONTENT_INTELLIGENCE · **Projected at:** —

```text
ContentMutation
- mutationId
- contentId
- baseProjectRevision
- proposedContentRevision: ContentRevisionDraft
- requestedBy
- requirementIds
- transactionId
```

### 2.78 ContentValidationResult

**Owner:** TA §85.1 · **Contract:** CONTRACT.RUNTIME.CONTENT_INTELLIGENCE · **Projected at:** —

```text
ContentValidationResult
- validationId
- contentRevisionId
- status
- checks
- evidenceIds
- projectRevision
- createdAt
```

### 2.79 ContentPropagationPlan

**Owner:** TA §85.1 · **Contract:** CONTRACT.RUNTIME.CONTENT_INTELLIGENCE · **Projected at:** —

```text
ContentPropagationPlan
- propagationId
- contentRevisionId
- affectedSurfaceIds
- affectedLocaleIds
- affectedResourceIds
- affectedTestIds
- affectedPreviewIds
- invalidationIds
```

### 2.80 TerminologyProfile

**Owner:** TA §85.1 · **Contract:** CONTRACT.RUNTIME.CONTENT_INTELLIGENCE · **Projected at:** —

```text
TerminologyProfile
- profileId
- projectId
- terms
- forbiddenTerms
- aliases
- locale
- version
```

### 2.81 ContentEvidence

**Owner:** TA §85.1 · **Contract:** CONTRACT.RUNTIME.CONTENT_INTELLIGENCE · **Projected at:** —

```text
ContentEvidence
- evidenceId
- contentRevisionId
- observationId
- validationId
- projectRevision
- freshness
- invalidationState
```

### 2.82 ConversationMessage

**Owner:** TA §86.1 · **Contract:** CONTRACT.RUNTIME.CONVERSATION_CONTEXT · **Projected at:** —

```text
ConversationMessage
- messageId
- conversationId
- sequence
- role
- contentReference
- attachmentIds
- sourceEventId
- createdAt
```

### 2.83 ConversationTaskLink

**Owner:** TA §86.1 · **Contract:** CONTRACT.RUNTIME.CONVERSATION_CONTEXT · **Projected at:** —

```text
ConversationTaskLink
- linkId
- conversationId
- taskId
- relationship
- projectRevision
- createdAt
```

### 2.84 ConversationRequirementIndex

**Owner:** TA §86.1 · **Contract:** CONTRACT.RUNTIME.CONVERSATION_CONTEXT · **Projected at:** —

```text
ConversationRequirementIndex
- requirementId
- sourceMessageId
- canonicalRequirementId
- status
```

### 2.85 ConversationDecisionIndex

**Owner:** TA §86.1 · **Contract:** CONTRACT.RUNTIME.CONVERSATION_CONTEXT · **Projected at:** —

```text
ConversationDecisionIndex
- decisionId
- sourceMessageId
- canonicalDecisionId
- locked
```

### 2.86 ConversationRebaseRecord

**Owner:** TA §86.1 · **Contract:** CONTRACT.RUNTIME.CONVERSATION_CONTEXT · **Projected at:** —

```text
ConversationRebaseRecord
- recordId
- conversationId
- fromProjectRevision
- toProjectRevision
- reason
- affectedTaskIds
- conflictingRequirementIds
- resolution
- createdAt
```

### 2.87 ToolchainProvisioningManifest

**Owner:** TA §49.4 · **Contract:** — · **Projected at:** —

```text
ToolchainProvisioningManifest
- manifestVersion
- nirmanReleaseVersion
- signature
- toolchainRoot
- baselineApiLevel
- baselineAbi: x86_64
- baselineImageVariant: google_apis
- components
  - componentId
  - kind: JDK | CMDLINE_TOOLS | PLATFORM_TOOLS | BUILD_TOOLS | PLATFORM | EMULATOR | SYSTEM_IMAGE | HYPERVISOR_DRIVER
  - sourceKind: SDK_REPOSITORY | VENDOR_URL
  - sourceRef
  - version
  - sha256
  - byteSize
  - licenseId
  - licenseHash
  - installPath
  - onDemand: bool
- deviceProfiles
  - profileId
  - hardwareProfile
  - resolution
  - density
  - ramMb
  - systemImageComponentId
- totalDownloadBytes
- requiredFreeBytes
- createdAt
```

### 2.88 ToolchainProvisioningRecord

**Owner:** TA §49.4 · **Contract:** — · **Projected at:** —

```text
ToolchainProvisioningRecord
- provisioningRunId
- manifestVersion
- environmentId
- windowsAccountSid
- hostArchitecture: X64
- networkPath: DIRECT | SYSTEM_PROXY | PAC
- proxyHost
- state: NOT_PROVISIONED | CONSENT_REQUIRED | WAITING_NETWORK | DOWNLOADING | VERIFYING | INSTALLING | HYPERVISOR_REQUIRED | AVD_CREATING | FIRST_BOOT | SNAPSHOT_SAVED | READY | PROVISIONED_UNVERIFIED | FAILED_INTEGRITY | FAILED_DISK | USER_REQUIRED | UNAVAILABLE
- capabilityClassification: AVAILABLE | REPAIRABLE | USER_REQUIRED | UNAVAILABLE
- componentResults
  - componentId
  - source
  - expectedSha256
  - observedSha256
  - installedPath
  - result: INSTALLED | FAILED_INTEGRITY | SKIPPED_PRESENT | HOST_UNSUPPORTED | FAILED
- licenseAcceptance
  - licenseHash
  - manifestVersion
  - acceptedAt
  - acceptedByAccountSid
- consent
  - downloadBytesShown
  - requiredFreeBytesShown
  - freeBytesObserved
  - acceptedAt
- hypervisorAction: NONE | WHPX_ENABLED | AEHD_INSTALLED | FIRMWARE_BLOCKED
- elevationPerformed: bool
- restartRequired: bool
- detectedNotUsed
  - kind
  - path
  - version
- avdId
- snapshotId
- readinessEvidenceId
- environmentFingerprintAfter
- userRequiredDecisionIds
- startedAt
- completedAt
```

### 2.89 RenderTransport

**Owner:** TA §10.7 · **Contract:** — · **Projected at:** —

```text
RenderTransport
- renderTransportId
- renderTransportVersion
- renderTransportGeneration
- previewSurfaceId
- deviceId
- deviceSessionId
- runtimeSessionId
- transportKind: SHARED_MEMORY_RING | WEBRTC_LOOPBACK
- controlEndpoint
- pixelFormat: RGBA8888
- width
- height
- maxFrameRate
- ringDepth
- backpressurePolicy: DROP_OLDEST
- staleAfterMs
- gpuMode: HOST_GPU | SWIFTSHADER
- presentationSurface: SWAPCHAIN_PANEL | WRITEABLE_BITMAP
- state: OPENING | STREAMING | IDLE | LOST | CLOSED
- lastFrameSequence
- lastFrameAt
- frameNotice: volatile FrameNotice projection; not durable event state
  - frameNoticeId
  - previewSurfaceId
  - ringSlot
  - frameStamp
  - droppedFrameCount
- frameStamp: volatile FrameStamp identity projection; not durable evidence
- createdAt
- closedAt
```

`frameNotice` and `frameStamp` are volatile transport projections. They are not durable `PreviewSyncEvent` records, do not carry an `eventSequence`, are not replayed, and cannot independently update `PreviewProjection`; `FrameNotice`'s field set is owned by §2.111, and `FrameStamp`'s canonical field list is defined at §2.137 (volatile transport metadata, never durable evidence); the `FrameStamp` identity consumed by `FrameQualityObservation.frameStampId` is bound in §2.110. The canonical durable preview state is represented by `PreviewSyncEvent`, `PreviewProjection`, `PreviewProjectionReducer`, and `PreviewSyncEvidenceRecord` (build spec §71.1).

### 2.90 WorkerConnection

**Owner:** TA §57.11 · **Contract:** — · **Projected at:** —

```text
WorkerConnection
- connectionId
- workerRunId
- leaseId
- workerProcessId
- pipePath
- handshakeVersion
- capsVersion
- launchTokenDigest
- workerMessageKinds: HELLO | HEARTBEAT | MODEL_CALL | PROPOSAL | CAPABILITY_QUERY | REASONING_ARTIFACT | DELIBERATION_RECORD | CANCEL_ACK | EXIT
- supervisorMessageKinds: WELCOME | CYCLE_INPUT | MODEL_EVENT | PROPOSAL_RESULT | CAPABILITY_ANSWER | DECISION | PAUSE | RESUME | CANCEL | CLOSE | FENCE | REPLACE | PLAN_SUPERSEDED | RECONCILE | RECOVER
- admittedAt
- heartbeatIntervalMs
- lastHeartbeatAt
- state: CONNECTING | ACTIVE | STALE | ENDED
- endedReason
- exitCode
- openedAt
- closedAt
- reconnectPolicy: RESUMABLE | FRESH
- resumeCursor (last durably applied sequence per ordering stream at disconnect)
- reservedControlLane: boolean (true means reserved-capacity control lane, not merely higher priority)
- controlMessageKinds: HEARTBEAT | CANCEL | CANCEL_ACK | PAUSE | RESUME | FENCE | REPLACE | PLAN_SUPERSEDED | RECONCILE | RECOVER | CLOSE
- lastAckAppliedSequence
```

Worker-to-supervisor message kinds are HELLO, HEARTBEAT, MODEL_CALL, PROPOSAL, CAPABILITY_QUERY, REASONING_ARTIFACT, DELIBERATION_RECORD, CANCEL_ACK, and EXIT; supervisor-to-worker message kinds are WELCOME, CYCLE_INPUT, MODEL_EVENT, PROPOSAL_RESULT, CAPABILITY_ANSWER, DECISION, PAUSE, RESUME, CANCEL, CLOSE, FENCE, REPLACE, PLAN_SUPERSEDED, RECONCILE, and RECOVER.

### 2.91 ScreenModel

**Owner:** TA §74.2 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
ScreenModel
- screenModelId
- observationId
- deviceSessionId
- previewRevisionId
- applicationStateFingerprint
- packageId
- activityName
- windowKind: APP | SYSTEM_DIALOG | KEYGUARD | LAUNCHER | INPUT_METHOD
- elements: ordered list of ScreenElement
  - elementIndex
  - resourceId
  - className
  - text
  - contentDescription
  - bounds
  - clickable: true | false
  - longClickable: true | false
  - scrollable: true | false
  - editable: true | false
  - checkable: true | false
  - checked: true | false
  - enabled: true | false
  - focused: true | false
  - depth
  - parentIndex
- actionableElementCount
- screenFingerprint
- redactionPolicyId
- capturedAt
```

### 2.92 ScreenGraph

**Owner:** TA §62.1 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
ScreenGraph
- screenGraphId
- taskId
- projectRevisionId
- artifactFingerprint
- deviceSessionId
- goldenSnapshotId
- explorationPolicyId
- maxDepth
- maxActionsPerScreen
- nodes: list of ScreenGraphNode
  - screenFingerprint
  - screenModelId
  - activityName
  - firstReachedAt
  - unexploredActionCount
- edges: list of ScreenGraphEdge
  - fromScreenFingerprint
  - action
  - targetIdentity
  - toScreenFingerprint
  - observedResult: NAVIGATED | UNCHANGED | DIALOG | CRASHED | ANR | EXTERNAL_INTENT | LAUNCHER_EXIT
  - interactionId
- coveredRequirementIds
- uncoveredRequirementIds
- status: EXPLORING | COMPLETE | BOUNDED | ABORTED
- createdAt
- completedAt
```

### 2.93 DeviceHygienePolicy

**Owner:** TA §10.3 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
DeviceHygienePolicy
- deviceHygienePolicyId
- policyVersion
- deviceSessionId
- animationScale: 0
- keyguardDisabled: true
- stayAwake: true
- setupWizardSkipped: true
- locale
- timezone
- fontScale
- densityOverride
- autoRotateDisabled: true
- systemDialogHandling: list of SystemDialogRule
  - dialogKind: RUNTIME_PERMISSION | APP_CRASH | ANR | KEYGUARD | SETUP_WIZARD | SYSTEM_UPDATE | EXTERNAL_INTENT_CHOOSER
  - handling: ANSWER_PER_SCENARIO | CAPTURE_AND_DISMISS | DISMISS | CANCEL
  - evidenceRequired: true | false
- appliedAt
- verificationFingerprint
- status: PENDING | APPLIED | VERIFIED | FAILED
```

### 2.94 GoldenSnapshot

**Owner:** TA §10.3 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
GoldenSnapshot
- goldenSnapshotId
- deviceSessionId
- deviceProfileId
- systemImageDigest
- deviceHygienePolicyId
- snapshotRef
- deviceStateFingerprint
- takenAt
- restoreCount
- lastRestoredAt
- lastRestoreDurationMs
- status: TAKING | READY | STALE | INVALID
```

### 2.95 ContractDouble

**Owner:** TA §74.1 · **Contract:** CONTRACT.RUNTIME.INTEGRATION_BOUNDARY · **Projected at:** —

```text
ContractDouble
- contractDoubleId
- sessionId
- taskId
- integrationId
- requestSchemaRef
- responseSchemaRef
- errorSchemaRef
- listenAddress: loopback only
- listenPort
- guestEndpoint
- fixtureSetRef
- recordedExchangeCount
- evidenceLabel: DOUBLE_BACKED
- status: STARTING | SERVING | STOPPED | FAILED
- startedAt
- stoppedAt
```

### 2.96 RepairPattern

**Owner:** TA §51.1 · **Contract:** CONTRACT.RUNTIME.VERIFICATION · **Projected at:** —

```text
RepairPattern
- repairPatternId
- patternVersion
- failureFamily
- fingerprintMatcher
- classifier
- severity
- likelyCause
- allowedScope
- preconditions
- operationType
- repairSteps
- recoveryAttemptPolicy
- checkpointRule
- validationCommand
- evidenceRequirements
- trust: BUILT_IN | PROMOTED | CANDIDATE
- promotionEvidenceRefs
- sourceImprovementProposalId
- successCount
- failureCount
- createdAt
- updatedAt
- hypotheses: list<string>
- predictedObservations: list<string>
- discriminatingTests: list<string>
- selectedHypothesis: string | null
- rejectedHypotheses: list<string>
- repairOutcomeEvidenceIds: list<string>
- repairSuccessInvariant: "successful repair does not confirm causal hypothesis; promotion requires validated evidence and regression/evaluation gates"
```

### 2.97 VisualObservation

**Owner:** TA §74.2 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
VisualObservation
- observationId
- screenshotId / frameIdentity
- sourceRevision
- buildFingerprint
- artifactFingerprint
- installIdentity
- runtimeSessionId
- deviceStateFingerprint
- textElements: list
- componentCandidates: list
- geometry: map
- semanticRoles: map
- visualStates: map
- interactionAffordances: map
- hierarchy: map
- accessibilitySemantics: map
- confidence: float
- truthStatus: UNTRUSTED | OBSERVED | VERIFIED
- evidenceIds: list<string>
- normalizationProfileRef: reference<NormalizationProfile>
- comparisonMethod: string
- maskedRegionRefs: list<reference<MaskedRegion>>
- comparisonResult: PASS | FAIL | NOT_VALIDATED
- similarityScore: float | null
- pixelDiffRatio: float | null
```

These fields describe the reproducible comparison operation, not the visual
meaning of the screen. `comparisonMethod`, normalization, and masks MUST be
revision-bound and evidence-backed. `similarityScore` and `pixelDiffRatio`
alone MUST NOT establish behavioral correctness or completion.

### 2.97.1 ReasoningStreamEvent

**Owner:** TA §55.2 · **Contract:** — · **Projected at:** TA §55.2

```text
ReasoningStreamEvent
- event_id
- sequence
- session_id
- task_id
- worker_id
- trace_id
- project_revision
- event_type
- status
- title
- summary
- rationale_summary
- uncertainty_summary
- action_category
- policy_reference_ids
- evidence_ids
- redaction_flags
- created_at
- supersedes_event_id
```

### 2.98 OrchestrationWiringMatrix

**Owner:** BS §84 · **Contract:** CONTRACT.RUNTIME.INTEGRATION_BOUNDARY · **Projected at:** —

```text
OrchestrationWiringMatrix
- wiringId: uuid (unique runtime traversal identity; one per traversal)
- boundaryId: uuid (resolves exactly one IntegrationBoundaryContract)
- attemptId: integer (monotonic retry counter; 1 for first attempt)
- producer: string (component name)
- consumer: string (component name)
- schema: string (schema block reference)
- revisionId: uuid
- taskId: uuid
- workerId: uuid (optional; null for non-worker boundaries)
- correlationId: uuid (preserved across retries)
- causationId: uuid (causal parent)
- authority: string (authority component name)
- persistenceEvent: string (event type)
- evidenceRef: string (evidence ID; optional)
- status: OPEN | COMPLETED | FAILED | RECOVERING | CANCELLED | INVALIDATED
- successTransition: string (state transition)
- failureTransition: string (state transition)
- recoveryTransition: string (state transition)
- staleBehavior: STALE | IGNORE | REJECT
- duplicateBehavior: IDEMPOTENT | QUARANTINE | REJECT
- cancelBehavior: PRESERVE_CHECKPOINT | ROLLBACK | ABANDON
- restartBehavior: RESUME_FROM_CHECKPOINT | RECONCILE | FAIL_SAFE
- operationRef: string (operation identifier)
- payloadSchemaRef: string (schema reference)
- responseSchemaRef: string (schema reference)
- protocolVersion: string
- adapterOrBridgeRef: string (adapter/bridge reference)
- boundaryVersion: string (explicit boundary version)
- transactionDomain: local | device | local_or_device | external_effect | none
- permissionProfileRef: string (permission profile reference)
- lifecyclePolicyRef: string (lifecycle policy reference)
- timeoutPolicy: string (timeout policy reference)
- cancellationPolicy: string (cancellation policy reference)
- retryPolicy: string (retry policy reference)
- compatibilityRef: string (compatibility reference)
- inputHash: string (hash of input payload)
- outputHash: string (hash of output payload)
- invalidationDependencyRefs: string[] (invalidation dependency IDs)
- downstreamEffectRefs: string[] (downstream effect IDs)
- createdAt: timestamp
- completedAt: timestamp (optional; null until COMPLETED/FAILED/CANCELLED)
```

### 2.99 ScreenGraphAnalysisRecord

**Owner:** TA §62.2 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
ScreenGraphAnalysisRecord
- analysisId
- screenGraphId
- taskId
- projectRevisionId
- artifactFingerprint
- maxDepth
- maxActionsPerScreen
- totalNodes
- totalEdges
- reachableNodes
- unreachableNodes
- deadEndNodes
- coveragePercentage
- uncoveredRequirementIds
- unreachableStates: list of { screenFingerprint, reason }
- deadEnds: list of { screenFingerprint, actionableElementCount }
- suggestedTests: list of { targetFingerprint, pathFromLauncher, testIntent }
- analysisAt
```

### 2.100 RequirementCoverageReport

**Owner:** BS §56.6 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
RequirementCoverageReport
- reportId
- taskId
- projectRevisionId
- totalRequirements
- coveredRequirements
- uncoveredRequirements
- requirementToScenario: map of { requirementId, scenarioIds[] }
- uncoveredRequirementDetails: list of { requirementId, class, confidence, suggestion }
- generatedAt
```

### 2.101 ProjectMemoryEntry

**Owner:** TA §31.3 · **Contract:** CONTRACT.RUNTIME.MEMORY · **Projected at:** —

```text
ProjectMemoryEntry
- entryId
- sourceEpisodes: string[]
- technologyPlanRef
- failureFamily
- failureFingerprint
- affectedSurfaces: string[]
- repairStrategy
- repairOutcome: SUCCESS | PARTIAL | FAILURE
- confidence: float
- crossRevisionImpact: string[]
- recommendations: string[]
- createdAt
- lastValidatedAt
```

### 2.102 AndroidSemanticState

**Owner:** TA §62.2 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
AndroidSemanticState
- semanticStateId
- screenFingerprint
- componentRole: INPUT | DISPLAY | NAVIGATION | FORM | DATA_LIST | DIALOG | SETUP | AUTHENTICATION | EMPTY | ERROR | SUCCESS
- currentUiState: LOADING | EMPTY | ERROR | SUCCESS | READY | PARTIAL
- availableActions: list of { actionKind, targetComponent, preconditions }
- resultingState: UIState after action
- persistedEffect: DB_WRITE | PREFERENCE_UPDATE | NETWORK_REQUEST | FILE_IO | NONE
- lifecycleDependency: activity_lifecycle | service_lifecycle | broadcast_receiver | content_provider
- permissionDependency: list of { permission, state: REQUIRED | GRANTED | DENIED | REQUESTED }
- referenceSnapshot: ScreenModel reference
- capturedAt
```

### 2.103 StateSpaceCoverageModel

**Owner:** TA §62.1 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
StateSpaceCoverageModel
- coverageId
- taskId
- projectRevisionId
- artifactFingerprint
- dimension: EMPTY_STATE | LOADING_STATE | ERROR_STATE | SUCCESS_STATE | INVALID_INPUT | PROCESS_DEATH | CONFIGURATION_CHANGE | BACKGROUND_FOREGROUND | PERMISSION_DENIAL | OFFLINE_ONLINE | DEEP_LINK_ENTRY | DATABASE_MIGRATION | AUTH_EXPIRY | DUPLICATE_TAP | STALE_NETWORK
- requirementId: string
- tested: boolean
- evidenceId: string
- riskFactor: LOW | MEDIUM | HIGH
- expansionRequired: boolean
- expandedDimensions: list of { dimension, rationale }
- capturedAt
- transitionCoverageMatrix
- uncoveredTransitions
- riskWeight
- requiredForCompletion
- coverageEvidenceIds
```

### 2.103.1 ScenarioValidationMatrix

**Owner:** TA §62.1 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
ScenarioValidationMatrix
- matrixId
- scenarioId
- revision
- baselineRunId
- repairedRunId
- regressionRunIds
- faultRuns
- invariantResults
- metamorphicResults
- negativeProofResults
- determinismStatus
- completionEligibility
- evidenceIds
```

### 2.104 RequirementToImplementationGraph

**Owner:** TA §62.4 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
RequirementToImplementationGraph
- graphId
- taskId
- projectRevisionId
- requirementId
- behaviorContract: list of { input, expectedOutput, preconditions, postconditions }
- uiStateTransition: { fromState, action, toState }
- implementationSymbols: list of { symbolName, symbolKind, file, line }
- dependencies: list of { dependencyName, kind, version }
- scenarioId: string
- observedState: { preState, action, postState }
- evidenceId: string
- artifactId: string
- causalSurface: { component, symbol, dependency, confidence }
- createdAt
```

### 2.105 ProofSynthesis

**Owner:** BS §56.6 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
ProofSynthesis
- proofId
- taskId
- projectRevisionId
- requirementId
- claim: string
- requiredProof: list of { proofKind, acceptanceCriterion }
- acquiredEvidence: list of { evidenceId, evidenceKind, result }
- independentValidation: boolean
- remainingUncertainty: list of { uncertaintyKind, confidence }
- completionEligibility: ELIGIBLE | NOT_ELIGIBLE | PARTIAL | BLOCKED
- completionReason: string
- aggregatedProof: { totalRequirements, proven, unproven, blocked }
- synthesizedAt
```

### 2.106 ArchitectureFitnessReport

**Owner:** TA §62.8 · **Contract:** CONTRACT.RUNTIME.AGENT_BUILDABILITY · **Projected at:** —

```text
ArchitectureFitnessReport
- reportId
- taskId
- projectRevisionId
- technologyPlanId
- complexityMetrics: { dependencyCount, nativeBridgeCrossings, lifecycleCouplingScore, testabilityScore }
- recurringFailurePatterns: list of { patternId, frequency, technologyPlanRootCause }
- fitnessScore: 0.0-1.0
- proposedRevisions: list of { technologyKind, rationale, expectedImprovement }
- feedbackLoopRecord: { requirementSynthesisId, appliedRevisionId }
- generatedAt
```

### 2.107 RepairExperimentationRecord

**Owner:** TA §30.3 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
RepairExperimentationRecord
- experimentId
- taskId
- projectRevisionId
- failureId
- hypothesisId
- discriminatingProbe: { probeKind, expectedOutcome, observedOutcome }
- candidateRepairs: list of { repairId, technologySurface, isolationBranch }
- validationResults: list of { candidateId, passed, evidenceId }
- winner: repairId
- winnerEvidence: evidenceId
- learnedPattern: patternId
- startedAt
- completedAt
```

### 2.108 DeviceMatrixRiskProfile

**Owner:** TA §65 · **Contract:** CONTRACT.RUNTIME.DEVICE_MATRIX · **Projected at:** —

```text
DeviceMatrixRiskProfile
- profileId
- requirementId
- riskFactors: list of { factor, severity }
- requiredDimensions: list of { dimension, rationale }
- expandedProfiles: list of { formFactor, apiLevel, abi, orientation }
- evidenceThreshold: { minDevices, minApis, minAbis }
- coverageStatus: COVERED | PARTIAL | UNCOVERED
- createdAt
```

### 2.109 AndroidRuntimeObservation

**Owner:** TA §10.7 · **Contract:** CONTRACT.RUNTIME.PREVIEW_SYNC · **Projected at:** —

```text
AndroidRuntimeObservation
- observationId
- emulatorSessionId
- applicationProcessId
- projectRevisionId
- artifactFingerprint
- previewRevisionId
- launchSessionId
- renderTransportGeneration
- activityOrComponent
- lifecycleState
- screenFingerprint
- applicationStateFingerprint
- deviceStateFingerprint
- uiHierarchyFingerprint
- logcatWindowRef
- capturedAt
- observedAt
- observationSequence
- causalityId
- evidenceIds
```


**Cross-schema binding:** `AndroidRuntimeObservation.previewRevisionId` MUST equal `PreviewRevision.previewRevisionId`. `AndroidRuntimeObservation.artifactFingerprint` MUST equal `PreviewRevision.artifactFingerprint`. `AndroidRuntimeObservation.emulatorSessionId` MUST equal `PreviewRevision.emulatorSessionId`. `AndroidRuntimeObservation.renderTransportGeneration` MUST equal `RenderTransport.renderTransportGeneration`. `AndroidRuntimeObservation.observationSequence` is monotonic per `previewRevisionId`.
### 2.110 FrameQualityObservation

**Owner:** TA §10.7 · **Contract:** CONTRACT.RUNTIME.PREVIEW_SYNC · **Projected at:** —

```text
FrameQualityObservation
- previewRevisionId
- projectRevisionId
- emulatorSessionId
- renderTransportGeneration
- frameSequence
- frameStampId
- runtimeObservationId
- observedAt
- frameId
- resolution
- pixelFormat
- blankPixelRatio
- dominantLuma
- edgeDensity
- changedPixelRatioFromPrevious
- frameAgeMs
- captureLatencyMs
- transportLatencyMs
- renderLatencyMs
- isVisuallyFrozen
- isLikelyBlank
- isLikelySystemSurface
- droppedFrameCountDelta
- surfaceHealth: HEALTHY | DEGRADED | LOST
- sequenceGapDetected: boolean
```

### 2.111 FrameNotice

**Owner:** TA §10.7 · **Contract:** CONTRACT.RUNTIME.PREVIEW_SYNC · **Projected at:** —
> **Schema projection:** `FrameNotice` is registered at §2.111 and referenced by `RenderTransport.frameNotice` (§2.89). Owner: TA §10.7.

Volatile display message from `RenderTransport` to `PreviewHost`. A `FrameNotice` is not a `PreviewSyncEvent`, is never appended to the durable event log, carries no `eventSequence`, is never replayed, and is dropped without record when the reader is behind. Frame pixels and frame notices never travel through the durable event log.

```text
FrameNotice
- frameNoticeId
- previewSurfaceId
- ringSlot
- frameStamp
- droppedFrameCount
```
**Identity binding:** `FrameQualityObservation.frameSequence` MUST equal `FrameStamp.frameSequence`. `FrameQualityObservation.frameStampId` MUST reference the active frame stamp. Without both identity bindings, a quality detector could certify an old frame.
### 2.112 BuildGateRecord

**Owner:** TA §84.1 · **Contract:** — · **Projected at:** —

```text
BuildGateRecord
- gate_id
- stage: compile | target_build | bundle | artifact_inspection | install | launch | runtime_validation | platform_specific_validation | recovery_validation | certification
- platform
- environment_id
- revision
- command_or_operation_ref
- evidence_ids
- result: VERIFIED | UNVERIFIED | UNAVAILABLE | USER_REQUIRED | FAILED
- recorded_at
```

### 2.113 WorkerHandoff

**Owner:** BS §29.5 · **Contract:** — · **Projected at:** —

```text
WorkerHandoff
- filesChanged
- assumptions
- dependencies
- testsCompleted
- evidenceReferences
- unresolvedIssues
- recommendedNextAction
- summary (BS §23.4; TA §6.4)
- filesInspected (BS §23.4; TA §6.4)
- commandsRun (TA §6.4)
- confidence (TA §6.4)
- frontierDelta: list of { frontierItemId, fromState, toState, evidenceId } (TA §34.4)
- remainingUnproven: list of frontierItemId (TA §34.4)
- handoffId
- workerId
- leaseId
- attemptId
- projectRevision
- taskGraphRevision
- planRevision
- contextIntegrityHash
- reservationEpoch
- baseSourceFingerprint
- resultSourceFingerprint
- evidenceWatermark
- handoffState: SUBMITTED | ACCEPTED | REJECTED_STALE | REVALIDATION_REQUIRED | INTEGRATED
```


### 2.114 SwarmPlan

**Owner:** TA §58.5 · **Contract:** — · **Projected at:** —

```text
SwarmPlan
- parallelGroups
- serializedDependencies
- workerProfiles
- interfaces
- leases
- capacityReservations
- integrationCheckpoints
- planRevision
- projectRevision
- taskGraphRevision
- joinPolicies
- admissionPolicy
- coordinationPolicy
- outcomeFeedbackRefs
- recoveryCapacityReservation
```


**Hardening note:** `SwarmPlan` is vocabulary normalization for the TA §58.5 emission sentence: it pins the sentence's seven nouns as field names. It closes no defect and no mandatory contract gap; no consumer, persistence, or registry entry is implied, and the seven nouns gain no sub-schemas here.

### 2.115 InterfaceAgreement

**Owner:** BS §23.4 · **Contract:** — · **Projected at:** —

```text
InterfaceAgreement
- apiShapes?
- sharedTypes?
- routeContracts?
- databaseSchemas?
- eventFormats?
- designTokens?
- artifactContracts? (TA §6.5)
- taskGraphRevision
- taskRevisionId
```

### 2.116 WorkerLease

**Owner:** TA §27.4 · **Contract:** — · **Projected at:** —

```text
WorkerLease
- workerId
- taskId
- nodeId
- workspace
- processId
- attemptId: integer (identical to WorkerAssignment.attemptId, SCHEMAS §1.61; one identity)
- leaseStart
- leaseExpiry
- heartbeatSequence
- resourceSnapshot
- cancellationState
```

### 2.117 WorkspaceLease

**Owner:** BS §52.8 · **Contract:** — · **Projected at:** —

```text
WorkspaceLease
- workspaceId
- ownerWorker
- taskId
- parentCheckpoint
- leaseState
- acquisitionTime
- heartbeat
- expiration
- cleanupPolicy
- recoveryPolicy
- currentRevision
- staleOwnerHandling
```
### 2.118 CoordinationStallRecord

**Owner:** TA §58.13 · **Contract:** — · **Projected at:** —

```text
CoordinationStallRecord
- recordId
- taskId
- graphRevision
- planRevision
- executionEpochId
- observedAtEventId
- observationWindowStartEventId
- observationWindowEndEventId
- activeWorkerIds
- activeLeaseIds
- frontierBefore
- frontierAfter
- dependencyResolutions
- validatedEvidenceDelta
- revisionAdvance
- integrationAdvance
- messageActivity
- heartbeatActivity
- stallFingerprint
- response: REPLAN | REPARTITION | SERIALIZE | REPLACE | BACKTRACK | ESCALATE
- recoveryRecordId
- detectionKind: STALL | LIVELOCK
- repeatedSignature (graph state + plan revision + frontier + evidence watermark + failure fingerprint + strategy)
- repeatCount
- repeatThreshold: N
```

### 2.119 ExecutionEpoch

**Owner:** TA §58.14 · **Contract:** — · **Projected at:** —

```text
ExecutionEpoch
- epochId
- taskId
- parentEpochId
- graphRevision
- planRevision
- projectRevision
- checkpointId
- startEventId
- endEventId
- sealedState: OPEN | SEALED | ROLLED_FORWARD
- continuationSnapshotHash
- eventWatermark
- activeWorkerIds
- activeLeaseIds
- pendingMessageIds
- unresolvedEffectIds
- requiredEvidenceIds
- inFlightMessageIds
- deliveredUnappliedMessageIds
- mailboxWatermarks (per scope/stream last durably applied sequence)
- orderWatermarks (per ordering stream next expected sequence)
```

### 2.120 AwaitCondition

**Owner:** TA §58.11 · **Contract:** — · **Projected at:** —

```text
AwaitCondition
- conditionId
- ownerWorkerId (the waiting worker)
- taskId
- scopeId
- predicate (durable, evaluatable wait predicate)
- wakeCondition (event/result identity that satisfies the predicate)
- cancellationLineage
- graphRevision
- taskRevisionId
- planRevision
- executionEpochId
- createdEventId
- state: WAITING | SATISFIED | CANCELLED | SUPERSEDED
- satisfiedByMessageId
- satisfiedAtEventId
```

### 2.121 JoinBarrierState

**Owner:** TA §58.5.1 · **Contract:** — · **Projected at:** —

```text
JoinBarrierState
- barrierId
- taskId (parent fan-in node)
- graphId
- graphRevision
- taskRevisionId
- planRevision
- executionEpochId
- expectedChildren
- completedChildren
- failedChildren
- acceptedResults (result/message IDs)
- quorumCount
- joinPolicy: ALL | ANY | QUORUM(n) | OPTIONAL
- joinRevision
- state: OPEN | SATISFIED | CANCELLED | SUPERSEDED
- satisfiedAtEventId
```

### 2.122 TaskRevision

**Owner:** TA §45.3 · **Contract:** — · **Projected at:** —

```text
TaskRevision
- taskRevisionId
- taskId
- parentTaskRevisionId?
- graphRevision
- createdByTransactionId
- createdAt
- contractFingerprint
```

`TaskRevision` is the immutable identity of a task's authoritative semantic contract; a committed contract mutation mints a new `taskRevisionId` (technical architecture §45.3; ADR-248).

### 2.123 PremiseInvalidationRecord

**Owner:** TA §58.12 · **Contract:** — · **Projected at:** —

```text
PremiseInvalidationRecord
- invalidationId
- factId
- contradictingEvidenceId
- proposedByWorkerId?
- dependentNodeIds
- affectedTaskRevisionIds
- affectedAssignmentIds
- marking: INVALIDATED | REVALIDATION_REQUIRED
- quarantinedEvidenceIds
- quarantinedArtifactIds
- dissemination: PUSH | RECONCILIATION | BOTH
- graphRevision
- planRevision
- executionEpochId
- state: PROPOSED | ADMITTED | PROPAGATED | RESOLVED | SUPERSEDED
- resolution?: REVALIDATED_COMPATIBLE | REPLANNED | DISCARDED_ON_PROOF (required once state = RESOLVED)
- createdByEventId
- createdAt
```

A falsified premise becomes durable authoritative state here and propagates to every currently dependent active assignment (technical architecture §58.12.1; ADR-249); the record commits before any push notification.

### 2.124 TrajectoryAssessment

**Owner:** TA §72.7 · **Contract:** — · **Projected at:** —

```text
TrajectoryAssessment
- assessmentId
- assessmentScope: PROJECT | TASK
- taskId?
- intentBasisRefs
- evidenceBasisRefs
- triggerKind: MEANINGFUL_GRAPH_PROGRESS | EPOCH_TRANSITION | STRATEGY_CHANGE | ACCUMULATED_CONTRADICTION
- triggerEventId
- verdict: TRAJECTORY_ALIGNED | TRAJECTORY_DRIFTED
- findings
- evidenceRequestIds?
- proposal: CONTINUE | REPLAN | BRANCH_ALTERNATIVE
- graphRevision
- planRevision
- executionEpochId
- consumedByDecisionId?
- createdByEventId
- createdAt
```

An assessment may recommend a change in course; only existing authoritative planning/reconciliation machinery may enact it (technical architecture §72.7.1; ADR-250). At most one assessment per (graphRevision, planRevision, executionEpochId, triggerKind) boundary.

### 2.125 BrandManifest

**Owner:** TA §56.2 · **Contract:** — · **Projected at:** —

```text
BrandManifest
- manifest_id
- version
- app_identity
- semantic_brand_description
- source_prompt_hash
- source_screenshot_ids
- color_system
- typography_intent
- spacing_intent
- theme_behavior
- requested_asset_types
- accessibility_expectations
```

### 2.126 AssetManifestEntry

**Owner:** TA §56.2 · **Contract:** — · **Projected at:** —

```text
AssetManifestEntry
- asset_id
- brand_manifest_version
- asset_type
- source_intent
- source_screenshot_ids
- output_path
- format
- dimensions
- density_or_adaptive_variant
- content_hash
- provider_model_metadata
- generation_status
- integration_status
- validation_status
- regeneration_history
- source_prompt_hash
- source_seed
```

### 2.127 FeedbackRecord

**Owner:** TA §44.3.3 · **Contract:** — · **Projected at:** —

```text
FeedbackRecord
- feedbackId
- sessionId
- projectId
- taskRevision
- kind: correction | rating | clarification_answer | implicit_dissatisfaction
- source: ui_chat | annotation_overlay | rating_bar | error_report
- requirementNodeRef: string | null
- content: string
- ratingValue: integer | null
- annotatedArtifactRef: string | null
- timestamp
```

### 2.128 RequirementDelta

**Owner:** TA §44.3.3 · **Contract:** — · **Projected at:** —

```text
RequirementDelta
- deltaId
- sourceFeedbackId
- targetRequirementId: string | null
- targetRequirementRevision: integer | null
- deltaKind: add | modify | remove | clarify
- description: string
- proposedAcceptanceCriteria: string[]
- proposedApplicableContractRevisions: string[]
- proposalStatus: PROPOSED | ADMITTED | REJECTED
- admittedRequirementId: string | null
- admittedRequirementRevision: integer | null
- timestamp
```

### 2.130 ProviderRequestProvenance

**Owner:** TA §24.4 · **Contract:** — · **Projected at:** —

```text
ProviderRequestProvenance
- provenanceId: string (uuid)
- logicalRequestId: string (uuid)
- taskId: string
- workerId: string
- sessionId: string
- conversationId: string | null
- correlationId: string
- causationId: string
- promptClass: COORDINATOR | WORKER | SKILL | DELIBERATION | REVIEW
- promptContractId: string
- promptContractVersion: string
- runtimeInstructionArtifactId: string | null
- runtimeInstructionArtifactHash: string | null
- templateId: string | null
- templateVersion: string | null
- templateHash: string | null
- contextId: string
- contextIntegrityHash: string
- goalRevision: string | null
- planRevision: string | null
- projectRevision: string | null
- evidenceRevision: string | null
- providerProfileId: string
- modelId: string
- providerAdapterId: string
- providerAdapterVersion: string
- providerNeutralRequestHash: string
- retryEquivalenceFingerprint: string
- requestSettingsHash: string
- toolSchemaHash: string | null
- structuredOutputSchemaHash: string | null
- privacyClassification: string
- providerContextEnvelopeRef: string
- localRetentionClass: SESSION | PROJECT | USER_PINNED
- deletionStatus: ACTIVE | DELETION_REQUESTED | DELETED
- retentionDependencyRefs: list of { dependencyKind: ACTIVE_TASK | PENDING_RETRY | UNRESOLVED_EXTERNAL_EFFECT | RECOVERY | EVIDENCE | USAGE_ATTRIBUTION | AUDIT_HOLD, dependencyId }
- invalidationDependencyRefs: string[]
- attemptIds: string[]
- normalizedResponseEventRefs: string[]
- proposalRefs: string[]
- validationEvidenceRefs: string[]
- schemaVersion: string
- createdAt: timestamp
- updatedAt: timestamp
```

### 2.131 ProviderRequestAttempt

**Owner:** TA §24.6 · **Contract:** — · **Projected at:** —

```text
ProviderRequestAttempt
- attemptId: string (uuid)
- provenanceId: string
- logicalRequestId: string
- attemptNumber: integer
- retryReason: INITIAL | TRANSIENT_FAILURE | RATE_LIMIT | CONTINUATION | RECONCILED_RETRY | FAILOVER
- providerProfileId: string
- modelId: string
- externalEffectId: string
- modelRequestId: string (ModelRequest.requestId; reused by ModelEvent.requestId)
- providerRequestId: string | null (provider-issued request identifier; reused by UsageRecord.providerRequestId when available)
- backgroundOperationId: string | null
- usageRecordIds: string[]
- responseId: string | null
- attemptState: PREPARED | ISSUED | STREAMING | COMPLETED | FAILED | CANCELLED | UNKNOWN | RECONCILING | RESOLVED
- terminalModelEventRef: string | null
- reconciliationEvidenceRefs: string[]
- startedAt: timestamp
- completedAt: timestamp | null
```

### 2.132 ContractDoubleScenario

**Owner:** TA §74.1 · **Contract:** CONTRACT.RUNTIME.INTEGRATION_BOUNDARY · **Projected at:** —

```text
ContractDoubleScenario
- scenarioId
- contractDoubleId
- integrationId
- requestMatcherRef
- responseSchemaRef
- responseFixtureRef
- faultMode: SUCCESS | VALIDATION_ERROR | AUTHENTICATION_FAILURE | AUTHORIZATION_FAILURE | RATE_LIMIT | RETRY_AFTER | TIMEOUT | DISCONNECT_BEFORE_HEADERS | DISCONNECT_DURING_BODY | MALFORMED_RESPONSE | PARTIAL_RESPONSE | DUPLICATE_RESPONSE | OUT_OF_ORDER_RESPONSE | UNKNOWN_SUBMISSION_OUTCOME | SCHEMA_EVOLUTION
- deterministicClock
- latencyProfile
- invocationLimit
- expectedClientBehavior
- coveredRequirementIds
- evidenceLabel: DOUBLE_BACKED
```

### 2.133 AndroidArtifactInspectionRecord

**Owner:** TA §74.3 · **Contract:** CONTRACT.RUNTIME.INTEGRATION_BOUNDARY · **Projected at:** —

```text
AndroidArtifactInspectionRecord
- inspectionId
- artifactId
- artifactFingerprint
- projectRevisionId
- toolchainLockId
- artifactKind: APK | AAB
- packageName
- versionCode
- versionName
- minSdk
- targetSdk
- signingIdentityRef
- manifestDigest
- dexDigests
- resourceTableDigest
- nativeLibraryInventory
- abiInventory
- permissionInventory
- exportedComponentInventory
- assetManifestComparison
- embeddedSecretFindings
- debuggable
- backupPolicy
- cleartextPolicy
- unexpectedEntries
- sbomRef
- result: PASS | FAIL | BLOCKED
- evidenceIds
- inspectedAt
```


### 2.134 PreflightReport

**Owner:** TA §53.2 · **Contract:** CONTRACT.RUNTIME.EVIDENCE · **Projected at:** BS §47.2, TA §53.2

```text
PreflightReport
- report_id
- session_id
- technology_plan_hash
- environment_snapshot_id
- checks[]
  - area
  - status
  - severity
  - probability
  - blocker
  - evidence_ids
  - mitigation
  - fallback
  - autonomous_repair_allowed
- overall_status
```

### 2.135 SupervisorConnection

**Owner:** TA §57.3 · **Contract:** CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE · **Projected at:** BS §76, TA §57.3

```text
SupervisorConnection
- connection_id
- ui_instance_id
- supervisor_instance_id
- protocol_version
- installation_identity
- authenticated_user_scope
- project_scope
- last_event_sequence
- heartbeat_state
- supervisor_health
- reconnect_policy
```

### 2.136 LaunchSession

**Owner:** TA §10.7 · **Contract:** CONTRACT.RUNTIME.PREVIEW_SYNC · **Projected at:** TA §10.7

```text
LaunchSession
- launchSessionId
- previewRevisionId
- projectRevisionId
- artifactId
- artifactFingerprint
- emulatorSessionId
- deviceId
- applicationProcessId
- deviceSessionId
- externalEffectId
- startedAt
- committedAt
```

### 2.137 FrameStamp

**Owner:** TA §10.7 · **Contract:** CONTRACT.RUNTIME.PREVIEW_SYNC · **Projected at:** TA §10.7

```text
FrameStamp
- frameSequence
- capturedAt
- monotonicTimestamp
- deviceId
- emulatorSessionId
- runtimeSessionId
- renderTransportGeneration
- previewRevisionId
- projectRevisionId
- artifactFingerprint
- deviceStateFingerprint
- applicationStateFingerprint
- runtimeObservationId
- interactionCausalityId
- width
- height
- pixelFormat
- pixelBufferGeneration
```

### 2.138 NormalizationProfile

**Owner:** TA §74.2 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
NormalizationProfile
- normalizationProfileId
- projectRevision
- label
- normalizationKind: EXACT_PIXELS | SCALED | RESAMPLED | COLOR_NORMALIZED | LAYOUT_ALIGNED | CUSTOM
- targetWidth: integer
- targetHeight: integer
- scaleMode: NONE | FIT | FILL | STRETCH
- pixelFormat: string
- colorSpace: string
- systemUiHandling: INCLUDE | EXCLUDE
- animationHandling: SETTLE_THEN_CAPTURE | IGNORE_REGION
- createdAt
- evidenceIds: list<string>
```

### 2.139 MaskedRegion

**Owner:** TA §74.2 · **Contract:** CONTRACT.RUNTIME.E2E · **Projected at:** —

```text
MaskedRegion
- maskedRegionId
- projectRevision
- normalizationProfileRef: reference<NormalizationProfile>
- label
- regionKind: RECTANGLE | POLYGON | ELEMENT_BOUNDS | FULL_FRAME
- bounds: { x: integer, y: integer, width: integer, height: integer } | null
- polygonPoints: list of { x: integer, y: integer } | null
- elementSelector: string | null
- reason: VOLATILE_CONTENT | CLOCK | ANIMATION | ADVERTISEMENT | PRIVACY | PLATFORM_CHROME | CUSTOM
- createdAt
- evidenceIds: list<string>
```
### 2.140 AndroidCapabilityRegistry

**Owner:** TA §89.1 · **Contract:** — · **Projected at:** —

```text
AndroidCapabilityRegistry
- compositions
- deviceMatrix
- fixtures
- knownExclusions
- registryId
- schemaVersion
- toolchainLocks
```

### 2.141 TechnologyComposition

**Owner:** TA §89.1 · **Contract:** — · **Projected at:** —

```text
TechnologyComposition
- buildPlugins
- compositionId
- deviceApis
- language
- mixedArchitecture
- nativeModules
- runtimeLayer
- uiFramework
```

### 2.142 ToolchainLock

**Owner:** TA §89.1 · **Contract:** — · **Projected at:** —

```text
ToolchainLock
- compatibleRange
- component
- lockedVersion
```

### 2.143 FixtureRecord

**Owner:** TA §89.1 · **Contract:** — · **Projected at:** —

```text
FixtureRecord
- compositionId
- evidenceStatus
- fixtureId
- lastVerifiedAtEpochSeconds
```

### 2.144 KnownExclusion

**Owner:** TA §89.1 · **Contract:** — · **Projected at:** —

```text
KnownExclusion
- description
- exclusionId
- rationale
```

### 2.145 AndroidDiagnostic

**Owner:** TA §89.2 · **Contract:** — · **Projected at:** —

```text
AndroidDiagnostic
- detectedAtEpochSeconds
- diagnosticId
- kind
- message
- remediation
- schemaVersion
- status
```

### 2.146 DeviceSession

**Owner:** TA §89.3 · **Contract:** — · **Projected at:** —

```text
DeviceSession
- apiLevel
- connectionState
- deviceId
- formFactor
- isEmulator
```

### 2.147 AndroidLogEntry

**Owner:** TA §89.4 · **Contract:** — · **Projected at:** —

```text
AndroidLogEntry
- entryId
- level
- message
- recordedAtEpochSeconds
- schemaVersion
- tag
```

### 2.148 InstallStatus

**Owner:** TA §89.4 · **Contract:** — · **Projected at:** —

```text
InstallStatus
- deviceId
- errorMessage
- installedAtEpochSeconds
- packageName
- schemaVersion
- state
```

### 2.149 ReloadStatus

**Owner:** TA §89.4 · **Contract:** — · **Projected at:** —

```text
ReloadStatus
- deviceId
- errorMessage
- reloadedAtEpochSeconds
- schemaVersion
- state
```

### 2.150 SigningConfig

**Owner:** TA §89.5 · **Contract:** — · **Projected at:** —

```text
SigningConfig
- configId
- keyAlias
- keyPasswordReference
- keystorePasswordReference
- keystoreReference
- signingScheme
```


## 3. Canonical schema registry

### 3.1 CanonicalSchemaRegistry

**Owner:** TA §36.1 · **Contract:** — · **Projected at:** —

The registered schema identities (ADR-189). Registry membership is fixed by this list and is machine-checkable (ADR-241): every name below either owns a fenced field-list block in this document or is enumerated in the prose-defined identity list that follows the block. Per-schema metadata (owner, contract, projection) stands at each field block's own header; the contract-family registry rows are fixed in technical architecture §36.1. Fence taxonomy (ADR-220): fences in this document set are field-list, enumeration, vocabulary, diagram, or flow fences; only field-list fences are schema blocks under the single-location rule, and a field block is defined by the field-line grammar — an owner line plus field lines. Blocks under three-level headings are field blocks inside the block set — the owner, block, and projection scans apply to them — and are not exempt; only enumeration, vocabulary, diagram, and flow fences are exempt, and those do not move.

```text
CanonicalSchemaRegistry
AutonomousAndroidSession
AndroidConstructionContract
VisualSpecification
AndroidTechnologyPlan
AndroidCapabilityProfile
TaskGraph
WorkerContract
TerminalSession
PreviewRevision
Checkpoint
EvidenceRecord
EvidenceDependency
ValidationResult
CertificationDecision
CompletionDecision
RecoveryRecord
ArtifactRecord
ArtifactSet
IntegrationOperationality
ExternalEffectRecord
IntegrationBoundaryContract
UsageRecord
ProviderProfile
FrontendControlPlaneContract
UICommandRegistry
UICommandEnvelope
ProjectionSnapshot
UIResponseEnvelope
UIErrorEnvelope
EventSubscription
ResourceIntegrityRecord
AgentTrustAssessment
ContextCachePolicy
ContextPackage
AttentionReliabilityProfile
StructuredPatch
AndroidRuntimeIntegrityObservation
ContinuityDimensions
BackgroundContinuityRecord
ExportVerificationRecord
PackagingProfile
SkillPackage
SkillInvocationRecord
SkillAdmission
EnvironmentCapabilityRecord
PlatformCapabilityEntry
ValidationEnvironment
BuildGateRecord
Content
ContentRevision
ContentRevisionDraft
ContentMutation
ContentValidationResult
ContentPropagationPlan
TerminologyProfile
ContentEvidence
ContentDependency
Conversation
ConversationMessage
ConversationAttachment
ConversationRequirement
ConversationDecision
ConversationSuggestion
ConversationTaskLink
ConversationRequirementIndex
ConversationDecisionIndex
ConversationRebaseRecord
ChangeReportRecord
ChangeImpactReport
ScreenModel
ScreenGraph
VisualObservation
DeviceHygienePolicy
GoldenSnapshot
ClarificationRecord
ContractDouble
RepairPattern
SharedSurfaceChangeRequest
LoopHeartbeat
ReasoningStreamEvent
FrameNotice
ConstructionTransaction
ProjectRevisionId
CoordinationStallRecord
ExecutionEpoch
AwaitCondition
JoinBarrierState
TaskRevision
PremiseInvalidationRecord
TrajectoryAssessment
BrandManifest
AssetManifestEntry
CycleDecisionTrace
FeedbackRecord
RequirementDelta
AssetManifest
SchedulerInputSnapshot
SchedulerDecisionSnapshot
DecisionNode
FailureContextPackage
TargetPlatformSet
AndroidToolchainManifest
ChangeIntelligenceRecoveryJob
ConstructionRequirement
LockedDecision
ProviderRequestProvenance
ProviderRequestAttempt
ContractDoubleScenario
AndroidArtifactInspectionRecord
ProviderContextEnvelope
SigningIdentityBinding
ContractCompatibility
Project
AgentTask
ActionRecord
TaskResult
WorkerMessage
WorkingSet
SemanticReservation
E2EScenario
DeviceMatrixEntry
ExternalTrigger
RuntimeDirective
RegressionCase
ResourceProfile
CandidateBranch
ReasoningArtifact
ReflectionRecord
Hypothesis
CapabilityInvocation
DelegationGrant
ExtensionDeclaration
DeliberationRecord
SkillDeliberationProfile
PreviewSyncEvent
PreviewProjection
PreviewProjectionReducer
PreviewSyncEvidenceRecord
ScreenSpec
ComponentSpec
InteractionSpec
ScreenState
FeatureModel
DataModel
IntegrationSpec
TaskPhase
TaskNode
WorkerAssignment
ReasoningCapabilityProfile
RequestSettings
RetryPolicy
TaskContract
AndroidDeviceProfile
InteractionExecutor
Device
VisualReference
PreviewSurface
PreviewInteraction
EnvironmentRecord
GoalContract
Schedule
FileCheckpoint
TaskCheckpoint
RecoveryAttempt
PositionalRecallCell
ExternalToolConnection
ModelRequest
ReasoningSettings
ModelEvent
ToolCallRequest
SelfDevContract
EpisodeRecord
ImprovementProposal
DeviceStateFingerprint
ApplicationStateFingerprint
EnvironmentStateFingerprint
LocalTransaction
DeviceTransaction
ExternalEffectTransaction
SigningOperation
CertificateInspection
AndroidLanguageAdapter
ProviderAdapter
AgentExecutionKernel
AgentLoopRecord
AgentProposal
AgentProfile
SkillExecutionRecord
KnowledgeRelation
KnowledgeArtifact
ToolSession
ValidationPlan
MemoryRecord
ScenarioStep
FailureSignature
VerificationRun
ScenarioDivergence
DirectiveEffect
RuntimeSnapshot
TriggerFiring
ResourceExecutionProfile
ResolvedDependency
ArtifactProvenance
CapabilityDescriptor
DeliberationSession
PreviewRequest
AndroidTechnologyAdapter
AndroidTechnologyAdapterResolution
PreviewModeResolverInput
PreviewModeResolverOutput
AndroidDeviceAdapter
AndroidBuildAdapter
AndroidBuildObservation
BoundaryOperationProjection
AndroidServiceIntegration
UiHierarchyObservation
DocumentationCertificationReport
ToolchainProvisioningManifest
ToolchainProvisioningRecord
RenderTransport
AndroidToolchainLock
WorkerConnection
OrchestrationWiringMatrix
ScreenGraphAnalysisRecord
RequirementCoverageReport
ProjectMemoryEntry
AndroidSemanticState
StateSpaceCoverageModel
ScenarioValidationMatrix
RequirementToImplementationGraph
ProofSynthesis
ArchitectureFitnessReport
RepairExperimentationRecord
DeviceMatrixRiskProfile
AndroidRuntimeObservation
FrameQualityObservation
WorkerHandoff
SwarmPlan
InterfaceAgreement
WorkerLease
WorkspaceLease
PreflightReport
SupervisorConnection
LaunchSession
FrameStamp
NormalizationProfile
MaskedRegion
AndroidCapabilityRegistry
TechnologyComposition
ToolchainLock
FixtureRecord
KnownExclusion
AndroidDiagnostic
DeviceSession
AndroidLogEntry
InstallStatus
ReloadStatus
SigningConfig
```

The registered identities below are prose-defined normative records: their shape is fixed by the cited section's normative text, and they carry no projected field block by declaration (ADR-241). An identity here that gains a field block MUST be removed from this list in the same change; a registered name with neither a field block nor an entry here is a structure defect (build spec §67.11).

- `WorkerContract` — normative shape prose-defined at build spec §79.12; no projected field block (ADR-241).
- `AndroidToolchainLock` — normative shape prose-defined at technical architecture §49.1; no projected field block (ADR-241).
- `ValidationResult` — normative shape prose-defined at technical architecture §84.2; no projected field block (ADR-241).
- `CertificationDecision` — normative shape prose-defined at build spec §5.7.7; no projected field block (ADR-241).
- `CompletionDecision` — normative shape prose-defined at build spec §5.7.7; no projected field block (ADR-241).
- `RecoveryRecord` — normative shape prose-defined at build spec §33.1; no projected field block (ADR-241).
- `ArtifactRecord` — normative shape prose-defined at build spec §33.1; no projected field block (ADR-241).
- `FrontendControlPlaneContract` — registered identity of the frontend control-plane contract family of build spec §76; its authoritative field shape is declared pending (ADR-241); no projected field block.
- `UICommandRegistry` — normative shape prose-defined at build spec §76.1; no projected field block (ADR-241).
- `UICommandEnvelope` — normative shape prose-defined at technical architecture §57.3; no projected field block (ADR-241).
- `ProjectionSnapshot` — normative shape prose-defined at technical architecture §57.3; no projected field block (ADR-241).
- `ResourceIntegrityRecord` — normative shape prose-defined at build spec §72; no projected field block (ADR-241).
- `AgentTrustAssessment` — normative shape prose-defined at technical architecture §78.1; no projected field block (ADR-241).
- `ContextCachePolicy` — normative shape prose-defined at build spec §74; no projected field block (ADR-241).
- `AndroidRuntimeIntegrityObservation` — normative shape prose-defined at build spec §75; no projected field block (ADR-241).
- `PlatformCapabilityEntry` — normative shape prose-defined at technical architecture §84.1; no projected field block (ADR-241).
- `AssetManifest` — normative shape prose-defined at build spec §50.3; no projected field block (ADR-241).
- `ConstructionTransaction` — prose-defined normative identity for the atomic autonomous transaction described by ADR-160 and technical architecture §45.3 and §36.5; no projected field block (ADR-241; ADR-242).
- `ProjectRevisionId` — opaque semantic identity of the ProjectRevision axis; its current value is exposed through the derived Project.currentRevision projection defined by ADR-242; no projected field block (ADR-241; ADR-242).
- `SchedulerInputSnapshot` — normative shape prose-defined at technical architecture §7.1 (Scheduler tick determinism contract: "A scheduler tick MUST consume one immutable `SchedulerInputSnapshot`. The snapshot MUST contain:"); no projected field block (ADR-241).
- `SchedulerDecisionSnapshot` — normative shape prose-defined at technical architecture §7.1 (Scheduler tick determinism contract: "The tick MUST produce one `SchedulerDecisionSnapshot` containing:"); no projected field block (ADR-241).
- `DecisionNode` — normative shape prose-defined at build spec §52.13 (decision nodes, uncertainty, contradiction, and plan recompilation); its implementing component is `DecisionNodeManager` (technical architecture §58.12); no projected field block (ADR-241).
- `FailureContextPackage` — normative shape prose-defined at technical architecture §63.2 (localization pipeline) as the Diagnostic Worker's root-cause product; no projected field block (ADR-241).
- `TargetPlatformSet` — normative shape prose-defined at build spec §5.7.8 (Android target and provider-context boundaries), where it is fixed to `{ANDROID}`; no projected field block (ADR-241).
- `AndroidToolchainManifest` — normative shape prose-defined at build spec §79.7 (platform-specific build and validation skills), recording the locked JDK, Gradle, Android SDK, and platform tools; no projected field block (ADR-241).
- `ChangeIntelligenceRecoveryJob` — prose-defined normative identity of the `RecoveryAuthority`-owned reconstruction job described by build spec §83.2 and technical architecture §87.6; it is a durable, idempotent unit of recovery work keyed by `transactionId`, not a component, authority, or service, and commits only through `RecoveryAuthority`; no projected field block (ADR-241).
