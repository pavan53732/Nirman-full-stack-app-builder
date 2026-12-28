# Nirman Architecture Decision Records

This document holds every architecture decision record (ADR) for Nirman, in numeric order, exactly as accepted. The decision process — purpose, status values, the ADR format, and the review rules — lives in `nirman-decisions.md`; this document holds the decisions themselves (ADR-220). Accepted ADRs are the first rank of document precedence: they lock architectural and product decisions that `nirman-build-spec.md`, `nirman-technical-architecture.md`, and `nirman-milestones.md` then specify, implement, and sequence. A bare `§N` citation inside an ADR refers to the Build Spec unless the sentence qualifies it.

---

## ADR-001: Nirman is a desktop application, not a hosted development platform

**Status:** Accepted  
**Decision:** Nirman will be a Windows-first desktop application that manages local projects and local execution. It may call cloud AI providers when configured, but it will not require hosted code execution for the core workflow.

**Reasoning:** Local execution gives users ownership of source code, previews, builds, and credentials. It also aligns with the product’s core distinction: the application helps build applications on the user’s own computer.

**Trade-off:** Users must install and maintain local development tools. Nirman must therefore provide strong diagnostics, version management, and recovery behavior.

---

## ADR-002: Separate the desktop UI from the local control plane

**Status:** Accepted  
**Decision:** A background control-plane process will own task execution, worker processes, events, approvals, persistence, and recovery. The desktop UI will be a client of that control plane.

**Reasoning:** A UI process can close, crash, or be restarted. Autonomous tasks need a durable owner that can continue or recover independently.

**Trade-off:** The application has more process and IPC complexity than a single-process desktop tool. That complexity is necessary for reliable background execution.

---

## ADR-002A: One user-facing Nirman application with two internal Windows processes

**Status:** Accepted

**Decision:** Nirman is one user-facing Windows desktop product delivered as one installation. Its production implementation consists of two cooperating processes:

| Process | User-facing role | Lifecycle |
|---|---|---|
| `Nirman.exe` | Visible desktop application: chat, projects, editor, preview, tasks, settings, evidence, notifications | Started and managed as the user-facing application |
| `NirmanSupervisor.exe` | Headless autonomous runtime/control plane | Started, monitored, restarted, and stopped automatically; never independently operated by the user |

`NirmanSupervisor.exe` is an implementation/runtime component, not a second user-facing application. It must not expose a normal application window, require separate configuration, create an independent taskbar workflow, or require the user to launch it manually.

The Nirman installer must install and version both executables as one product installation. Starting Nirman must ensure that the compatible supervisor is running. Closing or minimizing `Nirman.exe` must not terminate an eligible autonomous task owned by the supervisor.

The supervisor may continue background execution while the Nirman window is minimized or closed, subject to task policy, resource limits, Windows lifecycle state, and explicit stop conditions. When the user returns, Nirman reconnects to the existing supervisor session and replays durable state and events.

User mental model: one Nirman application, not two applications.

**Amended by ADR-222:** the production installation carries a third, internal executable, `NirmanWorker.exe`, which the supervisor spawns once per worker lease and which is never user-facing, never started by the user, and never a launcher; the one-product contract, the two long-lived processes, and the installer rule ("one installer installs all of them") survive unchanged.

**Reasoning:** Separating presentation from autonomous execution prevents UI crashes, restarts, and closure from destroying long-running work while keeping the product experience equivalent to a single desktop application.

**Trade-off:** The implementation has process/IPC complexity, but that complexity remains invisible to ordinary users. This becomes the canonical terminology all other documents reference.

---

## ADR-003: Use a local transactional database for task state

**Status:** Accepted  
**Decision:** Nirman will use SQLite as the authoritative local transactional store for tasks, workers, events, approvals, checkpoints, policies, and recovery records. Large logs and artifacts will remain in files referenced from the database. A storage substitution requires a new accepted decision, schema-parity evidence, migration evidence, and replay/recovery certification; it is not an implicit equivalent.

**Reasoning:** The application needs durable state, migrations, atomic claims, event sequence numbers, and restart recovery without requiring a cloud database.

**Trade-off:** Database corruption and migration handling become product responsibilities. The runtime must provide integrity checks and safe backups.

---

## ADR-004: Use structured events instead of UI-parsed text

**Status:** Accepted  
**Decision:** The control plane will emit typed, durable events. The UI will render those events instead of parsing model messages or terminal text to infer task state.

**Reasoning:** Typed events allow reliable reconnection, replay, automation, analytics, debugging, and consistent status rendering.

**Trade-off:** Every important operation needs an event schema and versioning policy.

---

## ADR-005: Use allow, ask, and deny permissions

**Status:** Accepted  
**Decision:** Every tool and sensitive operation will resolve to one of three outcomes: allow, ask, or deny. Rules may be scoped by command, path, worker role, task, network category, skill, or external tool.

**Reasoning:** A single global autonomy switch is too coarse. Users need safe automation for routine work while retaining control over credentials, external directories, destructive commands, publishing, and signing.

**Trade-off:** The policy engine and approval UX require careful design. Ambiguous policy behavior is more dangerous than requiring additional approvals.

---

## ADR-006: Isolate write-capable workers

**Status:** Accepted  
**Decision:** Every write-capable worker will use a dedicated Git worktree, copy-on-write workspace, or disposable isolated workspace. Parallel workers must not write to the same mutable directory.

**Reasoning:** Isolation prevents accidental cross-worker corruption and makes reconciliation and rollback possible.

**Trade-off:** Worktrees consume disk space and make dependency installation more expensive. The scheduler must manage cleanup and shared caches carefully.

---

## ADR-007: Reconcile before integrating parallel changes

**Status:** Accepted  
**Decision:** Worker changes must pass through a reconciliation stage before reaching the main workspace. Non-overlapping changes may be applied automatically, while overlapping changes require conflict analysis, validation, and possibly user approval.

**Reasoning:** Blindly copying worker files can silently overwrite behavior. A separate integration workspace provides a safe place to run checks.

**Trade-off:** Parallel development becomes slower when conflicts occur, but correctness and recoverability are more important than maximum concurrency.

---

## ADR-008: Start with one reliable worker before adding swarms

**Status:** Accepted  
**Decision:** The first autonomous release will prioritize one worker that can inspect, plan, edit, preview, test, repair, checkpoint, and summarize. Specialized workers and parallel swarms will be added only after this loop is reliable.

**Reasoning:** Multi-agent coordination multiplies failure modes. Without a reliable single-worker state model, more workers create more activity but not more dependable progress.

**Trade-off:** Advanced demonstrations are delayed, but the core product has a stronger foundation.

---

## ADR-009: Use specialized workers with least privilege

**Status:** Accepted  
**Decision:** Nirman will define the canonical role-based workers recorded in ADR-049: Primary Orchestrator, Repository Scout, Requirements Planner, Architecture Worker, UI Worker, Android Data and Integration Worker, Test and QA Worker, Debugging Worker, Security Worker, Visual QA Worker, Performance Worker, Documentation Worker, Release Worker, and Reconciliation Worker. Each worker receives only the tools, paths, model profile, workspace, and resource policy required for its role.

**Reasoning:** Specialization reduces context pollution, improves task focus, allows cheaper models for narrow tasks, and reduces the blast radius of mistakes.

**Trade-off:** The system needs worker contracts, handoffs, role configuration, and orchestration logic.

---

## ADR-010: Persist durable execution plans

**Status:** Accepted  
**Decision:** Long-running tasks will have a durable execution plan containing objectives, acceptance criteria, dependencies, completed steps, blocked steps, assumptions, and next actions.

**Reasoning:** Long tasks cannot depend on a transient context window. A plan also gives the user a way to inspect and correct the agent’s direction. The task should continue end to end without an arbitrary time-based lock.

**Trade-off:** Plans can become stale. Nirman must update them after important changes and show when the current plan differs from the user’s latest request.

---

## ADR-011: Treat context as an indexed retrieval problem

**Status:** Accepted  
**Decision:** Nirman will maintain a repository map containing files, symbols, dependencies, routes, scripts, and recent changes. The agent will retrieve relevant context within a visible token budget instead of sending the entire project on every turn.

**Amended by ADR-218:** “visible token budget” in this decision means the provider's context capacity — a technical representation constraint fitted by `ContextCapacityPlanner` (TA §59) — never an AI-usage budget, spend ceiling, or execution control; no such budget exists. The retrieval-within-capacity decision and the repository map it scopes survive unchanged.

**Reasoning:** Large projects cannot be handled reliably through repeated full-project prompts. Structured retrieval reduces cost and improves relevance.

**Trade-off:** The index can be incomplete or stale. The runtime must refresh it after edits and allow workers to request full files when necessary.

---

## ADR-012: Make long-running tasks resumable and end-to-end

**Status:** Accepted  
**Decision:** Nirman will support extended background tasks with checkpoints, adaptive resource management, pause, resume, retry, backtracking, and recovery. It will continue end to end by default rather than stopping at an arbitrary duration. It may stop only when a genuine safety, policy, environment, cancellation, or unrecoverable-failure condition is reached.

**Reasoning:** “Do not stop until complete” is the intended product behavior. Unlimited repetition of the same failed action can waste resources, repeat unsafe actions, or hide a missing requirement, so the correct behavior is persistent effort with adaptive resource management, changing strategies, backtracking, and clear escalation only when a genuine stop condition is reached.

**Trade-off:** Some tasks will still stop before completion when a genuine safety, policy, environment, cancellation, or unrecoverable-failure condition is reached. Users may configure explicit hard time or usage caps when they want them, but those caps are not the default.

---

## ADR-013: Use failure fingerprinting and strategy changes

**Status:** Accepted  
**Decision:** The runtime will fingerprint compiler errors, test failures, commands, patches, and validation results. Repeated failures will trigger context cleanup, diagnostic-worker delegation, model escalation, or user escalation rather than identical retries.

**Reasoning:** Repeating the same action is not problem solving. Recovery must change the strategy or gather new evidence.

**Trade-off:** Failure classification adds implementation work and may occasionally escalate too early. The system should make the decision visible and allow a deliberate retry.

---

## ADR-014: Make sandbox strength explicit

**Status:** Accepted  
**Decision:** Nirman will expose native Windows sandbox profiles ranging from trusted local execution to restricted process and disposable emulator-snapshot environments. Isolation is enforced with restricted tokens, Windows Job Objects, ACL-scoped workspaces, environment filtering, process-tree supervision, and resource quotas.

**Reasoning:** A path policy alone cannot contain every process or dependency. Different tasks have different trust levels and resource needs.

**Trade-off:** Stronger native isolation can reduce performance and increase setup complexity. Nirman will tune restricted-process boundaries, workspace ACLs, toolchain isolation, and emulator snapshots without adding another sandbox layer.

---

## ADR-015: Use a dedicated browser profile for automated testing

**Status:** Accepted  
**Decision:** Browser testing is an optional, external, auxiliary capability and never a validation path for the generated Android application. Nirman-managed local Android emulator execution remain the only core validation surface. When enabled, browser testing will use a Nirman-managed disposable profile with no personal cookies, passwords, extensions, or downloads.

**Reasoning:** Automated browser work must not accidentally access or modify the user’s personal browser session.

**Trade-off:** Users must configure test authentication separately if an application requires it. Real-account testing is deferred to explicit user-controlled workflows.

---

## ADR-016: Tie preview state to project revisions

**Status:** Accepted  
**Decision:** Every preview process will be associated with a project revision and checkpoint. Rollback will restart or invalidate a preview when its revision is no longer current.

**Reasoning:** A preview that displays an old or partially restored project creates false confidence.

**Trade-off:** Some rollbacks require a full restart instead of instant hot reload. Correctness is more important than preserving preview continuity.

---

## ADR-017: Support project-specific toolchain versions

**Status:** Accepted  
**Decision:** Projects will declare compatible tool versions, and Nirman will resolve them through local version managers, portable installations, or configured paths, with per-project environment filtering, cache separation, process scopes, and toolchain bindings.

**Reasoning:** A single global Node.js, Java, Android SDK, Rust, or package-manager version cannot support every project reliably.

**Trade-off:** Environment resolution becomes a major subsystem. The MVP should begin with diagnostics and explicit configured paths, then add managed versions.

---

## ADR-018: Keep credentials outside project source

**Status:** Accepted  
**Decision:** API keys and signing secrets will be stored through the operating-system keychain or secure secret provider. Project files, logs, prompts, and exported source must contain references or placeholders, not raw secrets.

**Reasoning:** Generated code and Git repositories are not safe secret stores.

**Trade-off:** The product must explain credential scope and may require users to configure secrets again on another machine.

---

## ADR-019: Use provider-neutral interfaces

**Status:** Accepted  
**Decision:** Nirman will implement a normalized provider interface for text, tools, structured output, vision, streaming, cancellation, capability detection, fallback, and usage telemetry.

**Reasoning:** Users may configure different cloud providers, and task roles may require different model capabilities. ADR-207 restricts Nirman to cloud AI providers only.

**Trade-off:** Provider-specific features cannot always be represented perfectly. Unsupported capabilities must be reported explicitly.

**Supersession note:** ADR-207 and ADR-252 are historical superseded decisions; the active model-locality boundary is ADR-262, and provider-backed model inference remains cloud-only.

---

## ADR-020: Defer publishing and release signing behind approval

**Status:** Accepted  
**Decision:** Local build and export may be automated under policy, but publishing, pushing, release signing, uploading, or submission to external services always requires explicit approval.

**Reasoning:** These actions create external side effects and may have financial, legal, or reputational consequences.

**Trade-off:** Fully unattended release pipelines are deferred until a separate enterprise-grade policy and audit model exists.

---

## ADR-021: Let the configured AI select the complete Android implementation

**Status:** Accepted  
**Amended by ADR-257:** React Native, Expo, Metro, JavaScript hybrid architectures, and Windows ARM64 support described below are retired and must not be implemented.
**Decision:** The product core builds Android applications end to end from user instructions, screenshots, assets, existing project files, emulator requirements, and integrations. The user does not select a framework or template. The technology resolver may choose and combine Java, Kotlin, Android Views, Jetpack Compose, Expo/React Native, custom native modules, Gradle plugins, background services, device APIs, and mixed architectures according to the requirements and validation evidence. The Windows desktop application is the development host, not a generated target.

**Reasoning:** Android applications vary widely in UI technology, device integration, performance, background behavior, packaging, and native dependencies. The configured AI must select the implementation rather than forcing the user to understand the technology stack in advance.

**Trade-off:** The resolver, project synthesizer, environment manager, and validation system must support a much broader Android capability surface. This increases engineering complexity but is required for the product’s end-to-end promise.

---

## ADR-022: Deferred decisions

The following decisions remain intentionally open:

| Topic | Current position | Decision trigger |
|---|---|---|
| Native Windows isolation | Required foundation | Restricted tokens, ACLs, Job Objects, process supervision, resource quotas, and emulator snapshots |
| High-risk restricted-process profile | Future hardening profile | Untrusted dependency and malware workflow requirements |
| Cloud worker execution | Not required for core app | Demand for remote execution without violating local-first principles |
| Multi-device Android preview | Future capability | Stable single-emulator workflow and resource telemetry |
| Automatic commits | Optional and policy-controlled | Reliable checkpoint and review behavior |
| External tool protocol | MCP-compatible adapter or equivalent | First design, issue, documentation, and test integrations |
| Long-term memory | Bounded project memory | Evaluation of retrieval quality and privacy controls |
| Scheduled automation | Safe local tasks only | Background daemon and approval notifications are stable |

---

## ADR-023: Add Goal Mode as a first-class execution contract

**Status:** Accepted  
**Decision:** Goal Mode contains a durable completion condition, validation plan, physical resource requirements, autonomy policy, progress state, and explicit stop conditions.

**Reasoning:** Long-horizon tasks should be evaluated against objective completion conditions rather than ending because a model response ended. A goal contract also allows recovery after restarts and worker handoffs.

**Trade-off:** The validation engine must become more capable, and users must define conditions clearly enough to evaluate.

---

## ADR-024: Background work must be non-blocking

**Status:** Accepted  
**Decision:** Background tasks will run under the control plane without blocking the UI or stealing user focus. The UI will reconnect to durable task streams and provide notifications for completion, failure, and approval.

**Reasoning:** Users should be able to continue working while a long task runs. A background task should behave as an independent local job, not as a modal chat request.

**Trade-off:** The product needs task navigation, notifications, resource sharing, and reconnectable event streams.

---

## ADR-025: Define lifecycle hooks as named product contracts

**Status:** Accepted  
**Decision:** Nirman will expose named session, task, agent-loop, permission, worker, workspace, context, runtime, and configuration hook events. Hooks may be blocking or non-blocking and must be policy-controlled.

**Reasoning:** A named event contract enables security checks, index updates, notifications, recovery, extensions, and integrations without coupling them to model text.

**Trade-off:** Hook ordering, idempotency, timeout, and failure behavior must be documented and tested.

---

## ADR-026: Scheduled automations are a first-class capability

**Status:** Accepted  
**Decision:** Nirman will support recurring local automations with persisted schedules, inherited policies, resource requirements and runtime-integrity constraints, duplicate-run prevention, run history, and notifications.

**Reasoning:** Safe recurring tests, documentation refreshes, dependency checks, and reports should not require a new chat request every time.

**Trade-off:** Scheduling increases the importance of approval expiry, resource limits, and safe handling after the application or computer restarts.

---

## ADR-027: Use two checkpoint tiers

**Status:** Accepted  
**Decision:** Nirman will maintain file-level checkpoints for granular undo and task-level checkpoints for complete project recovery.

**Reasoning:** A single task-level checkpoint is too coarse for small edits, while file-level history alone cannot safely restore a multi-worker project state.

**Trade-off:** The checkpoint manager must track file hashes, project revisions, preview revisions, worker workspaces, and validation snapshots.

---

## ADR-028: Recovery must backtrack, not repeat

**Status:** Accepted  
**Decision:** When a strategy fails repeatedly or structurally, Nirman will restore the last known-good state and try a materially different approach, worker role, context mode, model profile, or validation strategy.

**Reasoning:** Repeating a failed command or patch consumes resources without increasing the probability of success. Backtracking creates a clean state for a new strategy.

**Trade-off:** Backtracking may discard partial work. The discarded state must remain available in an isolated recovery branch or checkpoint for inspection.

---

## ADR-029: Support dual context-scaling modes

**Status:** Accepted  
**Decision:** Nirman will support retrieval-index context for constrained providers and filtered near-full-repository context for providers with sufficient capacity.

**Reasoning:** Provider context capacity varies substantially, and repository-scale work sometimes benefits from broad context while other tasks require precise retrieval.

**Trade-off:** The context engine must estimate budgets, filter secrets and generated files, report included and excluded content, and safely fall back when a large-context request is too large.

---

## ADR-030: Add optional standardized external-tool compatibility

**Status:** Accepted  
**Decision:** Nirman will support an optional standardized external-tool extension layer. The internal Tool Gateway and policy engine remain authoritative for every external action.

**Reasoning:** External systems such as issue trackers, design tools, documentation sources, databases, and browser services should be connectable without hard-coding every integration into the core application.

**Trade-off:** External tools increase the attack surface and privacy complexity. Every connection needs capability discovery, scope, health checks, audit records, and approval policies.

---

## ADR-031: Chat launches tasks but does not own execution

**Status:** Accepted  
**Decision:** The chat interface starts a durable task, while the control plane owns execution, persistence, progress, recovery, and reconnection.

**Reasoning:** Users must be able to leave a task running, continue other work, and return without losing the task state.

**Trade-off:** The UI needs task navigation, event replay, notifications, and a visible background-task model.

---

## ADR-032: Use a durable task graph and expandable execution tree

**Status:** Accepted  
**Decision:** Every autonomous task will have a durable graph of goals, requirements, phases, dependencies, workers, commands, validation, approvals, checkpoints, recovery, and evidence. The UI will present that graph as an expandable execution tree.

**Reasoning:** A generic spinner hides what the agent is actually doing. A nested execution tree makes long-running work inspectable and debuggable.

**Trade-off:** The graph and event model require versioned schemas and careful handling of large tasks.

---

## ADR-033: Completion status must be evidence-backed

**Status:** Accepted  
**Decision:** A task or phase may be marked complete only when its declared evidence requirements pass. Model-generated summaries explain results but cannot serve as proof by themselves.

**Reasoning:** Autonomous systems need objective completion signals such as test results, builds, screenshots, security scans, artifacts, and approvals.

**Trade-off:** Some goals are difficult to verify automatically. Those goals must remain unverified, blocked, or require explicit user acceptance rather than being silently treated as complete.

---

## ADR-034: Use a standard autonomous validation pipeline

**Status:** Accepted  
**Decision:** For Android-target profiles, Nirman will validate through Nirman-managed local Android emulator launch, focused Android checks, build or package validation, security/dependency/reliability checks, Android device/accessibility/visual QA, repair or backtracking, regression checks, and final goal evaluation. Browser validation is optional external auxiliary tooling for a declared non-Android surface and is never required or authoritative for generated Android application completion.

**Reasoning:** Compilation alone does not prove that an application works or that existing behavior was preserved. Android runtime behavior requires supervised Nirman-managed local Android emulator evidence, while auxiliary browser evidence must not be mistaken for Android execution evidence.

**Trade-off:** Validation increases runtime and resource consumption. Project profiles must distinguish required, optional, and unavailable checks.

---

## ADR-035: Request approvals at policy boundaries

**Status:** Accepted  
**Decision:** Routine reversible actions inside an approved workspace should not trigger repeated approval prompts. Protected-file access, risky dependencies, external services, credentials, destructive operations, publishing, signing, and scope expansion require a precise approval request.

**Reasoning:** Asking for every small step destroys autonomy, while unrestricted privileged actions are unsafe.

**Trade-off:** The policy engine must classify actions accurately and bind approvals to exact request fingerprints.

---

## ADR-036: Termination is explicit, bounded, and truthful

**Status:** Accepted  
**Decision:** A task continues end to end until its goal is complete. It terminates only when a required decision is reached, an explicit hard safety or policy limit is hit, a dangerous or unresponsive process must be stopped, the user cancels, the environment or provider is unavailable, or no safe recovery path remains. Ordinary time, token, cost, and usage thresholds are adaptive guardrails, not automatic completion locks.

**Reasoning:** Extended activity does not prove guaranteed completion, but a fixed duration lock would prevent legitimate end-to-end work. Nirman should persist through long tasks, adapt resource use, change strategies, and continue until completion or a genuine stop condition.

**Trade-off:** Some tasks will still stop and require user input when a genuine decision, safety boundary, unavailable capability, or unrecoverable failure is reached. The final result must explain the exact termination classification and remaining conditions. Users may configure hard time or usage caps when they explicitly want them, but those caps are not the default.

---

## ADR-037: Use a provider-neutral Model Gateway

**Status:** Accepted  
**Decision:** Nirman will normalize chat-completion, response-item, message-oriented, and custom provider protocols behind one internal Model Gateway. The gateway will preserve provider-specific raw data while exposing common events for text, tool calls, structured output, vision, streaming, cancellation, usage, request IDs, and errors.

**Reasoning:** Users need to configure custom base URLs and model IDs across supported cloud-hosted providers without changing the agent orchestrator for each provider. ADR-207 excludes local, offline, on-device, and self-hosted model runtimes from product scope.

**Trade-off:** Some providers expose capabilities that cannot be mapped perfectly. The settings page must show detected capabilities and unsupported features explicitly.

**Supersession note:** ADR-207 and ADR-252 are historical superseded decisions; the active model-locality boundary is ADR-262, and local, offline, on-device, and self-hosted model runtimes are outside Nirman model-inference scope.

---

## ADR-038: Make AI settings profile-based and capability-tested

**Status:** Accepted  
**Decision:** The AI Settings page will store multiple provider profiles with protocol, base URL, secure key reference, model IDs, optional specialist models, default parameters, privacy policy, network policy, and capability status. A connection test must validate the selected endpoint and model instead of trusting a provider label.

**Reasoning:** Model providers differ in protocol features, context capacity, tool calling, structured output, vision, streaming, and cancellation behavior.

**Trade-off:** Capability probes add setup requests, but they prevent runtime failures caused by unsupported assumptions.

---

## ADR-039: Use a stable controller for self-development updates

**Status:** Accepted  
**Decision:** Nirman self-development will use a stable launcher/controller that starts, health-checks, promotes, and rolls back replaceable application versions. The running application will never overwrite its own loaded binaries directly.

**Reasoning:** A self-modifying application needs an independent recovery authority. A stable controller can restore the previous version when a candidate fails to start, migrate, connect to IPC, or pass health checks.

**Trade-off:** The product must maintain two version layers and an atomic active-version pointer.

**Placement (aligned with ADR-002A):** the controller is the bootstrap stage of `NirmanSupervisor.exe`, not a separate process; the replaceable half is the versioned application directory (`Nirman.exe` plus the supervisor's control-plane modules). See technical architecture §25.2 and §57.4.

---

## ADR-040: Self-development requires candidate validation before promotion

**Status:** Accepted  
**Decision:** Self-development changes must occur in an isolated worktree and pass static analysis, tests, provider fixtures, sandbox tests, recovery tests, candidate launch, health checks, smoke tasks, task replay, and compatibility checks before promotion.

**Reasoning:** Compilation is not sufficient evidence that an autonomous change is safe. The self-development loop can affect the control plane, provider runtime, database, permissions, and recovery behavior.

**Trade-off:** Self-development takes longer, but it protects the running application and preserves rollback.

---

## ADR-041: Token availability is not a default completion constraint

**Status:** Accepted  
**Decision:** Nirman will continue long-running goals across provider requests and context compactions without a default token or time completion lock. Usage is recorded for telemetry and provider health. The user may configure explicit hard caps, but ordinary thresholds trigger adaptation rather than automatic termination.

**Reasoning:** The user’s configured provider may have ample or unlimited allowance. The product should not prematurely stop an end-to-end task because of a generic internal budget.

**Trade-off:** Long tasks still require provider availability, context management, process protection, and honest stop conditions. Provider-imposed limits remain outside Nirman’s control.

---

## ADR-042: Make the control plane the autonomous runtime authority

**Status:** Accepted  
**Decision:** The control plane and stable supervisor own task graphs, worker leases, runtime ticks, policies, provider requests, tools, checkpoints, validation, recovery, evidence, memory, artifacts, and self-improvement. The desktop UI and model responses are clients or inputs, not authoritative state.

**Reasoning:** Complete autonomy requires continuity across provider requests, worker handoffs, UI restarts, process failures, and validation cycles.

**Trade-off:** The control plane becomes the most important subsystem and requires strong persistence, event ordering, migration, and recovery testing.

---

## ADR-043: Use a graduated recovery ladder

**Status:** Accepted  
**Decision:** Nirman will recover from failures in levels: transient retry, focused diagnostics, context/environment refresh, strategy change, checkpoint backtracking, model or worker escalation, specialist delegation, isolated alternative solution, decision request, and safe escalation.

**Reasoning:** A robust agent should continue autonomously when a safe new strategy exists, while avoiding repeated identical attempts.

**Trade-off:** Recovery takes more time and produces more state, but it materially improves long-horizon reliability.

---

## ADR-044: Measure verified progress, not activity

**Status:** Accepted  
**Decision:** Runtime quality will be measured using evidence-backed progress such as satisfied acceptance conditions, passing tests, reduced errors, valid artifacts, successful environment repair, and stable previews rather than request count or elapsed activity.

**Reasoning:** A task can consume many model requests without improving the project. The runtime must detect unproductive loops and change strategy.

**Trade-off:** Progress evaluation requires structured evidence and project-specific validation signals.

---

## ADR-045: Store episode records for self-evaluation

**Status:** Accepted  
**Decision:** Every task outcome will produce a privacy-filtered episode record containing plan, actions, workers, failures, recoveries, validation, resource telemetry, user corrections, and final classification.

**Reasoning:** Nirman cannot improve reliably without understanding which part of the development loop failed.

**Trade-off:** Episode storage requires retention, redaction, user inspection, and deletion controls.

---

## ADR-046: Self-improvement requires scoped proposals and measurable candidates

**Status:** Accepted  
**Decision:** Recurring validated failures may produce scoped improvement proposals with evidence, hypothesis, affected components, expected metrics, safety impact, test plan, and rollback plan. A proposal must become a candidate before changing runtime behavior.

**Reasoning:** A single failure or model suggestion is insufficient evidence for a permanent rule or runtime change.

**Trade-off:** Self-improvement becomes slower than unrestricted self-editing, but it remains measurable and reversible.

---

## ADR-047: Use canary promotion and automatic rollback

**Status:** Accepted  
**Decision:** Self-improvement candidates will pass targeted tests, broad regression fixtures, provider and sandbox tests, recovery tests, smoke tasks, and representative task replay before canary or promotion. Post-promotion degradation triggers scoped disablement or rollback.

**Reasoning:** Runtime improvements can create regressions in unrelated task classes. Canary and rollback protect active users and projects.

**Trade-off:** The system must maintain baselines, candidate versions, quality metrics, and a stable recovery controller.

---

## ADR-048: Add an explicit Unattended / Full Autonomy profile

**Status:** Superseded
**Superseded by:** ADR-226
**Amended by ADR-226:** the routine-allowed and hard-gated action sets of this decision survive unchanged as the single Autonomous-build policy; what is withdrawn is the existence of a *named selectable profile* beside other profiles. Historical text follows.  
**Decision:** Goal Mode background tasks use a named project-scoped profile that allows routine reversible actions inside the workspace, including dependency installation, local commits, builds, preview restarts, and approved environment repair. External-directory access, raw credentials, destructive commands, operating-system changes, remote pushes, publishing, signing, and unapproved sensitive-data transmission remain denied or hard-gated.

**Reasoning:** Asking for routine project-local actions defeats unattended execution, while allowing privileged or irreversible actions would weaken safety.

**Trade-off:** The user must configure project privacy and network policy once, and the profile must remain visible and auditable.

---

## ADR-049: Maintain one canonical worker registry

**Status:** Accepted  
**Decision:** All documents and runtime components use one worker taxonomy: Primary Orchestrator, Repository Scout, Requirements Planner, Architecture Worker, UI Worker, Android Data and Integration Worker, Test and QA Worker, Debugging Worker, Security Worker, Visual QA Worker, Performance Worker, Documentation Worker, Release Worker, and Reconciliation Worker.

**Amended by ADR-227:** the taxonomy is twenty-one roles — the original fourteen canonical roles plus the seven roles added by ADR-227: Emulator Driver Worker, Diagnostic Worker, Content Worker, Integration Double Worker, Critic Worker, Android Platform Worker, and Backend & Service Engineering Worker. The one-taxonomy rule is unchanged; only the list grew by closure over roles already used by the documents.

**Reasoning:** Multiple unaligned role lists create undefined workers, inconsistent permissions, and impossible registry tests. The data-layer role is named "Android Data and Integration Worker" so it cannot be mistaken for a separate server-side generator. The role builds the generated Android application's data layer, persistence, and outbound integrations; it never produces a server-side deployable.

**Trade-off:** Existing role labels must be migrated to the canonical names, but the registry becomes implementable and auditable. Any legacy data-layer label is superseded by "Android Data and Integration Worker" and must not appear in any document or runtime component.

This decision supersedes every earlier worker-role taxonomy. Legacy role names are historical only and MUST NOT appear in active product specifications, architecture, milestones, tests, runtime registries, or agent instructions.

---

## ADR-050: Use bounded worker nesting and interface agreements

**Status:** Accepted  
**Decision:** The orchestrator chooses swarm size from complexity, dependencies, file boundaries, target platforms, interface agreements, validation needs, and resources. Coupled frontend/backend work requires a shared interface agreement before parallel implementation. Worker nesting is limited to three levels by default, as amended by ADR-227:
the Primary Orchestrator delegates to workers; a worker may request one
Diagnostic Worker child; a Diagnostic Worker may request one observation-only
probe child. A probe child cannot create children, expand permissions, change
the parent contract, or integrate changes.

**Reasoning:** Post-hoc reconciliation alone is insufficient for interdependent work, and unrestricted nesting makes ownership and recovery ambiguous.

**Trade-off:** Some tasks will use fewer workers or serialize work, but coordination quality improves.

---

## ADR-051: Make terminals persistent and Windows-shell explicit

**Status:** Accepted  
**Decision:** Workers use persistent terminal sessions with working directory, environment fingerprint, shell profile, process group, PTY/stdin policy, and rotating logs. Windows shell selection is explicit and recorded. Interactive prompts are classified and handled through the unattended prompt policy.

**Reasoning:** One-shot commands and silent interactive prompts can stall long-running work.

**Trade-off:** The terminal subsystem is more complex, but it supports real development workflows and recoverable unattended execution.

---

## ADR-052: Treat skills as scanned, versioned, permission-neutral packages

**Status:** Accepted  
**Decision:** Skills use a structured package schema with triggers, compatible workers, required tools, input/output schemas, permission requests, scan status, trust status, version, and rollback. Loading a skill never grants permissions; every tool call passes through the policy engine.

**Reasoning:** Instruction packages can introduce unsafe commands, prompt injection, or hidden network behavior if they are not treated like executable extensions.

**Trade-off:** Skill installation requires scanning and lifecycle management, but shared and user-created skills become safer and reproducible.

---

## ADR-053: Resume eligible tasks after reboot and suspend/resume

**Status:** Accepted  
**Decision:** Active unattended tasks register a per-user startup entry, resume after reboot, observe suspend/resume and hibernate transitions, request execution power protection where supported, and restore eligible processes, ports, emulators, and checkpoints. Pending approvals also appear in startup summaries and in-app queues when OS notifications are suppressed.

**Reasoning:** Durable state alone does not provide unattended execution if the control plane does not restart or sleep leaves processes stale.

**Trade-off:** The application needs Windows lifecycle integration and must visibly disclose power-management behavior.

---

## ADR-054: Use fair-share scheduling across projects

**Status:** Accepted  
**Decision:** The global worker pool uses weighted round-robin with priority aging, project minimum service opportunities, task urgency, validation deadlines, and resource eligibility.

**Reasoning:** Per-task concurrency limits do not prevent one project from starving another.

**Trade-off:** A high-priority project may not receive every available worker, but multi-project unattended use remains predictable.

---

## ADR-055: Scale long-horizon state incrementally

**Status:** Accepted  
**Decision:** Repository maps use shards and dependency fingerprints; validation computes affected tests and uses cached results plus regression sharding; checkpoints use retention, content-addressed compaction, and reference-aware pruning; Android tasks use profile-based quotas for JavaScript, native, emulator and combined build workflows; validation includes architectural-drift checks.

**Reasoning:** Large Android projects with JavaScript, native, emulator, device, and build artifacts can make full repository rebuilds, full-suite validation, and unbounded checkpoint storage impractical.

**Trade-off:** The runtime needs dependency graphs, cache invalidation, retention metadata, and periodic full verification.

---

## ADR-056: Present preview and execution evidence together

**Status:** Accepted  
**Decision:** The default workspace shows the running application preview beside a resizable execution surface containing the task graph, worker steps, terminal streams, checkpoints, approvals, validation evidence, and next action. Both surfaces share a project revision identifier.

**Reasoning:** A preview alone does not show what the agent is doing, while a task tree disconnected from the running result makes visual verification harder.

**Trade-off:** The UI requires a coordinated two-pane state model, but users can directly relate behavior to the work that produced it.

---

## ADR-057: Runtime authorities, not models, control execution

**Status:** Accepted  
**Decision:** The target is autonomous system recovery, not model authority. Models may propose plans, edits, tool calls, recovery strategies, and self-improvements, but deterministic lifecycle, permission, sandbox, storage, evidence, recovery, promotion, rollback, and termination authorities control what can execute and what counts as complete.

**Required recovery behavior:** For recoverable failures, the runtime retries, refreshes state, repairs the environment, changes strategy, restores a checkpoint, delegates diagnosis, degrades optional capabilities, or records a safe terminal failure. It must preserve the last known-good state and must not depend on uncommitted model memory.

**Non-delegable controls:** A model, worker, skill, hook, external tool, or UI event cannot grant permissions, bypass isolation, delete recovery state, mark a task complete without evidence, promote an unvalidated candidate, disable mandatory controls, or suppress a hard safety termination.

**Reasoning:** Unbounded model authority would make the system less recoverable and less trustworthy. Autonomous recovery provides the desired hands-off behavior while deterministic authorities preserve safety and correctness.

**Trade-off:** The runtime must implement more control-plane logic and fault-injection tests, but autonomous behavior becomes observable, reversible, and enforceable.

---

## ADR-058: Make Android the sole generated application target

**Status:** Accepted  
**Decision:** The product core generates every supported category of Android application end to end. The user supplies the goal, behavior, visual references, assets, and emulator requirements; the configured AI selects or composes the required Android technologies, creates the project, runs it, validates it, repairs it, and packages it as an installable APK, or an AAB only when the active PackagingProfile requires `APK_AND_AAB`. No framework or template choice is required from the user. The Windows desktop application is the development host and is not a generated target.

**Scope boundary:** Every project-generation request, visual input, preview, validation flow, toolchain, artifact, and autonomous workflow resolves to a dynamically synthesized Android project. Internal bootstraps are allowed as implementation details, but they are not user-facing product limitations.

**Reasoning:** Focusing on one target lets the runtime deeply support Android screens, navigation, permissions, offline behavior, notifications, Nirman-managed local Android emulator testing, Logcat, Gradle, signing boundaries, and emulator-specific validation rather than spreading reliability across unrelated platforms.

**Trade-off:** The application deliberately concentrates on Android development quality, Nirman-managed local Android emulator validation, native build tooling, artifact generation, and autonomous runtime depth instead of spreading implementation effort across unrelated target profiles.

---

## ADR-059: One instruction creates one autonomous Android session

**Status:** Accepted  
**Decision:** A user instruction plus optional screenshots, assets, existing project files, emulator requirements, and integrations creates one durable `AutonomousAndroidSession`. The session owns the application contract, visual specification, technology plan, task graph, workers, terminals, sandbox, preview, checkpoints, validation, recovery, artifacts, and completion state independently of the chat interface.

**Reasoning:** A chat response is too temporary to own long-horizon Android development. A durable session lets the system continue, recover, and resume without routine human intervention.

**Trade-off:** The control plane must persist more state and expose a reconnectable execution surface, but the user can start work once and return to a real result.

---

## ADR-060: Preview revision is authoritative for live Android state

**Status:** Accepted  
**Decision:** The Nirman-managed local Android emulator preview and the execution tree share a `projectRevisionId` and `checkpointId`. A failed candidate cannot replace the last valid preview revision. Screenshots, Logcat, installation state, visual comparisons, and runtime errors belong to the revision that produced them.

**Reasoning:** A live preview is useful only when the user can trust which source state is running and can distinguish a broken candidate from the last known-good app.

**Trade-off:** Preview orchestration requires revision-aware install, reload, capture, and rollback behavior.

---

## ADR-061: Detect stalls through a progress ledger

**Status:** Accepted  
**Decision:** The runtime records progress through changed files, new evidence, preview movement, test transitions, worker handoffs, strategy changes, validated requirements, and artifact transitions. Repeated actions without meaningful progress trigger strategy change, context refresh, delegation, environment repair, checkpoint restore, technology change, or an isolated alternative.

**Reasoning:** Long-running autonomy fails when the system remains active but does not improve the project. Heartbeats and token usage alone are not evidence of progress.

**Trade-off:** The runtime needs progress fingerprints and strategy comparison, but it avoids silent infinite repair loops.

---

## ADR-062: Reconcile swarm outputs before preview or release

**Status:** Accepted  
**Decision:** Parallel workers use isolated workspaces and structured handoffs. A reconciliation worker integrates only validated outputs, resolves conflicts, runs integrated Android checks, updates the preview revision, and creates the next checkpoint.

**Reasoning:** Parallel work is valuable only when the integrated project remains coherent and testable.

**Trade-off:** Reconciliation adds an explicit integration stage, but prevents workers from corrupting the main project or producing contradictory Android implementations.

---

## ADR-063: Full Android capability coverage is an internal acceptance contract

**Status:** Accepted  
**Decision:** The system must validate AI-selected generation across JavaScript-driven Android, Java, Kotlin, Android Views, Jetpack Compose, mixed architectures, custom native modules, background services, WorkManager, notifications, camera and media, location and sensors, Bluetooth and NFC, offline-first storage, API-heavy applications, authentication and permissions, tablet and multi-orientation layouts, device-integrated applications, and APK delivery. These are internal fixture categories, not user-facing templates.

**Reasoning:** The user should describe the application while the configured AI selects and composes the implementation technology.

**Trade-off:** Capability fixtures and toolchain coverage are more complex, but framework knowledge is not pushed onto the user.

---

## ADR-064: APK delivery is a completion gate; AAB is profile-declared

**Status:** Accepted  
**Decision:** Where Android packaging is required, the task cannot be complete without build success, artifact existence, checksum, artifact scan, installation or launch evidence, main-flow results, visual validation, permission behavior, and no unresolved fatal runtime errors. The artifact must link to the source revision and evidence ledger.

**Reasoning:** Source generation or compilation alone does not prove that an Android application works on a device.

**Trade-off:** Completion takes longer and requires Nirman-managed local Android emulator validation, but results are materially more trustworthy.

---

## ADR-065: Use canonical versioned runtime contracts

**Status:** Accepted  
**Decision:** Define versioned contracts for `AutonomousAndroidSession`, `AndroidConstructionContract` (named `AndroidApplicationContract` when this ADR was written; ADR-158 fixed the canonical name), `VisualSpecification`, `AndroidTechnologyPlan`, `TaskGraph`, `WorkerContract`, `TerminalSession`, `PreviewRevision`, `EvidenceRecord`, `RecoveryRecord`, `ArtifactRecord`, and `ProviderProfile`.

**Reasoning:** Autonomous execution becomes unreliable when the UI, model, workers, and persistence layer invent incompatible state shapes.

**Trade-off:** Contract design and migrations add implementation work, but all runtime state becomes inspectable, testable, and replayable.

---

## ADR-066: Use deterministic lifecycle authority

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`

**Status:** Accepted  
**Decision:** The lifecycle authority owns session transitions from creation through planning, synthesis, implementation, preview, validation, recovery, packaging, completion, and safe terminal states. Models and workers may propose transitions but cannot commit them.

**Reasoning:** A model must never become the authority for what state the system is in or whether a task is complete.

**Trade-off:** The control plane becomes more complex, but recovery and fault injection become enforceable.

---

## ADR-067: Use renewable leases plus scoped operation capabilities

**Status:** Accepted  
**Decision:** Long-running Android sessions use renewable leases with heartbeat and progress checks. Sensitive actions use single-use capabilities bound to session, worker, workspace, revision, scope, policy, action type, and expiry.

**Reasoning:** A fixed short execution token is unsuitable for long-horizon work, while unlimited model authority is unsafe. Separating session continuity from sensitive-operation authorization provides both persistence and control.

**Trade-off:** The runtime must manage lease renewal and capability consumption, but long tasks can continue safely.

---

## ADR-068: Use Android-aware project ingestion and revision integrity

**Locks:** `CONTRACT.RUNTIME.WORKSPACE`

**Status:** Accepted  
**Decision:** Project ingestion understands Android and Gradle structures, resources, manifests, native modules, devices, generated outputs, secrets, signing material, and repository state. Reconciliation, preview installation, packaging, and promotion require current project and scope fingerprints.

**Reasoning:** Android projects contain generated files, emulator configuration, credentials, and build outputs that generic file discovery cannot safely treat as ordinary source.

**Trade-off:** Ingestion and fingerprinting are more expensive, but stale or external changes cannot be silently overwritten.

---

## ADR-069: Use a normalized multimodal provider gateway with a deterministic tool broker

**Status:** Accepted  
**Decision:** Normalize configured Chat Completions, Responses-style requests, screenshots, structured outputs, typed tool calls, tool results, streaming task events, cancellation, usage, and provider failures. Providers never receive direct filesystem, process, emulator, or credential access; tool calls pass through the deterministic broker.

**Reasoning:** Users need broad provider configuration and multimodal coding, but provider APIs and model outputs must not control local execution directly.

**Trade-off:** The gateway and broker require adapters and capability detection, but provider portability and security improve.

---

## ADR-070: Separate sandbox and process domains

**Status:** Accepted  
**Decision:** Keep the desktop shell, supervisor, workers, build processes, Nirman-managed local Android emulator manager, preview application, provider transport, and credential service in distinct permission domains.

**Reasoning:** Generated Android code and build tools must not inherit the user’s personal host privileges.

**Trade-off:** Process orchestration is more involved, but host, project, device, network, and credential boundaries remain enforceable.

---

## ADR-071: Separate model claims, runtime events, and evidence

**Locks:** `CONTRACT.RUNTIME.EVIDENCE`

**Status:** Accepted  
**Decision:** A model claim never completes a requirement. Completion requires evidence records produced by deterministic validation services and linked to a project revision, checkpoint, and artifact where applicable.

**Reasoning:** Natural-language claims are not proof of builds, device behavior, visual fidelity, security, or packaging.

**Trade-off:** More evidence storage and validation work is required, but final results are trustworthy and auditable.

---

## ADR-072: Use privacy-scoped memory and replayable task history

**Status:** Accepted  
**Decision:** Maintain separate session, project, runtime-improvement, credential, event, evidence, and replay boundaries. Memory entries carry source, confidence, scope, revision, retention, and deletion metadata. Credentials and signing keys are excluded.

**Reasoning:** Long-horizon autonomy needs memory and replay, but unrestricted memory would create privacy and security risks.

**Trade-off:** Memory governance requires metadata and user controls, but users can correct, delete, fork, and replay work safely.

---

## ADR-073: Make Windows host reliability part of product quality

**Status:** Accepted  
**Decision:** Require offline startup, atomic persistence, migrations, crash recovery, signed per-user installers, upgrade rollback, state preservation, virtualized large-project views, local editor assets, privacy-filtered logs, and memory-leak tests.

**Reasoning:** A local autonomous runtime is only useful if the host survives provider outages, restarts, upgrades, large projects, and partial failures.

**Trade-off:** Installer and lifecycle engineering becomes a first-class workstream rather than a final packaging task.

---

## ADR-074: Android requirement and permission authority

**Status:** Accepted

**Decision:** Nirman will maintain an AndroidRequirementManifest that infers and validates SDK, ABI, manifest, permissions, services, resources, accessibility, localization, background behavior, and release requirements.

**Rationale:** Android capability failures and over-permissioning must be detected deterministically rather than left to model claims or late runtime crashes.

**Consequences:** Each requirement carries source, confidence, affected files, validation rule, status, and evidence. Missing or excessive permissions block promotion until repaired or explicitly governed.

---

## ADR-075: Android repair-pattern registry

**Status:** Accepted

**Decision:** Nirman will maintain a deterministic AndroidRepairRegistry for environment, dependency, source/build, runtime, visual, accessibility, emulator, ADB, packaging, and signing failures.

**Rationale:** Known failure fingerprints should be repaired consistently before expensive open-ended model reasoning is attempted.

**Consequences:** Patterns specify scope, preconditions, retry budget, checkpoint policy, validation, and evidence. Learned repairs require repeated independent validation before trust promotion.

---

## ADR-076: Revision-bound preview fallback hierarchy

**Status:** Accepted · **Amended by:** ADR-236, ADR-257

**Amended by ADR-257:** React Native, Expo, Metro, JavaScript hybrid architectures, and Windows ARM64 support described below are retired and must not be implemented.

**Decision:** PreviewCoordinator selects incremental emulator install, Compose reload, React Native/Expo refresh, APK reinstall, Nirman-managed local Android emulator execution, headless smoke test, or diagnostic preview according to the change and selected technology.

**Rationale:** No single preview mechanism works for every Android technology or change type.

**Consequences:** Every PreviewRevision is bound to source revision, artifact, emulator session/profile, API level, build variant, technology plan, and evidence. Stale preview cannot satisfy completion.

---

## ADR-077: Decision trace without hidden chain-of-thought

**Status:** Accepted

**Decision:** Nirman records concise decision summaries containing inputs, constraints, alternatives, selected action, policy checks, provider/model provenance, confidence, outcome, and evidence links. Hidden chain-of-thought is not stored or exposed.

**Rationale:** Users and developers need to understand important autonomous decisions without creating a sensitive reasoning transcript.

**Consequences:** The UI can explain technology selection, worker routing, repairs, provider changes, checkpoint restores, and preview choices using auditable summaries.

---

## ADR-078: Adaptive ResourceGovernor cannot weaken safety

**Status:** Accepted · **Amended by:** ADR-236

**Decision:** ResourceGovernor may compact context, reduce concurrency, prune safe caches, stop redundant workers, select affected tests, defer nonessential checks, or choose an approved lighter provider. It may never bypass sandboxing, permission checks, evidence, signing, or artifact gates.

**Rationale:** Long-horizon autonomy requires adaptation, but resource pressure must not turn into unsafe execution or false completion.

**Consequences:** CPU, memory, disk, emulator, Gradle, provider, context, log, duration, and device telemetry/capacity signals are monitored and recorded in environment evidence. Provider and context capacity are technical constraints; CPU, memory, disk, process, emulator, and device pressure are runtime-integrity constraints; token, request, cost, and duration usage is telemetry only and never an execution control.

---

## ADR-079: Android data-layer resolution instead of fixed ORM

**Status:** Accepted

**Decision:** The AI and runtime resolve the data layer from requirements using Room/SQLite, direct SQLite, DataStore, encrypted storage, a justified alternative, network cache/synchronization, or a composed strategy.

**Rationale:** Android applications have different storage, offline, encryption, migration, and synchronization needs. A fixed ORM would contradict automatic technology selection.

**Consequences:** The selected strategy is recorded in AndroidConstructionContract and AndroidTechnologyPlan, includes migrations and corruption recovery, and cannot change without plan reconciliation.

---

## ADR-080: Honest safe terminal states

**Status:** Accepted

**Decision:** Nirman prioritizes autonomous recovery and renewable waiting, but supports explicit ProviderUnavailable, BlockedByPolicy, EnvironmentUnrecoverable, Cancelled, and SafelyFailed states.

**Rationale:** Endless mutation loops and hidden blockage are less safe than truthful recovery boundaries.

**Consequences:** Every safe terminal state includes last checkpoint, failure classification, attempted strategies, evidence, recommended resume/fork action, and a replayable history.

---

## ADR-081: Android-only generated target remains invariant

**Status:** Accepted

**Decision:** Sync-AI-derived Windows frameworks, Windows packaging, web generation, fixed framework keyword resolution, Roslyn/XAML requirements, and EF Core requirements are not added to Nirman’s generated-target contract.

**Rationale:** Nirman is permanently an Android-only autonomous application builder. Windows is the desktop host, not a generated application target.

**Consequences:** All requirements, toolchain, preview, repair, artifact, UX, and acceptance logic must resolve to Android projects and APK artifacts.

---

## ADR-082: Integrated Android workflow coordinator

**Status:** Accepted

**Decision:** Nirman will use one durable `IntegratedAndroidWorkflowCoordinator` to connect prompt normalization, contract creation, preflight, technology selection, worker scheduling, transactions, build, preview, testing, quality review, recovery, packaging, and evidence promotion.

**Rationale:** A real coordinator provides a testable lifecycle boundary instead of relying on a large prompt or loosely connected modules.

**Consequences:** Every phase emits durable events and must be idempotent across restart and command replay.

---

## ADR-083: Preflight risk and feasibility gate

**Status:** Accepted

**Decision:** Every substantial session runs a deterministic preflight before expensive generation. It evaluates provider, toolchain, workspace, dependencies, emulator profiles, permissions, signing, storage, and validation capacity.

**Rationale:** Early blocker detection reduces wasted work and makes autonomous recovery more effective.

**Consequences:** Repairable issues may be handled automatically under policy; credentials, policy blocks, and unavailable required emulator profiles remain explicit states.

---

## ADR-084: Independent Android quality gate

**Status:** Accepted

**Decision:** Artifact promotion requires an independent `AndroidQualityGate` covering contract, architecture, build, security, dependencies, runtime, UI, accessibility, performance, tests, and release integrity.

**Rationale:** The worker that writes code must not be the sole authority that judges it.

**Consequences:** Findings are blocking, warning, or informational. A score or model assertion cannot replace evidence.

---

## ADR-085: Proactive failure-mode catalogue

**Status:** Accepted

**Decision:** Nirman will maintain a `FailureModeRegistry` with preventive checks and recovery strategies for Android toolchain, dependency, source, runtime, device, visual, accessibility, packaging, and signing failures. Android device failures in this registry refer only to Nirman-managed local Android emulator sessions; physical Android hardware is out of scope.

**Rationale:** Known failure classes should be detected and repaired consistently before open-ended diagnosis.

**Consequences:** Every pattern has scope, retry policy, checkpoint behavior, stop condition, and evidence requirements. New patterns need independent validation before trust.

---

## ADR-086: Acceptance-test traceability

**Status:** Accepted

**Decision:** Every mandatory Android requirement must map to an acceptance criterion, executable test, selected device/profile, result, evidence, and artifact revision.

**Rationale:** Test quantity is less valuable than traceable proof of required behavior.

**Consequences:** Skipped, blocked, flaky, and not-applicable tests are represented honestly. Missing mandatory validation blocks completion.

---

## ADR-087: Architecture and contract drift detection

**Status:** Accepted

**Decision:** Nirman will compare each major project revision with the approved AndroidConstructionContract and AndroidTechnologyPlan.

**Rationale:** Autonomous systems can gradually lose alignment with the original requirements or architecture.

**Consequences:** Drift cannot be hidden by changing the contract in place. Contract changes require versioning, rationale, reconciliation, and revalidation.

---

## ADR-088: Runtime trace and dependency health intelligence

**Status:** Accepted

**Decision:** Nirman will provide structured runtime trace analysis and dependency health analysis for Logcat, ANRs, native crashes, install failures, permission failures, dependency conflicts, vulnerabilities, licenses, provenance, size impact, and lockfile drift.

**Rationale:** These are recurring sources of Android build and runtime failure and should feed deterministic repair and quality decisions.

**Consequences:** Trace data is redacted before persistence or provider submission. Dependency changes require transaction, restore, build, tests, security checks, and rollback evidence.

---

## ADR-089: Project handbook and release-intelligence report

**Status:** Accepted

**Decision:** Every managed project receives a concise validated handbook, and every promoted APK receives a revision-bound release-intelligence report.

**Rationale:** Users need an understandable project record and trustworthy artifact metadata after autonomous construction.

**Consequences:** Documentation is generated from validated state and cannot claim support beyond retained test and evidence results.

---

## ADR-090: Metrics are evidence for routing, not authority

**Status:** Accepted

**Decision:** Worker, strategy, repair, and validation metrics may improve routing and resource allocation but cannot grant permissions or mark completion.

**Rationale:** Historical success is useful for optimization but is not a safety authority.

**Consequences:** Metrics include success, regression, rollback, time-to-evidence, handoff completeness, and false-positive rates. Security and artifact gates remain deterministic.

---

## ADR-091: Bounded structured reasoning

**Status:** Accepted

**Decision:** Prompt normalization, self-critique, risk prediction, logical consistency, alternative comparison, reflection, and strategy evaluation produce concise structured records. Hidden chain-of-thought is not stored or displayed.

**Rationale:** Nirman needs explainability without retaining sensitive internal reasoning transcripts.

**Consequences:** A decision record contains inputs, constraints, alternatives, selected action, policy checks, provenance, confidence, outcome, and evidence IDs.

---

## ADR-092: Native Windows isolation as the complete sandbox foundation

**Status:** Accepted

**Decision:** Nirman relies exclusively on native Windows isolation as its required execution model, using restricted tokens, Windows Job Objects, ACL-scoped workspaces, environment filtering, process-tree supervision, resource quotas, toolchain isolation, and disposable Android emulator snapshots. No additional isolation runtime is required.

**Rationale:** Nirman needs reliable Windows host integration with Android emulators, GPU acceleration, Nirman-managed local Android emulators, and local toolchains without introducing an additional isolation-runtime dependency.

**Consequences:** Workspace, process, toolchain, policy, and emulator-snapshot authorities are the complete isolation foundation. External sandbox setup, image management, virtual networking, volume management, and related maintenance are outside Nirman.

---

## ADR-093: No unsupported capability-count claims

**Status:** Accepted

**Decision:** Nirman will not use module counts, mechanism counts, or implementation percentages as proof of support. Capability status is derived from executable fixtures, health checks, and retained evidence.

**Rationale:** Quantitative claims without functional proof mislead users and obscure real reliability.

**Consequences:** Documentation and UI must distinguish planned, implemented, validated, degraded, and unavailable capabilities.

---

## ADR-094: Android-only scope remains unchanged

**Status:** Accepted

**Decision:** Web generation, Windows application generation, PWA output, universal web-wrapper generation, Electron as the Nirman shell, and desktop application output are not added. Android remains the sole generated target; C#/.NET + WinUI 3 remains the desktop host architecture.

**Rationale:** The README’s implementation stack is not compatible with Nirman’s product boundary.

**Consequences:** All new workflow, quality, risk, intelligence, preview, toolchain, and artifact services must resolve to Android projects and APK deliverables.

---

## ADR-095: Private internal reasoning with visible structured summaries

**Status:** Accepted

**Decision:** Nirman may use private model reasoning internally for planning, hypothesis generation, self-critique, diagnosis, alternative comparison, and strategy selection. It will not expose or persist verbatim hidden chain-of-thought. Instead, it will produce filtered, concise, structured reasoning summaries for the user.

**Rationale:** Internal reasoning can improve complex autonomous work, while verbatim reasoning transcripts can expose sensitive content, hidden instructions, private data, or unreliable intermediate thoughts. Users still need visibility during long-running sessions.

**Consequences:** A summarizer and filter become mandatory boundaries between model output and the UI, event store, worker handoffs, exports, and evidence system.

---

## ADR-096: ReasoningStreamEvent is separate from runtime authority

**Status:** Accepted

**Decision:** Nirman will stream `ReasoningStreamEvent` records for understanding, constraints, plans, alternatives, decisions, actions, observations, recovery, evidence, waiting, next steps, and completion. A reasoning event can explain a proposed action but cannot authorize a tool, mutation, permission, or artifact promotion.

**Rationale:** Users need real-time transparency, but explanatory text must not be confused with an executable command or proof of success.

**Consequences:** Every visible decision is paired with separate policy, execution, validation, and evidence events where applicable.

---

## ADR-097: Deterministic redaction before display and persistence

**Status:** Accepted

**Decision:** `ReasoningStreamFilter` will redact or withhold API keys, tokens, private keys, passwords, personal data, sensitive project content, complete source files, raw provider messages, hidden instructions, and sensitive paths before streaming, persistence, handoff, or export.

**Rationale:** The reasoning stream must remain useful without becoming a leakage channel.

**Consequences:** Unsafe summaries are replaced with safe generic status events. Redaction metadata is recorded without retaining the withheld content.

---

## ADR-098: Durable authenticated stream with replay

**Status:** Accepted

**Decision:** Reasoning events are persisted with monotonic per-session sequences and delivered through the authenticated local event channel. Clients reconnect from the last acknowledged sequence. Replay is side-effect free.

**Rationale:** A long autonomous session must remain understandable after minimization, disconnection, sleep, reboot, provider restart, or control-plane restart.

**Consequences:** Back-pressure cannot stop autonomous execution. Duplicate and out-of-order events are detected and corrected through sequence replay.

---

## ADR-099: Progressive reasoning presentation

**Status:** Accepted

**Decision:** Nirman will provide Calm, Inspect, and Developer presentation levels. All levels use the same filtered event stream, but differ in detail and navigation.

**Rationale:** Beginners need a simple progress view, while advanced users need decision, operation, evidence, and replay detail.

**Consequences:** Changing presentation affects only visibility, not execution, permissions, model routing, or policy outcomes.

---

## ADR-100: Honest streamed status semantics

**Status:** Accepted

**Decision:** Streamed status must distinguish working, waiting, recovering, blocked, stale, complete, and safely failed. Repeated events or an active spinner do not count as progress.

**Rationale:** Visible streaming must improve trust rather than disguise stalls or policy blocks.

**Consequences:** The stall detector and lifecycle reducer remain authoritative for progress. The stream reports their state and cannot manufacture progress.

---

## ADR-101: Provider delta normalization without raw forwarding

**Status:** Accepted

**Decision:** Provider-native streaming deltas are normalized by ModelGateway. The UI receives only approved structured reasoning, progress, tool-status, observation, and evidence events. Partial provider output cannot trigger a mutation or tool operation.

**Rationale:** Different providers expose different streaming formats and may emit incomplete or unsafe output.

**Consequences:** Complete structured responses must pass schema, policy, scope, and transaction validation before execution.

---

## ADR-102: Branding and visual assets are first-class Android requirements

**Status:** Accepted

**Decision:** When the user requests a logo, icon, splash screen, notification icon, illustration, branded color system, or visual identity, Nirman treats those assets as mandatory product requirements and includes them in the completion contract.

**Rationale:** A generated app is incomplete when its requested product identity is missing, generic, stale, or unintegrated even if the source code builds successfully.

**Consequences:** Asset planning, generation, integration, preview verification, artifact inspection, and evidence are required parts of the autonomous Android workflow.

---

## ADR-103: Dedicated BrandAssetWorker and versioned manifests

**Status:** Accepted

**Decision:** Nirman will use a scoped `BrandAssetWorker` and versioned `BrandManifest` and `AssetManifest` records for branding and visual assets.

**Rationale:** Asset work needs explicit ownership, provenance, regeneration history, impact analysis, and validation rather than being an optional side effect of a UI worker.

**Consequences:** The worker cannot modify unrelated source, change runtime authority, grant permissions, or mark completion. Each asset is linked to a source revision and construction transaction.

**Amended under ADR-049:** the dedicated `BrandAssetWorker` role is withdrawn; ADR-049's single canonical worker registry admits no additional worker taxonomy. Branding and visual-asset work executes as a scoped asset transaction of the canonical UI Worker under the `BrandAssetPipeline` (BS §50, TA §56) with the same restrictions this decision imposed on the worker — it cannot modify unrelated source, change the technology plan, grant permissions, or mark completion. Explicit ownership, provenance, regeneration history, and validation are carried by the versioned `BrandManifest` and `AssetManifest`, the asset transaction, `AssetValidator`, `ArtifactAssetInspector`, and `BrandAssetCompletionGate`, so asset work remains mandatory and gated rather than a side effect; those records and gates are unchanged.

---

## ADR-104: Asset completion requires project, preview, and artifact proof

**Status:** Accepted

**Decision:** Asset completion requires validation in the Android project, current live preview, and built APK. Workspace presence alone is insufficient.

**Rationale:** An asset can exist on disk but be referenced incorrectly, omitted from packaging, stale in preview, or invalid at runtime.

**Consequences:** `AssetValidator`, `PreviewCoordinator`, and `ArtifactAssetInspector` are required. Missing, stale, invalid, unintegrated, or placeholder-only requested assets block final promotion.

---

## ADR-105: Provenance and reproducibility for generated assets

**Status:** Accepted

**Decision:** Nirman records asset intent, screenshot references, provider/model metadata, prompt hashes, optional seed, output content hash, visual validation, and regeneration history. A seed is not treated as proof of identical AI output.

**Rationale:** Asset provenance supports debugging, privacy review, regeneration, comparison, and trustworthy release reports.

**Consequences:** Raw prompts, sensitive user data, API keys, and private provider content remain filtered from ordinary logs and visible reasoning.

---

## ADR-106: Asset fallback must be explicit

**Status:** Accepted

**Decision:** Provider failure may use an approved alternate profile, cached content-addressed output, or local/vector fallback, but the system must record whether the fallback satisfies the user’s request.

**Rationale:** Temporary placeholders are useful for recovery but must not silently pass a branded release requirement.

**Consequences:** Placeholder-only output blocks completion when branding was requested. The user sees the fallback status through the structured reasoning stream.

---

## ADR-107: Branding changes are revisioned and impact-scoped

**Status:** Accepted

**Decision:** A branding change creates a new BrandManifest revision, regenerates affected assets, updates Android resources, refreshes preview, invalidates stale evidence, and reruns the asset gate.

**Rationale:** Branding changes should be fast and should not unnecessarily regenerate unrelated application logic or assets.

**Consequences:** Asset impact analysis and revision binding are required for preview and artifact promotion.

---

## ADR-108: Lock C#/.NET + WinUI 3 for the Windows application

**Status:** Accepted

**Decision:** Nirman uses C#/.NET with WinUI 3 and Windows App SDK for its Windows desktop application. XAML is the presentation language and WinUI 3 Fluent Design is the UI system. The desktop UI is presentation-only and communicates with the Rust/Tokio control plane through the authenticated SupervisorConnection protocol over named pipes.

**Rationale:** Nirman is a Windows-first native desktop application. WinUI 3 provides the native Windows application surface while Rust/Tokio remains responsible for deterministic autonomous execution, process supervision, policy, persistence, recovery, Android tooling, and evidence.

**Consequences:** Tauri, Electron, React, TypeScript, Vite, Tailwind, shadcn/ui, and WebView-based desktop-shell architecture are not part of Nirman’s implementation stack. They may exist only as dependencies of unrelated development tooling and must not become Nirman's host UI architecture.

---

## ADR-109: Rust and Tokio own the authoritative control plane

**Status:** Accepted

**Decision:** Rust with Tokio owns the authoritative control plane: lifecycle, scheduling, workers, leases, filesystem and process authority, policy, terminals, provider credentials, recovery, resource governance, Android execution, evidence, and artifact promotion. C#/.NET + WinUI 3 is the presentation/client layer.

**Rationale:** These responsibilities must survive UI failure and require deterministic concurrency, Windows APIs, process control, and secure local authority. WinUI 3 must remain a client and never become a second runtime authority.

**Consequences:** WinUI state is presentation-only. The C# UI and model cannot bypass Rust runtime authorities.

---

## ADR-110: SQLite is the execution ledger

**Status:** Accepted

**Decision:** SQLite is mandatory for durable execution state, including projects, sessions, tasks, workers, leases, events, approvals, checkpoints, recovery, providers, terminals, previews, devices, validation, evidence, artifacts, toolchains, decisions, and reasoning events. SQLx is preferred initially; rusqlite remains an evaluated alternative when isolated safely.

**Rationale:** Nirman needs transactional state, migrations, event sequences, crash recovery, and replay without a cloud database.

**Consequences:** Large logs, screenshots, diffs, patches, crash dumps, build output, and APK files remain in the filesystem artifact store with content-hash references.

---

## ADR-111: Separate Nirman.exe from NirmanSupervisor.exe for durable autonomy

**Status:** Accepted

**Decision:** The first vertical slice may host the Rust control-plane modules in-process with the WinUI 3 application to reduce initial process complexity. The production durable-autonomy architecture separates the reconnectable `Nirman.exe` UI from `NirmanSupervisor.exe`, which owns long-running execution and recovery. The in-process allowance ends at M7: from M7 onward the two executables are distinct processes, and an in-process build cannot claim background continuity (build spec §51.2). The allowance never covered workers: under ADR-222 every worker is a `NirmanWorker.exe` process from M5 onward, whichever process hosts the control-plane modules.

**Rationale:** Autonomous work must continue when the UI closes, crashes, or reconnects after Windows restart or sleep/resume.

**Consequences:** The supervisor requires authenticated IPC, protocol handshake, health monitoring, installation/update behavior, login startup, and SQLite recovery scanning.

---

## ADR-112: Native WinUI editor surface is the first editor

**Status:** Accepted

**Decision:** Nirman uses a native WinUI editor surface for the first editor implementation. AvalonEdit or an equivalent native editor surface may be evaluated later.

**Rationale:** The primary product is autonomous construction, preview, validation, and recovery. A native WinUI editor surface is sufficient for the first editor surface with lower integration overhead and no WebView2 dependency.

**Consequences:** Editor state is presentation-only; semantic intelligence remains in Rust and language-specific analyzers.

---

## ADR-113: Native WinUI terminal surface; Rust owns ConPTY

**Status:** Accepted

**Decision:** A native WinUI terminal surface is the terminal renderer. Rust `TerminalSupervisor` owns Windows ConPTY, shell profiles, process groups, input policy, output capture, cancellation, quotas, and recovery.

**Rationale:** A native Windows renderer must not own process authority or unrestricted shell access. The native WinUI terminal surface provides deterministic rendering with no WebView2 dependency.

**Consequences:** Terminal UI reconnects to durable terminal sessions and cannot forge command results or bypass policy.

---

## ADR-114: Nirman orchestrates externally managed Android toolchains

**Status:** Accepted

**Amended by ADR-257:** React Native, Expo, Metro, JavaScript hybrid architectures, and Windows ARM64 support described below are retired and must not be implemented.

**Decision:** Nirman resolves, validates, isolates, and supervises JDK, Gradle, AGP, Kotlin, Java, Android SDK, ADB, emulator, NDK/CMake, and selected Node/Metro/Expo tooling. It does not replace these ecosystems.

**Rationale:** Android build and emulator tooling must remain compatible with the Android ecosystem while Nirman supplies orchestration, evidence, and recovery.

**Consequences:** Toolchain manifests, locks, health checks, environment snapshots, and authorized repair are required.

---

## ADR-115: Four-stage implementation order is mandatory

**Status:** Accepted

**Decision:** Nirman implementation proceeds through Foundation, Reliable Single-Worker Autonomy, Durable Autonomy, then Swarm/Self-Development. Swarm and self-development are blocked until the earlier stage gates pass.

**Rationale:** The broad roadmap cannot be implemented safely or validated as one simultaneous effort.

**Consequences:** The development plan must track stage gates separately from feature milestones.

---

## ADR-116: The UI is a reconnectable projection

**Status:** Accepted

**Decision:** The C#/.NET WinUI 3 client maintains only presentation state. Nirman.exe rebuilds its projection from SupervisorConnection snapshots and durable events after reconnect.

**Rationale:** UI-owned execution state is lost during crashes, restarts, and long-running background work.

**Consequences:** Client state cannot mark completion, authorize operations, alter policies, or promote artifacts.

---

## ADR-117: WinUI 3 communicates with Rust through SupervisorConnection

**Status:** Accepted

**Decision:** The WinUI 3 client communicates with the Rust control plane through the typed authenticated SupervisorConnection protocol. The first implementation may use in-process interop where the supervisor boundary is not yet extracted, but only for the pre-M7 vertical slice and only behind the same typed protocol; the production architecture uses named-pipe IPC with NirmanSupervisor.exe.

**Rationale:** This preserves one authoritative runtime while allowing the desktop UI to evolve independently.

**Consequences:** No Tauri IPC, WebView IPC, or Node control-plane server is part of Nirman's architecture.

---

## ADR-118: Make AgentExecutionKernel a first-class runtime subsystem

**Status:** Accepted

**Decision:** Nirman will expose an AgentExecutionKernel between goal/task compilation and worker, skill, and tool execution.

**Rationale:** Planning, execution, observation, recovery, delegation, and validation must form one durable runtime loop rather than remain scattered across worker prompts.

**Consequences:** The kernel produces proposals and transitions, while policy, transaction, evidence, lifecycle, and artifact authorities remain non-delegable.

---

## ADR-119: Separate agent-loop state from worker-process lifecycle state

**Status:** Accepted

**Decision:** Nirman will maintain a reasoning/execution loop state machine separately from process lifecycle states. The loop includes observe, understand, plan, select, authorize, execute, observe-result, update, evaluate, continue, validate, recover, delegate, replan, and complete.

**Rationale:** A worker process may be alive while its reasoning loop is blocked, validating, recovering, or waiting for a decision.

**Consequences:** Both state machines require durable sequence numbers, impossible-transition checks, and replayable events. Under ADR-222 the two machines live in different processes: the loop state is the supervisor's ledger record and the process lifecycle state is that of a disposable `NirmanWorker.exe`, so a worker process can be terminated and relaunched without the loop losing a step.

---

## ADR-120: Use SkillRuntime for compatibility, composition, execution, and evidence

**Status:** Accepted

**Decision:** Skills will execute through SkillRuntime, which verifies discovery, trust, compatibility, inputs, context, tools, permissions, outputs, and evidence. Compatible Android skills may compose into a bounded directed acyclic workflow.

**Rationale:** A skill registry alone does not define safe execution or provenance.

**Consequences:** Loading or composing a skill never grants a permission. Every invocation creates SkillExecutionRecord.

---

## ADR-121: Use SwarmPlanner to decide parallelism

**Status:** Accepted

**Decision:** SwarmPlanner will analyze dependency, change-surface, validation, capability, workspace, device, provider, and resource constraints before selecting parallel work.

**Rationale:** Correct integration and evidence matter more than maximizing worker count.

**Consequences:** Some complex goals remain serialized when parallelism would increase conflict or validation risk.

---

## ADR-122: Represent each worker as a runtime-configured instance

**Status:** Accepted

**Decision:** Each worker instance is constructed from a role, AgentProfile, task contract, skills, tools, permissions, resources, context, workspace lease, parent, and recovery policy.

**Rationale:** Responsibility and operating behavior are separate concerns.

**Consequences:** Worker creation is bounded and cannot expand authority or scope.

---

## ADR-123: Formalize typed delegation and replacement operations

**Status:** Accepted

**Decision:** Nirman will formalize delegate, spawn, handoff, resume, cancel, replace, retry, escalate, and merge operations with typed inputs, outputs, lineage, and validation requirements.

**Rationale:** Long-running autonomy needs explicit worker replacement and recovery semantics.

**Consequences:** Unstructured worker-to-worker instructions cannot change the task graph or authority policy.

---

## ADR-124: Share typed knowledge through a controlled ledger and blackboard

**Status:** Accepted

**Decision:** Workers exchange scoped KnowledgeArtifacts through KnowledgeLedger and TaskBlackboard. Only authoritative services may commit decisions, mutate the graph, mark requirements complete, change policy, or promote artifacts.

**Rationale:** Shared mutable memory causes stale assumptions, context pollution, and conflicting writes.

**Consequences:** Every artifact has source, revision, confidence, scope, validity, and evidence.

---

## ADR-125: Use renewable WorkspaceLease records

**Status:** Accepted

**Decision:** Every isolated worktree or copy-on-write workspace requires a renewable lease with owner, parent checkpoint, heartbeat, expiration, cleanup, recovery, and stale-owner handling.

**Rationale:** Long-running swarms need protection against orphan workspaces, duplicate ownership, zombie builds, and stale writes.

**Consequences:** A stale lease cannot write until recovery verifies process and revision state.

---

## ADR-126: Model long-lived tools as ToolSessions

**Status:** Accepted

**Decision:** Terminals, ADB, emulators, debuggers, LSPs, and preview processes will be represented as reconnectable ToolSessions with ownership, scope, environment fingerprint, process group, heartbeat, input policy, and cleanup.

**Rationale:** Stateful tools outlive individual worker messages and sometimes the UI connection.

**Consequences:** Reconnect preserves scope; it never grants additional capabilities.

---

## ADR-127: Plan through a Tool Capability Graph and Environment Capability Planner

**Status:** Accepted

**Decision:** Nirman will map goals to required capabilities, skills, workers, tools, and environment prerequisites, then classify prerequisites as AVAILABLE, REPAIRABLE, USER_REQUIRED, or UNAVAILABLE before expensive work.

**Rationale:** Early capability planning prevents late discovery of impossible Android validation paths.

**Consequences:** Emulator hypervisor acceleration, signing credentials, privileged permissions, and unavailable hardware may remain user-required.

---

## ADR-128: Make ValidationPlanner and mutation/regression analysis authoritative for test selection

**Status:** Accepted

**Decision:** ValidationPlanner and MutationRegressionAnalyzer will select focused or expanded Android checks using files, symbols, call/route/dependency graphs, requirements, risk, prior failures, project type, and emulator profiles.

**Rationale:** Running the same fixed test set after every change is inefficient and can miss affected behavior.

**Consequences:** A high-risk manifest, permission, data, navigation, native-module, or build change expands validation automatically.

---

## ADR-129: Use side-effect-free trajectory replay

**Status:** Accepted

**Decision:** TrajectoryReplayEngine will replay recorded observations, proposals, tool calls, results, state changes, and evidence references against new models, prompts, skills, schemas, or runtimes without touching real projects or sending external side effects.

**Rationale:** Replay is required for model, skill, prompt, runtime, and self-improvement regression testing.

**Consequences:** Replay results are clearly separate from production execution evidence.

---

## ADR-130: Provide Simulation/Dry-Run Mode

**Status:** Accepted

**Decision:** SimulationExecutor will predict workers, skills, files, commands, permissions, devices, tests, resources, and risks without mutation or execution.

**Rationale:** Users and engineers need to inspect a proposed plan and test runtime behavior safely.

**Consequences:** Predicted, simulated, observed, and verified statuses must never be conflated.

---

## ADR-131: Detect deadlocks and apply agent-level backpressure

**Status:** Accepted

**Decision:** DeadlockDetector will analyze task, worker, resource, approval, lease, and ToolSession cycles. BackpressureController will reserve scarce Android and provider resources and expose queue, priority, fairness, and waiting state.

**Rationale:** Autonomous swarms can stall without repeating the same failed action.

**Consequences:** The scheduler may reduce concurrency or reorder work rather than launch additional workers.

---

## ADR-132: Propagate cancellation through the complete execution tree

**Status:** Accepted

**Decision:** Cancellation will propagate from goal to tasks, workers, skills, ToolSessions, child processes, PTY, emulator actions, and pending provider requests with graceful, forced, cleanup, checkpoint, and rollback semantics.

**Rationale:** Partial cancellation leaves resource leaks, stale leases, and misleading task state.

**Consequences:** Every descendant must acknowledge cancellation or be forcibly terminated under policy.

---

## ADR-133: Support independent worker and skill pause/resume

**Status:** Accepted

**Decision:** Nirman will pause and resume individual workers and skills while preserving context, leases, ToolSessions, checkpoints, and unresolved questions.

**Rationale:** Long-running goals may contain independent work that should continue while one branch is paused.

**Consequences:** Paused branches remain visible and cannot silently expire without recovery handling.

---

## ADR-134: Represent ambiguity as structured Human Decision Nodes

**Status:** Accepted

**Decision:** Multiple valid Android architectures or recovery paths will be represented as DecisionNodes containing question, options, evidence, trade-offs, recommendation, impact, and resume conditions.

**Rationale:** A decision node is richer and more durable than an unstructured approval request.

**Consequences:** The task can resume from the selected option without reconstructing context from chat history.

---

## ADR-135: Track uncertainty and contradiction as evidence-bound state

**Status:** Accepted

**Decision:** Nirman will track KNOWN, PROBABLE, ASSUMED, UNKNOWN, CONTRADICTED, VERIFIED, and BLOCKED facts with source, confidence, scope, expiry, evidence, and next action.

**Rationale:** Long tasks accumulate stale assumptions and conflicting requirements.

**Consequences:** Contradictions create controlled decision revisions instead of silent last-write-wins behavior.

---

## ADR-136: Recompile plans when evidence invalidates them

**Status:** Accepted

**Decision:** PlanCompiler and Replanner will create revisions recording planRevision, supersedesPlan, reason, trigger evidence, affected nodes, and recovery or migration action.

**Rationale:** A long-horizon plan must adapt to environment, requirements, toolchain, worker, and validation changes.

**Consequences:** Completed side effects remain immutable and the new plan starts from verified state.

---

## ADR-137: Tier execution history

**Status:** Accepted

**Decision:** ExecutionHistoryManager will maintain hot, warm, cold, and archived history tiers with evidence-preserving compaction and retrieval.

**Rationale:** Multi-hour Android tasks can produce more events and artifacts than active memory can retain.

**Consequences:** Garbage collection cannot delete required evidence, active checkpoint parents, unresolved failure evidence, or artifact provenance.

---

## ADR-138: Score workers using validated outcomes

**Status:** Accepted

**Decision:** AgentQualityScorer will evaluate correctness, evidence quality, regression rate, repair success, unnecessary actions, tool/context efficiency, error rate, handoff quality, and recovery quality.

**Rationale:** Model and worker routing should learn from validated results rather than configuration alone.

**Consequences:** Scores are advisory routing signals and cannot override policy or evidence authorities.

---

## ADR-139: Require end-to-end autonomous-runtime certification

**Status:** Accepted

**Decision:** Expanded swarm and self-development runtime capabilities may be promoted only after a long-running Android fixture passes dynamic allocation, skill composition, tool sessions, failure recovery, replanning, emulator validation, APK packaging, traceability, replay, dry-run, cancellation, deadlock, and history-compaction tests.

**Rationale:** Capability claims require executable evidence, not module counts or architectural intent.

**Consequences:** The single-worker and durable-supervisor gates remain mandatory prerequisites for expanded autonomy.

---

## ADR-140: Classify every memory write and require source evidence

**Locks:** `CONTRACT.RUNTIME.MEMORY`

**Status:** Accepted

**Decision:** Memory records will be typed as DECISION, CONSTRAINT, FACT, FAILURE, or ARTIFACT, and MemoryWriter will reject any record whose `sourceEventIds` is empty.

**Rationale:** Untyped memory accumulates model speculation as if it were established fact. Requiring a source event makes it structurally impossible for a model claim to become memory.

**Consequences:** Memory volume is lower and provenance is queryable. Every memory-producing path must first emit a validated event.

---

## ADR-141: Never evict constraints or locked decisions for token budget

**Locks:** `CONTRACT.RUNTIME.CONTEXT`

**Status:** Accepted

**Decision:** ContextAssembler will reserve token budget for active constraints and locked decisions before selecting file content, and will reduce file content rather than constraint content when the budget is exceeded.

**Rationale:** Long-horizon failures are dominated by the agent forgetting a rule it was given earlier. File content is recoverable by re-reading; a forgotten constraint produces silent contract violation.

**Consequences:** Very large constraint sets reduce available file context, which forces retrieval mode earlier and makes constraint growth visible as a planning cost.

**Amended by ADR-218:** "token budget" in this decision means the provider's context capacity — a technical representation constraint fitted by `ContextCapacityPlanner` (TA §59) — never an AI-usage budget, spend ceiling, or execution control; no such budget exists. What survives unchanged is the priority rule: active constraints and locked decisions are placed before file content, and file content is reduced first when the provider's context capacity is exceeded. Under ADR-219 the constraints are re-projected from durable state into the DENSE placement block after every compaction and verified by a recall probe.

---

## ADR-142: Workers coordinate but hold no authority over each other

**Locks:** `CONTRACT.RUNTIME.RESERVATION`

**Status:** Accepted

**Decision:** Workers may publish reservations, exchange knowledge artifacts, and request handoffs, but may never grant permissions, approve evidence, mark work complete, or override an authority decision.

**Rationale:** Peer-granted authority allows a single incorrect worker to launder its own claims through another worker and defeat the evidence model.

**Consequences:** All arbitration is centralized in the deterministic runtime, which becomes a throughput bottleneck by design.

---

## ADR-143: Reserve semantic surfaces and invalidate stale contracts

**Locks:** `CONTRACT.RUNTIME.RESERVATION`

**Status:** Accepted

**Decision:** Workers will reserve symbols, routes, schema tables, resources, permissions, and build configuration before mutating them, and any change to a surface will invalidate every `read_stable` reservation on it, marking dependent work unvalidated.

**Rationale:** File-level leases permit semantically incompatible parallel changes — one worker renaming a field while another writes code against the old name. Both workers succeed locally and the merged build fails.

**Consequences:** Parallel work is more constrained and some proposals are rejected at the commit barrier and must be revalidated, which is preferred over merging a broken result.

---

## ADR-144: Treat user edits as authoritative and never overwrite them

**Locks:** `CONTRACT.RUNTIME.RECONCILIATION`

**Status:** Accepted

**Decision:** File changes will be classified by origin as RUNTIME, USER, EXTERNAL, or GENERATED using mutation fingerprints rather than timestamps. USER and EXTERNAL changes to reserved surfaces pause mutation, invalidate affected evidence, and adopt the user content as the new baseline.

**Rationale:** Silently reverting a user's edit is the most destructive failure an autonomous editor can commit, and validation predating a user edit is not evidence about the current code.

**Consequences:** Concurrent editing costs revalidation cycles, and the runtime must maintain content fingerprints for every mutation it performs.

---

## ADR-145: Apply runtime directives at decision boundaries with bounded authority

**Locks:** `CONTRACT.RUNTIME.DIRECTIVE`

**Status:** Accepted

**Decision:** User directives will be admitted mid-run, queued, and applied only at kernel decision points. A directive may constrain, reprioritize, forbid, require, refocus, or halt a surface, but may never raise a permission ceiling, bypass an evidence requirement, disable a policy gate, or mark a requirement complete.

**Rationale:** Restarting a multi-hour Android build to correct one instruction is unacceptable, but allowing arbitrary mid-run instructions to alter authority would make the evidence model advisory.

**Consequences:** Directives take effect with bounded latency rather than immediately, and the runtime must classify every in-flight step as unchanged, invalidated, or abandoned.

---

## ADR-146: Require deterministic stateful scenarios with declared seed provenance

**Locks:** `CONTRACT.RUNTIME.E2E`

**Status:** Accepted

**Decision:** Functional requirements will be verified by deterministic end-to-end scenarios covering cold start, authenticated flow, data persistence across process death, navigation depth, configuration change, permission grant and deny, offline behavior, and system-initiated death. Seed data will be established through the application's own data layer with recorded provenance, and non-deterministic scenarios will be excluded from completion evidence.

**Rationale:** Launching an app and screenshotting the first screen proves almost nothing about a stateful Android application. Flaky scenarios treated as passing are worse than absent scenarios because they manufacture false confidence.

**Consequences:** Verification is substantially more expensive, and stabilizing flaky scenarios becomes prerequisite work rather than optional cleanup.

---

## ADR-147: Localize regressions before repairing and confine repair to the cause

**Locks:** `CONTRACT.RUNTIME.LOCALIZATION`

**Status:** Accepted

**Decision:** When previously passing validation fails, the runtime will localize the cause using the impact graph, then failure-signature correlation, then checkpoint bisection, and will confine repair mutations to the identified cause surface. An unlocalized regression escalates instead of triggering broad regeneration.

**Rationale:** Broad regeneration in response to a regression destroys validated work, hides the actual defect, and can convert one failure into many.

**Consequences:** Localization consumes time before repair begins, and checkpoint retention becomes a functional requirement rather than a convenience.

---

## ADR-148: Verify inside the loop and reject vacuous assertions

**Locks:** `CONTRACT.RUNTIME.VERIFICATION`

**Status:** Accepted

**Decision:** Compiler diagnostics, lint, and incremental compilation will run after each structured mutation before dependent work proceeds. Behavioral requirements will have assertions authored before implementation, with later-authored assertions marked `post_hoc`. Critical-logic assertion sets must be proven to fail against an injected fault or be rejected as vacuous.

**Rationale:** Terminal-only validation lets errors accumulate until the cause is unrecoverable, and assertions written after a passing implementation tend to encode whatever the implementation already does.

**Consequences:** Per-mutation cost rises and generation is slower, in exchange for defects surfacing at the mutation that caused them.

---

## ADR-149: Verify the generated application and its supply chain, not only the host

**Locks:** `CONTRACT.RUNTIME.SUPPLY_CHAIN`

**Status:** Accepted

**Decision:** Before packaging, the runtime will scan generated application code and the merged manifest for insecure patterns, resolve every dependency to an exact version with an integrity hash, flag names resembling known packages, and produce a complete SBOM binding artifact checksum to revision and toolchain. Findings must be blocking or accepted with a recorded reason.

**Rationale:** Host sandboxing protects the developer machine but says nothing about whether the produced Android application is secure or whether its dependencies are trustworthy.

**Consequences:** Packaging gains a blocking gate, and artifacts without complete provenance cannot be promoted.

---

## ADR-150: Report multi-device coverage explicitly and treat divergence as a defect

**Locks:** `CONTRACT.RUNTIME.DEVICE_MATRIX`

**Status:** Accepted

**Decision:** Scenarios will be distributed across a declared emulator profile matrix. A run requires the primary device; unavailable secondary devices produce declared coverage gaps rather than implicit passes. A scenario that passes on one device and fails on another is classified as a defect unless cited evidence shows the failure originates in the device or vendor.

**Rationale:** Verification on a single emulator overstates confidence, and attributing emulator-profile-specific failures to "device noise" is the standard way real Android defects are dismissed.

**Consequences:** Coverage reporting becomes more complex and often reports partial coverage, which is the honest result. Emulator capacity becomes a planning constraint.

---

## ADR-151: Disable external network triggers by default and cap their authority

**Locks:** `CONTRACT.RUNTIME.TRIGGER`

**Status:** Accepted

**Decision:** Externally originated work requests will pass through an authenticated gateway with a per-trigger permission ceiling, rate limit, and audit record. Webhook-sourced triggers are disabled at registration and open no listening network surface until explicitly enabled. A trigger may create tasks but never grant permissions, approve decisions, or promote artifacts.

**Rationale:** An unauthenticated path that starts autonomous code generation is a remote execution surface. Default-off with an explicit enablement decision is the only defensible posture.

**Consequences:** Automated integration requires deliberate configuration, and every firing carries audit overhead.

---

## ADR-152: Provide operator-grade runtime inspection without exposing private reasoning

**Locks:** `CONTRACT.RUNTIME.DEBUGGER`

**Status:** Accepted

**Decision:** A read-only debugger will expose kernel state, active plan, constraints, context package manifests, tool calls and results, held reservations and leases, evidence slices, recovery position, and resource reservations, for both live and completed sessions. It will have no access path to private model reasoning tokens and no mutation capability except pause and resume at decision boundaries.

**Rationale:** An autonomous runtime that cannot be inspected cannot be trusted or debugged, but exposing raw reasoning would violate the established privacy boundary and encourage users to treat speculation as fact.

**Consequences:** The event ledger must be complete enough to reconstruct runtime state, which raises persistence requirements.

---

## ADR-153: Estimate from measured history and label unprofiled operations honestly

**Locks:** `CONTRACT.RUNTIME.PROFILING`

**Status:** Accepted · **Amended by:** ADR-236

**Decision:** The supervisor will measure duration, peak memory, CPU, and disk delta for each Gradle build, emulator boot, instrumentation run, packaging step, analysis pass, and provider call, keyed by project and host fingerprint. Plan cost will be estimated from these profiles, and operation classes below a minimum sample count will report `unprofiled` rather than a fabricated estimate.

**Rationale:** Capacity decisions made from guesses cause thrashing on constrained hosts, and a fabricated estimate is worse than an admitted absence of data.

**Consequences:** Early runs on a new project or host operate with sparse data and must declare lower confidence.

**Clarified under ADR-218:** the estimate produced from these profiles is the physical `ResourceExecutionProfile` (TA §69.3) — expected CPU, memory, disk, emulator slots, concurrency, build pressure, and observed duration with confidence and sample counts. It carries no token, request, price, or monetary field, and "cost" in this decision means physical execution demand, never AI usage.

---

## ADR-154: Pin skill versions for the duration of an active session

**Locks:** `CONTRACT.RUNTIME.SKILL`

**Status:** Accepted

**Decision:** When a session binds a skill, that skill's version is pinned for the session's duration. A skill update installed mid-session applies only to sessions started afterward, and a pinned version remains resolvable until every session holding it completes.

**Rationale:** Changing a skill's instructions underneath a running long-horizon task makes the run irreproducible and can invalidate earlier work in ways the replay engine cannot explain.

**Consequences:** Skill versions must be retained while referenced, and urgent skill fixes do not reach in-flight sessions.

---

## ADR-155: Isolate project memory and anonymize cross-project learning

**Locks:** `CONTRACT.RUNTIME.MEMORY`

**Status:** Accepted

**Decision:** Project memory will be queryable only within its own project scope, enforced by mandatory project scoping at query level. Runtime-improvement memory may span projects only in anonymized form stored in a separate table with no path, identifier, or source-content columns.

**Rationale:** Leaking one project's architecture, conventions, or code into another is both a correctness failure and a confidentiality failure, and cross-project learning is only safe when it cannot carry identifiable content.

**Consequences:** Useful concrete patterns cannot transfer between projects, and learning transfer is limited to abstract failure and compatibility signals.

---

## ADR-156: Permit speculative candidate branches only under declared conditions

**Locks:** `CONTRACT.RUNTIME.SPECULATION`

**Status:** Accepted

**Decision:** The runtime may pursue multiple candidate approaches only when the task has a declared uncertainty, host capacity permits the additional cost, and candidates are comparable under an identical validation plan. Each candidate runs in an isolated workspace with its own revision lineage. Selection is decided by validation evidence; ties or universal failure escalate rather than selecting arbitrarily. Losing candidates contribute failure signatures but never code.

**Rationale:** Trying several approaches raises quality on genuinely uncertain work, but unconditional speculation multiplies cost and creates ambiguous evidence about which candidate a result came from.

**Consequences:** Speculation is rare and explicitly justified, and workspace isolation infrastructure is required before it can be enabled.

---

## ADR-157: Verify runtime invariants from the event ledger as a release gate

**Locks:** `CONTRACT.RUNTIME.INVARIANTS`

**Status:** Accepted

**Decision:** The ten runtime invariants — authority, evidence, provenance, reservation, freshness, constraint, isolation, honesty, recoverability, and ceiling — will be verified by replaying a completed session's event ledger and reporting each violation with its violating event. A release whose certification fixture produces any invariant violation must not be promoted.

**Rationale:** Invariants asserted only in documentation are unenforced. Verifying them mechanically from the ledger converts architectural intent into a testable release gate and prevents capability claims from outrunning behavior.

**Consequences:** The event ledger must record enough detail to prove each invariant, and certification requires a long-running Android fixture rather than unit tests alone.

---

## ADR-158: Canonical AndroidConstructionContract

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`

**Status:** Accepted

**Decision:** Nirman will create one versioned AndroidConstructionContract for every autonomous session. It is the canonical handoff between user intent, screenshots, requirements, technology selection, workers, preview, validation, and APK production.

**Rationale:** A single validated contract prevents workers from inventing inconsistent requirements, allows replay and migration, separates user facts from model inferences, and provides a stable target for evidence-backed completion.

**Consequences:** The contract schema must be versioned, migrated, validated, and stored with the session. Technology selection remains autonomous and is recorded rather than exposed as a user-facing framework choice.

---

## ADR-159: Pure reducer as lifecycle authority

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`

**Status:** Accepted

**Decision:** Durable Nirman session state is reconstructed by a pure reducer over validated runtime events. Side effects are executed by supervised command handlers.

**Rationale:** Pure state transitions enable deterministic replay, crash recovery, impossible-transition detection, and testable lifecycle behavior.

**Consequences:** UI code and model workers cannot mutate lifecycle state directly. Every state change requires a validated event and an authoritative reducer transition.

---

## ADR-160: ConstructionTransaction as the atomic autonomous unit

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`

**Status:** Accepted

**Decision:** Mutations, dependency changes, toolchain repairs, preview promotion, signing, and artifact promotion use ConstructionTransaction with a checkpoint, base revision, policy decision, validation evidence, and commit/rollback result.

**Rationale:** Model output is only a proposal. Transactionality prevents partial changes, stale writes, and evidence-free promotion.

**Consequences:** The transaction manager and evidence authority are mandatory runtime components. Every committed revision can be traced to its transaction.

---

## ADR-161: Parallel proposals with serialized commit barriers

**Locks:** `CONTRACT.RUNTIME.WORKSPACE`

**Status:** Accepted

**Decision:** Read-only analysis, planning, indexing, diagnosis, visual QA, performance analysis, and independent tests may run in parallel. Conflicting writes, reconciliation, preview promotion, signing, and artifact promotion are serialized per project revision.

**Rationale:** This preserves swarm productivity without allowing nondeterministic concurrent mutation.

**Consequences:** Workers declare base revisions, touched paths, semantic symbols, dependencies, and expected outputs. Reconciliation is required for overlap or stale proposals.

---

## ADR-162: Renewable session leases plus single-use operation capabilities

**Locks:** `CONTRACT.RUNTIME.WORKSPACE`

**Status:** Accepted

**Decision:** Long-running sessions use renewable progress-aware leases. Sensitive operations use single-use capabilities bound to session, worker, operation, scope fingerprint, base revision, and policy context.

**Rationale:** A fixed short token cannot safely represent a long Android build, while unlimited authority is unsafe. The three-level model, as amended by ADR-227, supports autonomy with bounded authority.

**Consequences:** Expired leases revoke workers and block new work. Capabilities are consumed before external side effects and are never persisted in plaintext.

---

## ADR-163: Android toolchain manifest and project lock

**Locks:** `CONTRACT.RUNTIME.SUPPLY_CHAIN`

**Status:** Accepted  
**Amended by ADR-257:** the "selected JavaScript/native tooling" of this decision is withdrawn. ADR-257 locks the generated application architecture to native Android — Kotlin, Java, Android Views, Jetpack Compose, NDK/CMake native modules, Android Gradle plugins, and Android platform APIs — and retires the React Native, Expo, and Metro branches that JavaScript tooling provisioned, which its rationale identifies as the source of the doubled toolchain surface area of Node, package managers, and the Metro bundler. The manifest therefore locks JDK, Gradle, AGP, Kotlin, Compose, Android SDK, build tools, platform tools, NDK, CMake, ADB, and emulator only; Node and package-manager selection are not manifest entries.
**Decision:** JDK, Gradle, AGP, Kotlin, Compose, Android SDK, build tools, platform tools, NDK, CMake, ADB, emulator, and selected JavaScript/native tooling are resolved through an authoritative manifest and project lock.

**Rationale:** Host-installed tools and configuration create nondeterministic builds and difficult recovery.

**Consequences:** Tool versions, hashes, paths, licenses, compatibility, and environment variables must be validated before build or preview. Authorized repair may update the lock only at a checkpoint boundary.

---

## ADR-164: Language-neutral AndroidCodeIntelligence

**Locks:** `CONTRACT.RUNTIME.SCOPE`

**Status:** Accepted

**Amended under ADR-147 and ADR-180:** this record originally declared `CONTRACT.RUNTIME.LOCALIZATION` as its lock. That contract is regression localization (build spec §62, ADR-147) and has no relationship to language adapters; the lock was a homonym error. The language-adapter decision governs the Android code-intelligence layer of build spec §43, which is part of the Android generation scope that `CONTRACT.RUNTIME.SCOPE` (build spec §5, ADR-180) owns. The decision, rationale, and consequences below are unchanged.

**Decision:** Nirman will use language adapters for Kotlin, Java, XML, manifests, Gradle, TypeScript/JavaScript, C/C++ native modules, configuration formats, SQL, and lockfiles.

**Rationale:** Android projects span multiple languages and technology plans; a single Windows-specific parser cannot be the universal architecture.

**Consequences:** Full semantic analysis is required before high-impact mutation. The graph tracks symbols, resources, permissions, navigation, dependencies, tests, devices, and affected artifacts.

---

## ADR-165: Structured mutation broker with validated whole-file fallback

**Locks:** `CONTRACT.RUNTIME.VERIFICATION`

**Status:** Accepted

**Decision:** Models never write directly to project files. Parser-aware or schema-aware mutations are preferred. Whole-file generation is allowed only in an isolated transaction followed by syntax, graph, build, test, and integrity validation.

**Rationale:** This balances mutation safety with the heterogeneous file formats required by all Android technology choices.

**Consequences:** Blind replacements and out-of-scope writes are rejected. The broker owns path, revision, file ownership, mutation budget, dependency, and evidence checks.

---

## ADR-166: Authenticated supervised provider bridge

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`

**Status:** Accepted

**Decision:** The provider bridge is loopback-only, session-authenticated, protocol-versioned, capability-checked, health-supervised, and restartable. It may be implemented inside the Rust backend or as a separately supervised local process.

**Rationale:** The reference local-service pattern is useful, but adding an unnecessary runtime increases packaging and failure surface.

**Consequences:** Provider requests are normalized across supported protocols, logged without secrets, and bound to sessions, workers, privacy classifications, and tool policies.

---

## ADR-167: Drive execution from a recorded reasoning cycle with cited selection basis

**Locks:** `CONTRACT.RUNTIME.REASONING`

**Status:** Accepted

**Decision:** Autonomous work will be driven by an explicit reasoning cycle — observe, understand, hypothesize, strategize, select, authorize, execute, observe, reflect, update, decide — and each selection will emit a structured ReasoningArtifact whose selectionBasis cites evidence, constraints, failure signatures, or policy. An artifact with an empty selectionBasis is rejected at write.

**Rationale:** Without a recorded basis, strategy selection is unauditable and the runtime cannot distinguish a decision grounded in evidence from a plausible-sounding guess. Requiring a citation makes ungrounded selection structurally impossible rather than merely discouraged.

**Consequences:** Every cycle carries a persistence cost, and reasoning that cannot cite anything cannot proceed — which is the intended constraint, not a limitation.

---

## ADR-168: Persist structured reasoning artifacts and never verbatim private reasoning

**Locks:** `CONTRACT.RUNTIME.REASONING`

**Status:** Accepted

**Decision:** Private model reasoning will remain transient and will never be persisted, exposed, replayed, or cited as evidence or authority. The runtime will instead retain structured artifacts: objectives, assumptions, alternatives considered, selected strategy, cited basis, confidence, uncertainties, expected effect, hypotheses, and reflections.

**Rationale:** The engineering value of reasoning memory is knowing why a strategy was chosen and what was ruled out. That value is captured by structured records. Retaining raw hidden reasoning would make speculation durable, invite users to read it as fact, and violate the established §49 boundary.

**Consequences:** Reasoning is auditable without a reasoning transcript existing anywhere in the system. Debugging relies on structured records rather than reading the model's stream of thought.

---

## ADR-169: Make every autonomous capability agent-invocable and discoverable at runtime

**Locks:** `CONTRACT.RUNTIME.REASONING`

**Status:** Accepted

**Decision:** Every autonomous capability — skills, tools, workers, swarms, sessions, analysis, packaging — will be invocable by the agent through a capability layer with runtime discovery. The user interface may request goals, issue directives, and observe, but will not own or trigger capabilities. Discovery returns descriptors and grants nothing; permissions are evaluated at invocation.

**Rationale:** If the interface owns capability triggering, the agent is a text generator wired to buttons and every new capability requires agent changes. Runtime discovery makes the system extensible: a newly registered skill becomes usable without modifying the reasoning engine.

**Consequences:** The capability registry becomes a required runtime component, and every capability must declare schemas, permissions, validation, evidence kinds, and rollback behavior to be discoverable.

---

## ADR-170: Bound recursive delegation by capability and resource ceilings

**Locks:** `CONTRACT.RUNTIME.REASONING`

**Status:** Accepted

**Decision:** An agent may instantiate child agents, subject to two invariants enforced at grant time: a child capability ceiling is a subset of its parent's ceiling, and child resource requirements never exceed the parent's currently admissible resource capacity after outstanding sibling reservations. Depth, fan-out, execution timeout (a liveness bound), and workspace scope are also bounded, and revoking a parent grant cascades to every descendant.

**Rationale:** Recursive delegation is how a swarm scales, and it is also how authority leaks and how a host is exhausted. Expressing the bounds as set containment and arithmetic inequality makes them mechanically checkable rather than matters of judgment.

**Consequences:** Delegation requests are denied rather than degraded when a ceiling is exceeded, and the admissible parent capacity must be recomputed at each issue because sibling reservations and host pressure change it.

**Amended by ADR-218:** the former child resource-budget wording is replaced by physical `resourceRequirements` evaluated against the parent's currently admissible resource capacity by `ResourceIntegrityAuthority` (BS §72); `executionTimeout` is a liveness bound for a hung child, not an AI-usage or goal-duration budget. The two grant-time invariants — capability-ceiling containment and admissible-capacity inequality — survive unchanged.

---

## ADR-171: Let the agent select execution mode within policy bounds

**Locks:** `CONTRACT.RUNTIME.REASONING`

**Status:** Accepted

**Decision:** The agent will select the execution mode for a goal from INTERACTIVE, BACKGROUND, LONG_HORIZON, DEEP_EXECUTION, SWARM, UNATTENDED, RECOVERY, or VERIFICATION. Mode selection is a proposal that never raises a permission ceiling, never suppresses an evidence requirement, and never converts a decision node into an assumption. In UNATTENDED mode a required decision yields WAITING or ESCALATED rather than a guess.

**Rationale:** The runtime knows better than a user toggle whether a goal needs many validated iterations or a single interactive change. But a mode that could widen authority would turn a convenience into a privilege-escalation path.

**Consequences:** A mode request exceeding policy is downgraded to the highest permitted mode and recorded, so the user can see that the runtime wanted more latitude than policy allowed.

**Amended by ADR-226:** the eight values are *execution strategies* the kernel selects inside the one Autonomous-build mode, not user-visible modes, and `UNATTENDED` no longer produces `WAITING` for a required decision: the runtime records the decision and continues every requirement that does not depend on it (build spec §66.10, §69.11).

---

## ADR-172: Treat deliberation computation as a first-class runtime resource

**Locks:** `CONTRACT.RUNTIME.DELIBERATION`

**Status:** Accepted

**Decision:** Reasoning effort will be budgeted separately from host and provider resources through a DeliberationBudget carrying ceilings on reasoning time, passes, model requests, reasoning tokens, observation-free passes, evidence-acquisition passes, hypotheses, strategy candidates, specialist consultations, and candidate branches. The agent may request an effort level; only the deterministic runtime grants one, and a request above policy or capacity is downgraded to the highest permitted level and recorded.

**Rationale:** A task can have CPU, provider, and wall-clock capacity available and still need to stop deliberating, and can have tight capacity and still need to deliberate further on a high-risk change. Conflating the two makes the decision unexpressible. Letting the model grant its own effort would make unbounded thinking self-authorising.

**Consequences:** Every deliberation carries budget accounting, and a downgrade is visible to the user rather than silent — which is how they learn the runtime wanted more latitude than policy allowed.

**Amended by ADR-218:** the DeliberationBudget ceilings named above no longer exist. The surviving decision is that the agent requests effort and only the deterministic runtime grants it; the grant is selected from task requirements, uncertainty, risk, provider capability, policy, and available execution capacity, and reasoning usage is telemetry.

---

## ADR-173: Escalate reasoning effort through declared levels on recorded conditions

**Locks:** `CONTRACT.RUNTIME.DELIBERATION`

**Status:** Accepted

**Decision:** Effort will move through NORMAL, EXTENDED, DEEP, and EXHAUSTIVE. Escalation requires a recorded condition — persistent uncertainty, competing hypotheses, high risk, or an unresolved architectural or destructive change — and de-escalation is permitted when uncertainty resolves. DEEP and above require hypothesis competition and adversarial critique. Effort level never alters permissions, evidence requirements, or authority.

**Rationale:** Fixed effort is wrong in both directions: it wastes computation on routine changes and under-thinks the changes that damage a project. Requiring a recorded condition prevents escalation by preference.

**Consequences:** The runtime must classify task risk before selecting effort, and EXHAUSTIVE work must terminate in branching or escalation rather than an unbounded search.

---

## ADR-174: Require deliberation passes to produce evidence, not only reasoning

**Locks:** `CONTRACT.RUNTIME.DELIBERATION`

**Status:** Accepted

**Decision:** Deliberation will interleave reasoning with read-only observation — code and symbol reads, impact-graph queries, log reads, non-mutating diagnostics. Consecutive passes acquiring no new observation count against a maxToollessPasses ceiling, and reaching it forces evidence acquisition or termination. *(Amended by ADR-218: the ceiling is removed; an observation-free pass raises an EvidenceAcquisitionTrigger that forces evidence acquisition or an approach change, never termination.)* Deliberation must not mutate project source; an observation that would mutate requires the ordinary authorization path.

**Rationale:** Repeated reasoning over an unchanged observation set is the dominant failure mode of extended thinking: it produces increasingly confident conclusions from the same evidence. Forcing observation is what converts thinking time into information.

**Consequences:** Deliberation consumes tool and I/O capacity, not just model capacity, and the planner must estimate observation cost before choosing.

---

## ADR-175: Compete hypotheses and critique strategies adversarially at DEEP effort

**Locks:** `CONTRACT.RUNTIME.DELIBERATION`

**Status:** Accepted

**Decision:** At DEEP and above the runtime will enumerate candidate hypotheses, define a discriminating test per candidate, rank by decisiveness over cost, execute the most decisive affordable test, and attempt refutation rather than confirmation. A selected strategy must then pass an adversarial critique that searches for a counterexample and emits either a rejection finding or evidence requests. The critic has no mutation capability, no evidence-approval capability, and no completion authority.

**Rationale:** A defect with four plausible causes is not solved by acting on the most available one. Refutation is what distinguishes diagnosis from guessing, and a critique that cannot reject anything is decoration.

**Consequences:** Hard problems take longer before the first mutation and are far more likely to be repaired at the cause, aligning with the cause-scoped repair rule of the localization contract.

---

## ADR-176: Preserve deliberation state across provider requests and context compaction

**Locks:** `CONTRACT.RUNTIME.DELIBERATION`

**Status:** Accepted

**Decision:** A DeliberationSession spans multiple model requests, tool observations, and context reconstructions, and will survive compaction, provider failover, and runtime restart. Continuation state — deliberation revision, objective, active hypotheses, evidence acquired, rejected strategies with reasons, granted effort level, effort grant, pending evidence-acquisition trigger, provider continuation state — is checkpointed at every pass boundary and treated as constraint-class content ineligible for eviction during compaction.

**Rationale:** A provider request is not the unit of intelligence. If compaction discards active hypotheses or rejected strategies, the agent re-derives conclusions it already refuted and can loop indefinitely on a solved question.

**Consequences:** Compaction has less room for file content, and a compaction that drops session state is detectable by revision comparison and reported as a defect rather than tolerated.

**Amended by ADR-218:** the continuation state no longer carries a remaining budget; it carries the granted effort level and effort grant, and reasoning usage is telemetry. Session survival across compaction, failover, and restart is unchanged, and under ADR-219 the session state is re-projected from durable state after compaction rather than carried by the compaction output.

---

## ADR-177: Terminate deliberation on diminishing returns rather than reasoning further

**Locks:** `CONTRACT.RUNTIME.DELIBERATION`

**Status:** Accepted

**Decision:** Each pass will record uncertainty change, evidence added, hypotheses eliminated, and strategy stability. When movement falls below a diminishing-return threshold across consecutive passes the deliberation is classified NO_PROGRESS, and the runtime must acquire evidence, escalate the model, branch candidates, delegate, or escalate to a human decision. A further plain reasoning pass is refused.

**Rationale:** Without a stall detector, "think longer" degenerates into thinking without converging. Flat uncertainty across passes means the current approach has extracted what it can, and the correct response is a different approach rather than more of the same.

**Consequences:** Every pass must be measurable, and NO_PROGRESS must never be reported as sufficiency or permit the leading strategy to execute as though validated. *(Amended by ADR-218: the BUDGET_EXHAUSTED outcome is removed; deliberation has no usage-based termination.)*

---

## ADR-178: Escalate the model without escalating authority

**Locks:** `CONTRACT.RUNTIME.DELIBERATION`

**Status:** Accepted

**Decision:** Deliberation may route to a stronger or specialist model based on problem complexity, required effort, context capacity, tool and vision capability, coding capability, historical failure rate for the surface, provider health, latency, cost, and privacy policy. The escalated model inherits the identical permission ceiling, evidence requirements, and authority path as the model it replaces.

**Rationale:** Harder problems warrant more capable models, but a routing decision that also widened permissions would turn model selection into a privilege-escalation path.

**Consequences:** Routing considers more inputs than task type, and an unavailable escalation target is recorded as a capability gap rather than silently substituted.

---

## ADR-179: Require skills to declare their reasoning and evidence requirements

**Locks:** `CONTRACT.RUNTIME.DELIBERATION`

**Status:** Accepted

**Decision:** A skill will declare a deliberation profile: minimum effort level, required evidence kinds, whether critique is mandatory, preferred model capabilities, maximum deliberation cost, allowed delegation, and failure strategies. The runtime honours the declared minimum and refuses to execute a skill whose required evidence kinds are unavailable in the current environment rather than proceeding with less.

**Rationale:** Effort should be a property of the work rather than a guess made per invocation. A data-layer migration inherently needs schema analysis, compatibility analysis, data-loss analysis, a rollback plan, and a test strategy; encoding that in the skill makes it unforgettable.

**Consequences:** Skill authors must characterise their reasoning needs, and a skill can be blocked by environment limitations before it produces a partial migration.

---

## ADR-180: Enforce the Android-only generated target as a machine-checked invariant

**Locks:** `CONTRACT.RUNTIME.SCOPE`

**Status:** Accepted

**Amended by ADR-257:** React Native, Expo, Metro, JavaScript hybrid architectures, and Windows ARM64 support described below are retired and must not be implemented.

**Decision:** `Project.targetPlatforms` must equal exactly `["android"]` at every revision, enforced at project construction rather than stated as intent. The runtime rejects a project whose target list is empty, contains any other value, or pairs `android` with a second platform. Framework choices that run on Android — Kotlin, Java, Jetpack Compose, Android Views, React Native, Expo, native modules — are implementation styles selected by the technology resolver, not additional targets. No resolver path, worker role, or capability may produce a non-Android deployable.

**Rationale:** A generic platform field with a documented intention drifts. Nirman's scope boundary is its most load-bearing product decision, and a configuration value able to widen it silently would let a web or server target enter through the data model without any decision being recorded.

**Consequences:** The data model keeps generic field shapes for stability while the invariant constrains their values. A future multi-target product would require a new versioned scope contract and a superseding ADR, not a configuration change.

---

## ADR-181: Enforce intent-driven Android synthesis without user-facing templates

**Locks:** `CONTRACT.RUNTIME.SCOPE`

**Status:** Accepted

**Decision:** Every new Android application session begins from user intent, product concept, optional screenshots, supplied assets, device requirements, privacy constraints, and requested integrations. Nirman must not expose a template catalog, ask the user to choose an app archetype, require a framework selection, or treat an internal bootstrap as the product design. The technology resolver selects and composes Android implementation styles from evidence.

**Rationale:** Users describe the product they want, not the framework they happen to know. A template or framework picker would make the product dependent on predefined shapes and could cause the implementation to follow a starter structure rather than the actual requirements.

**Consequences:** Internal bootstraps, component libraries, and build profiles may improve reliability but have no user-facing identity or authority. Prompt, worker, skill, and deliberation contracts must reject template-selection requirements, archetype assumptions, and non-Android target proposals.

---

## ADR-182: Make the live preview a revision- and checkpoint-bound evidence projection

**Locks:** `CONTRACT.RUNTIME.E2E`, `CONTRACT.RUNTIME.VERIFICATION`

**Status:** Accepted

**Decision:** `PreviewCoordinator` is the sole service allowed to create, reload, install, promote, invalidate, or roll back a live Android preview. Every `PreviewRevision` binds project revision, checkpoint, source fingerprint, contract version, technology-plan version, asset manifest, build variant, artifact identity, emulator identity, execution truth, runtime state, validation state, and evidence IDs. Every promotion decision must pass the canonical `PreviewPromotionGate` defined in technical architecture §73.5.1; no worker, model, UI projection, successful build, or isolated evidence item may promote a candidate independently.

**Rationale:** A preview is trustworthy only when the user can identify exactly which source and checkpoint produced it and which observations prove that it is running. A build result or model statement alone cannot prove device behavior.

**Consequences:** A candidate preview cannot replace the last-known-good revision until the declared build, install, launch, interaction, and validation observations pass. Stale, predicted, simulated, requested, and invalidated states remain visible but cannot satisfy completion.

---

## ADR-183: Keep prompt and presentation layers subordinate to execution evidence

**Locks:** `CONTRACT.RUNTIME.REASONING`, `CONTRACT.RUNTIME.VERIFICATION`

**Status:** Accepted

**Decision:** Prompt builders and UI projections may explain intent, plans, predicted stages, observed actions, recovery, and evidence, but they cannot authorize tools, mutate source, promote previews, or mark tests and artifacts complete. Preview and execution screens must distinguish `PREDICTED`, `SIMULATED`, `REQUESTED`, `OBSERVED`, `VERIFIED`, `STALE`, and `INVALIDATED` states. Only supervised observations and independent validators can produce completion evidence.

**Rationale:** A streamed model response, a progress spinner, a file timestamp, or a successful compilation can be mistaken for actual execution. Separating presentation from authority prevents false progress and false completion.

**Consequences:** UI reconnect and replay reconstruct the durable projection from the event ledger. A disconnected or stale stream cannot advance status locally. Prompt or model claims are retained only as proposals or explanations and never as proof.

---

## ADR-184: Normalize provider-native reasoning without exposing or delegating runtime authority

**Locks:** `CONTRACT.RUNTIME.DELIBERATION`

**Status:** Accepted

**Decision:** Nirman will treat provider-native reasoning effort and runtime deliberation as separate but composable resources. The ModelGateway will normalize provider-specific reasoning controls into the runtime's NORMAL, EXTENDED, DEEP, and EXHAUSTIVE effort levels, while the deterministic runtime remains responsible for effort grants, reasoning budgets, pass limits, evidence requirements, and authority. Provider-native reasoning tokens or equivalent usage will be recorded as reported, estimated, or unavailable and will never be fabricated.

A provider that cannot satisfy the minimum reasoning capability required by the current deliberation must not silently downgrade the task. The runtime must select an approved compatible provider/model, explicitly downgrade when policy permits, or terminate with a typed capability gap.

No provider-native reasoning stream containing private model reasoning may be persisted or exposed verbatim. Only approved structured summaries and runtime events may enter the visible reasoning stream.

**Rationale:** A hard-problem-solving runtime needs to use models that support deeper inference when available, but provider-specific reasoning controls cannot become a second authority system. Separating native reasoning from runtime deliberation also prevents the system from treating one expensive model request as equivalent to evidence-producing iterative problem solving.

**Consequences:** Provider adapters must expose normalized reasoning capability metadata, the ModelGateway must translate effort levels deterministically, reasoning usage must be recorded as telemetry attributed to the runtime effort grant, and provider failover must revalidate reasoning capability before continuation.

**Amended by ADR-218:** the "reasoning budgets" and "pass limits" named in this decision no longer exist; deliberation is progress-governed (BS §68.13) and no fixed pass ceiling or reasoning-token ceiling is a Nirman execution control. What survives is everything else: provider-native reasoning is normalized into the NORMAL, EXTENDED, DEEP, and EXHAUSTIVE levels; the deterministic runtime alone issues effort grants (`effortGrantId`), evidence requirements, and authority; provider `maxReasoningTokens` is capability metadata that bounds what may be requested from the provider, not a Nirman ceiling; reasoning usage is recorded as reported, estimated, or unavailable and is telemetry only; capability gaps are handled by approved re-routing, permitted explicit downgrade, or a typed capability gap; and private reasoning streams are never persisted or exposed verbatim.

---

## ADR-185: Make APK mandatory and AAB explicitly optional

**Locks:** `CONTRACT.RUNTIME.SUPPLY_CHAIN`, `CONTRACT.RUNTIME.VERIFICATION`

**Status:** Accepted

**Decision:** The minimum local Android deliverable is an installable APK. AAB generation is an optional separately declared packaging profile and is never implied by APK completion. Every packaging request records required artifacts, build variant, signing policy, reproducibility policy, installability checks, and evidence requirements before packaging begins.

**Reasoning:** APK is the local install-and-preview artifact. AAB has different release, signing, and distribution semantics and must not remain an undefined alternative in completion language.

**Trade-off:** Release workflows need an additional artifact profile, but completion and evidence semantics remain unambiguous.

---

## ADR-186: Separate lifecycle, assurance, capability, and delivery state

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.EVIDENCE`

**Status:** Accepted

**Decision:** Product lifecycle, assurance, capability maturity, integration operationality, signing, artifact, preview, and delivery state are independent fields. `RUNNING`, `OBSERVED`, `VERIFIED`, `CERTIFIED`, `COMPLETED`, and `DELIVERED` are never treated as synonyms. The reducer rejects illegal combinations and the UI renders each dimension separately.

**Reasoning:** A task can be running without verified progress, an artifact can be exported while an integration remains user-required, and a preview can be observed without satisfying all verification gates.

**Trade-off:** State models become more explicit and require more UI and migration work, but false completion becomes mechanically detectable.

---

## ADR-187: Make evidence dependencies and external operationality canonical

**Locks:** `CONTRACT.RUNTIME.EVIDENCE`, `CONTRACT.RUNTIME.VERIFICATION`, `CONTRACT.RUNTIME.SUPPLY_CHAIN`

**Status:** Accepted

**Decision:** Evidence is represented as a dependency graph linking observations, evidence artifacts, validation results, certification decisions, and completion decisions. Source, asset, toolchain, device, artifact, policy, dependency, environment, and required-integration changes cascade invalidation to dependent evidence. Required external integrations use explicit operationality states and cannot be considered functional from local build or launch evidence alone.

**Reasoning:** A flat evidence list cannot reliably reveal stale dependencies, and an installable APK does not prove that a required service or API behaves correctly.

**Trade-off:** Evidence storage and invalidation become more complex, but preview and completion authorities consume one consistent proof model.

---

## ADR-188: Separate documentation certification from runtime certification

**Locks:** `CONTRACT.RUNTIME.INVARIANTS`, `CONTRACT.RUNTIME.VERIFICATION`

**Status:** Accepted

**Decision:** Contract-graph and Markdown checks certify documentation structure and addressing only. Separate runtime certification must prove schema compilation, reducer transitions, transactions, leases, Windows process and IPC behavior, provider fixtures, Android builds, Nirman-managed local Android emulator execution, preview truth, APK inspection, failure injection, restart recovery, hidden-human-dependency handling, and self-development rollback.

**Reasoning:** A clean documentation graph cannot prove that the runtime starts, builds an Android application, survives failure, or exports a valid artifact.

**Trade-off:** Release certification requires more jobs and fixtures, but capability claims become evidence-backed rather than inferred from prose.

---

## ADR-189: Establish one canonical machine-readable schema registry

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.EVIDENCE`

**Status:** Accepted

**Decision:** `CanonicalSchemaRegistry` is the sole machine-readable ownership index for runtime entities, fields, enum values, invariants, migrations, persistence locations, authorities, and acceptance fixtures. Architecture prose, roadmap entries, and decision records may explain a schema but cannot silently redefine it. Every controller or contract version change requires an explicit `ContractCompatibility` record.

**Amended by ADR-241:** registry membership is machine-checkable — a registered name owns a field block in `nirman-schemas.md` or is enumerated in §3.1's prose-defined identity list; every other statement of this decision survives unchanged.

**Rationale:** Repeated prose can remain internally consistent while implementations diverge in field identity or migration behavior. Mechanical ownership and parity are required for durable replay and self-development.

**Consequences:** Schema compilation, parity checks, migration fixtures, and compatibility evidence become prerequisites for runtime promotion.

---

## ADR-190: Model integration operationality as independent dimensions

**Locks:** `CONTRACT.RUNTIME.EVIDENCE`, `CONTRACT.RUNTIME.AUTHORITY`

**Status:** Accepted

**Decision:** Required integrations record connectivity, authentication, availability, functionality, and acceptance state independently, with an aggregate operational state derived from those observations. `CONFIGURED`, `REACHABLE`, `AUTHENTICATED`, `FUNCTIONAL`, and `ACCEPTED` are not interchangeable.

**Rationale:** An endpoint may be reachable while returning `401 Unauthorized`, or functional for a health check while failing the user’s acceptance scenario.

**Consequences:** Integration health fixtures must include authentication failure, partial availability, functional failure, and acceptance failure. Build or launch evidence alone cannot promote an integration.

---

## ADR-191: Bind preview currency to branch and runtime-state fingerprints

**Locks:** `CONTRACT.RUNTIME.EVIDENCE`

**Status:** Accepted

**Decision:** A current preview is bound to active branch, project revision, promotion lineage, source, asset, toolchain, device, application, and environment-state fingerprints. The newest revision is never authoritative by number alone.

**Rationale:** Identical emulator identity and APK identity can still produce different behavior when permissions, databases, locale, network state, account state, or system settings differ.

**Consequences:** Preview promotion and stale invalidation require state-fingerprint capture and comparison, and the last-known-good preview remains available when any required identity is uncertain.

---

## ADR-192: Separate local, device, and external-effect transactions

**Locks:** `CONTRACT.RUNTIME.RECONCILIATION`

**Status:** Accepted

**Decision:** Local source/artifact mutations, device operations, and external side effects use separate transaction records and rollback semantics. A consumed mutation capability cannot be reused for a new side effect after an unknown response. Reconciliation uses an explicitly scoped reconciliation authority, idempotency key, read-back, or compensation evidence.

**Rationale:** Filesystem rollback can restore local state, but it cannot automatically undo an emulator installation or a remote request.

**Consequences:** Unknown outcomes are durable states, duplicate external effects are rejected, and local commit never implies remote or device success.

---

## ADR-193: Require deterministic capability promotion and signing identity binding

**Locks:** `CONTRACT.RUNTIME.SUPPLY_CHAIN`, `CONTRACT.RUNTIME.VERIFICATION`

**Status:** Accepted

**Decision:** Capability statuses are promoted only by a deterministic authority after current profile, fixture, environment, and evidence checks. Release signing is valid only when an immutable `SigningIdentityBinding` connects artifact hash, application identity, version code, certificate fingerprint, signing scheme, keystore identity, build variant, policy version, and inspection evidence.

**Rationale:** A worker or model must not be able to promote support or assert release signing through text or an unverified field.

**Consequences:** Capability-promotion and signing-inspection records become part of the release evidence graph and are invalidated by relevant artifact, policy, or environment changes.

---

## ADR-194: Establish one canonical integration-boundary contract

**Locks:** `CONTRACT.RUNTIME.INTEGRATION_BOUNDARY`, `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.EVIDENCE`, `CONTRACT.RUNTIME.RECONCILIATION`

**Status:** Accepted

**Decision:** Nirman will use one versioned `IntegrationBoundaryContract` as a cross-cutting reference envelope for operations that cross IPC, process, worker, workspace, persistence, provider, device, artifact, credential, signing, external-service, or documentation-verification boundaries. The envelope identifies source and destination, schema and protocol versions, adapter or bridge, deterministic authority, specialized state, operation and transaction references, permissions, credentials, correlation and idempotency, lifecycle policies, observations, evidence, validation, downstream effects, failure/recovery, compatibility, and invalidation dependencies.

The universal `SOURCE → CONTRACT → ADAPTER / BRIDGE → AUTHORITY → STATE → OPERATION → OBSERVATION → EVIDENCE → VALIDATION → DOWNSTREAM EFFECT` chain is mandatory only where a declared boundary exists. An inapplicable stage requires an explicit reason. The boundary envelope references specialized contracts and never redefines their schemas, state machines, authorities, transaction semantics, preview gate, provider context, skill lifecycle, artifact policy, signing identity, completion predicate, or documentation/runtime certification boundary.

**Canonical ownership:** the build specification owns the product invariant and registered contract; the technical architecture owns the implementation schema and protocol; the development plan owns sequencing, fixtures, and exit gates; the decision log owns precedence and rationale; and the verifier owns only documentation graph and semantic checks. No UI, model, worker, adapter, bridge, provider response, preview projection, export operation, or documentation verifier may promote a downstream effect without the applicable deterministic authority.

**Rationale:** Existing Nirman contracts already cover transactions, capabilities, leases and fencing, preview, evidence, validation, providers, workers, runtime execution, signing, and artifact promotion. A single reference envelope closes their correlation gap without creating four divergent wiring architectures or a second authority system.

**Consequences:** Boundary operations require explicit schema compatibility, lifecycle, timeout, cancellation, retry, reconciliation, observation, evidence, and invalidation references. Runtime implementation and fixture evidence are required before any capability or artifact claim is promoted. Android remains the only generated target; supporting services remain declared integrations rather than additional generated products.

---

## ADR-195: Make preview synchronization event- and reducer-bound

**Locks:** `CONTRACT.RUNTIME.PREVIEW_SYNC`, `CONTRACT.RUNTIME.EVIDENCE`, `CONTRACT.RUNTIME.AUTHORITY`

**Status:** Accepted · **Amended by:** ADR-236

**Decision:** Nirman will synchronize chat instructions, autonomous agent activity, source revisions, Android builds, artifacts, Nirman-managed local Android emulator observations, evidence, validation, promotion, and the live preview panel through one durable `PreviewSyncEvent` sequence and one deterministic `PreviewProjectionReducer`. Agents, workers, models, build processes, device callbacks, evidence producers, and UI components may emit requests or normalized observations but cannot mutate preview projection state directly.

Events are applied by durable sequence and compatible identity, not arrival time. Same-ID same-payload replay is idempotent; conflicting duplicate IDs are quarantined; sequence gaps block advancement and request replay; old, late, stale, or incompatible events cannot overwrite a newer projection; stream loss freezes the panel at the last durable state; reconnect replays and verifies continuity before resuming; and every displayed completed stage carries `PreviewSyncEvidenceRecord` linking event range, reducer version, projection revision, preview revision, branch/candidate identity, runtime session, emulator identity, artifact fingerprint, state fingerprints, observation references, evidence references, validation references, recovery events, and promotion or completion decisions.

The event authority class limits the projection dimensions that an event may advance: declarative or planned events cannot advance execution, runtime, evidence, validation, or certification state. Every non-root event must retain causal parentage and compatible project, revision, candidate, artifact, runtime-session, and device lineage. For a compatible identity, a current supervised runtime observation reconciles contradictory persisted runtime state; for an incompatible identity, the event becomes stale or invalidated rather than being merged. Events after cancellation, rollback, promotion, or worker fencing remain historical or quarantined unless a new authorized lineage admits them.

`PreviewCoordinator` remains the sole preview mutation and promotion service, and `PreviewPromotionGate` remains the sole promotion predicate. This decision does not create a second preview state machine, evidence authority, completion authority, or artifact authority.

**Rationale:** A panel that receives independent worker, build, device, and model updates can display a visually plausible but causally incorrect state unless one durable sequence and reducer determine what the user sees. Event-bound projection makes chat-to-preview synchronization replayable, stale-safe, reconnectable, and evidence-auditable.

**Consequences:** M108 must prove the complete chat-to-device-to-panel vertical slice, M109 must prove resilience and runtime-certification evidence, and implementation status cannot be inferred from the presence of the schemas or documentation verifier alone.

---

## ADR-196: Continue autonomous work from durable events with specialist gates

**Locks:** `CONTRACT.RUNTIME.TRIGGER`

**Status:** Accepted

**Decision:** Nirman will continue an approved Android task from durable lifecycle events rather than requiring a new chat action after every step. Saved revisions, completed builds, observed failures, dependency changes, local preview promotion or declared artifact export requests, and stream reconnection may schedule the next authorized operation under the current goal, policy, revision, checkpoint, worker, capability, and evidence context.

The continuation path must capture real diagnostics and stack-trace references, create a stable failure fingerprint and privacy-filtered failure context package, and provide that context to the next authorized diagnostic or coding worker. Dependency and security checks must run before an affected commit or promotion is accepted. Failed health, validation, signing, or export gates preserve last-known-good state and cannot be replaced by model or worker claims.

Specialist workers may handle orchestration, security, consistency, diff-aware patching, diagnostics, validation, memory/index updates, or release preparation, but they remain subordinate to the existing task, policy, workspace, evidence, signing, promotion, and completion authorities. No specialist report creates permission, completion, certification, or deployment authority.

**Rationale:** Event-driven continuation and focused specialists are necessary for long-horizon autonomous work, but independent agents must not become independent sources of truth. Durable triggers, evidence-carrying failure context, bounded strategy changes, and singular deterministic authorities prevent blind retries, silent drift, secret leakage, and false completion.

**Consequences:** M110 must prove the continuation triggers, failure-feedback loop, specialist gates, dependency/security blocking, last-known-good preservation, and replayable autonomous progress. Windows process/workspace isolation remains the local boundary, and Android remains the only generated target.

---

## ADR-197: Make cost governance a deterministic resource authority

**Locks:** `CONTRACT.RUNTIME.RESOURCE_INTEGRITY`

**Status:** Superseded
**Superseded by:** ADR-218

**Decision:** Token, request, duration, process, emulator, disk, and estimated monetary budgets are governed by durable reservations and settlements. Cost exhaustion may cause adaptive degradation, an approved policy change, pause, or safe failure, but never false completion, silent permission expansion, or evidence weakening. Cost governance sits beside policy and resource authority and cannot override safety, privacy, signing, validation, or completion authority.

**Rationale:** Without a deterministic budget record, long-running autonomy can exhaust provider, process, or device resources without a truthful outcome or safe recovery path.

**Consequences:** M111 must prove usage accounting, unknown-outcome reconciliation, cap enforcement, and truthful exhaustion behavior.

---

## ADR-198: Scan and revoke agent-layer extension content

**Locks:** `CONTRACT.RUNTIME.AGENT_TRUST`

**Status:** Accepted

**Decision:** Skills, MCP-compatible tools, plugins, workflow packages, provider-returned tool descriptions, and instruction-bearing extension content are untrusted data until provenance, content hash, version, requested capabilities, destinations, secret access, static findings, behavioral findings, policy admission, and revocation state are recorded. A passing scan grants no permission, and revocation or drift invalidates prior admission.

**Rationale:** Extension content can contain instructions or payloads that impersonate authority, request undeclared access, or exfiltrate secrets; scanning and revocation must therefore precede admission and remain enforceable.

**Consequences:** M112 must prove quarantine and revocation fixtures. Untrusted instructions cannot alter target scope, authority, policy, or completion state.

---

## ADR-199: Govern context compaction and provider cache reuse

**Locks:** `CONTRACT.RUNTIME.CONTEXT_GOVERNANCE`

**Status:** Accepted

**Decision:** Context compaction and provider cache reuse require explicit policy, protected-context classes, compatibility keys, invalidation events, privacy controls, and telemetry disclosure. Active constraints, locked decisions, evidence lineage, and required source context cannot be evicted for budget. A cache hit is not a fresh observation.

**Rationale:** Compaction and cache reuse can silently remove constraints or reuse stale private context unless their identity, invalidation, and telemetry rules are explicit.

**Consequences:** M113 must prove compaction, cache compatibility, invalidation, privacy, and lineage fixtures.

**Amended by ADR-219:** compaction output is never the carrier of active constraints, locked decisions, acceptance criteria, or revision identity; they are re-projected from durable state after every compaction and verified by a recall probe, and the cache breakpoint precedes the DENSE placement block.

---

## ADR-200: Report Android runtime integrity as independent applicable signals

**Locks:** `CONTRACT.RUNTIME.ANDROID_INTEGRITY`

**Status:** Accepted

**Decision:** Play Integrity, ANR, battery, Doze/background restriction, permission, device, and runtime-session signals are collected and validated independently. Play Integrity is conditional on declared support and configuration; unavailable or inapplicable signals are not passes. Local Android completion remains evidence-bound without requiring a production-only service for every preview.

**Rationale:** Android runtime integrity signals have different availability and evidentiary meaning; treating unavailable Play Integrity, ANR, battery, or Doze data as a single pass would create false assurance.

**Consequences:** M114 must prove honest coverage, stale-signal invalidation, and typed unavailable or not-applicable outcomes.

---

## ADR-201: Make the frontend a typed projection client of the control plane

**Locks:** `CONTRACT.RUNTIME.FRONTEND_CONTROL_PLANE`

**Status:** Accepted

**Decision:** The C#/.NET + WinUI 3 frontend communicates with the authoritative local control plane through authenticated, project-scoped, schema-versioned commands and durable event subscriptions. The command registry, response and error envelopes, transaction ownership, projection snapshots, replay cursor, backpressure, idempotency, and optimistic-state separation are canonical. The UI cannot authorize operations, write domain state, fill event gaps, promote artifacts, or advance evidence. Generated Android service adapters are separate from Nirman IPC and own only generated application behavior.

**Rationale:** A frontend that directly manipulates state, assumes successful requests, or reconstructs missing events from local memory becomes a second authority and can display progress that the backend never accepted. Typed envelopes and cursor-atomic replay make the UI reconnectable, diagnosable, and safe without coupling domain persistence to WinUI 3 components.

**Consequences:** M115 must prove the command registry, typed failures, projection reconstruction, replay and backpressure behavior, SQLite transaction ownership, and generated Android service boundary.

---

## ADR-202: Canonical background continuity state machine
**Locks:** `CONTRACT.RUNTIME.BACKGROUND_CONTINUITY`
**Status:** Accepted
**Decision:** Background autonomy is represented by one durable, versioned continuity record with independently persisted UI, host, device, provider, lease, and reconciliation dimensions. Its aggregate state is derived by deterministic precedence and is an orthogonal substate of the existing product lifecycle; it cannot replace `ProductLifecycleState`, own `CompletionDecision`, or create a second recovery authority. UI closure never cancels eligible work. Recovery must reload durable checkpoints, fence stale leases, reconcile unknown outcomes, and preserve truthful evidence and last-known-good state. The frontend receives continuity only through the typed projection and cannot resume, complete, or clear continuity states.
**Rationale:** Continuity behavior already spans several authorities; orthogonal dimensions and an aggregate precedence rule prevent concurrent host, device, provider, lease, and UI conditions from overwriting one another without transferring authority to the model. Existing lifecycle, recovery, lease, device-session, and provider-operationality authorities remain canonical; continuity names are aliases only.
**Consequences:** M116 must execute interruption and recovery fixtures. Suspended, offline, unreconciled, or invalidated work cannot be presented as verified progress or completion.

---

## ADR-203: Make local deployment export profile-bound and provenance-complete
**Locks:** `CONTRACT.RUNTIME.APK_EXPORT`
**Status:** Accepted
**Decision:** `ExportVerificationRecord` is strengthened with packaging-profile, artifact-kind, source-revision, checkpoint, source/destination identity, request-fingerprint, idempotency, signing, validation, promotion, reconciliation, failure-evidence, delivery-kind, and destination-kind references. Its copy lifecycle includes `UNKNOWN` and `RECONCILING`, and uncertain copies cannot be retried until destination inspection and identity/hash reconciliation resolve them. Local deployment is restricted to verified declared artifacts on the approved Windows filesystem. The required local deliverable remains APK; AAB remains optional only under an explicitly declared `PackagingProfile`. Workspace, ZIP, and Git access remains available as `SOURCE_ACCESS_ONLY` and never satisfies deployment completion.
**Rationale:** A durable post-copy record must prove not just byte copying but the identity and policy lineage of the delivered artifact, while source access and deployment delivery are distinct user needs.
**Consequences:** M117 must prove hash equality, destination identity, interrupted-copy reconciliation, profile admission, optional declared-AAB behavior, and rejection of external deployment destinations.

---

## ADR-204: Make local certification authoritative and hosted CI optional

**Locks:** `CONTRACT.RUNTIME.INVARIANTS`
**Status:** Accepted
**Decision:** Under the existing invariants contract, Nirman’s local certification commands are the authoritative engineering validation path. The repository must provide equivalent Unix-like and Windows entry points that run documentation certification, M0 foundation checks, Rust formatting and tests, frontend checks/build, and fixture validation without requiring GitHub, GitHub Actions, hosted CI, or network access to a repository host. Git hosting and hosted CI may be used as optional source-control or convenience services, but they are not runtime authorities, certification authorities, build dependencies, or prerequisites for Nirman to build, test, certify, run, recover, or produce a local Android artifact.
**Rationale:** Nirman is a Windows-first local application whose control plane, execution, evidence, recovery, and delivery must remain functional when GitHub or any hosted CI service is unavailable. A local certification command makes the engineering gate reproducible on the developer machine and keeps hosted automation from becoming an accidental product dependency.
**Consequences:** M0 delivers `tools/verify.sh` and `tools/verify.ps1` and requires them to remain aligned; until M0 lands, `tools/verify_contract_graph.py` and `tools/test_verify_contract_graph.py` are the complete available local gate and AGENTS.md must say so. Documentation, implementation, and fixture changes must be validated locally before commit. Optional hosted workflows, if ever reintroduced, must call or reproduce the local certification contract and must not be treated as the source of truth.

**Amendment (ADR-269, implementation phase):** `tools/verify.sh` and `tools/verify.ps1` are now the complete local gate and run the foundation, Rust, host, fixture, and static gates. The documentation contract-graph verifier and its mutation battery are no longer among them: they are archived under `attic/`. The decision above is unchanged — local certification remains authoritative and hosted CI remains optional.

---

## ADR-205: Nirman requires no account, subscription, license fee, or hosted platform

**Locks:** `CONTRACT.RUNTIME.INVARIANTS`
**Status:** Accepted
**Amended by:** ADR-239
**Decision:** Nirman itself will never require a user account, login, subscription, license fee, recurring payment, or mandatory hosted platform/cloud dependency for local use. Distribution consists of a Windows MSIX package built from source or obtained from a trusted source; update delivery is governed by ADR-239. AI provider access (API keys, base URLs, model IDs) is supplied and paid for by the user directly with their chosen provider; Nirman does not proxy, resell, or charge for provider usage. Full source remains available for local build and permitted redistribution per the eventual license.
**Rationale:** Nirman's core distinction is a local desktop application that builds applications on the user's own computer. Introducing a mandatory account, subscription, or hosted dependency would contradict ADR-001 (desktop, not hosted platform), the local-first principle in §3.1, and user ownership of source, builds, and credentials. Provider cost is a separate commercial relationship between the user and their provider(s), not a Nirman product constraint.
**Consequences:** No feature, integration, or workflow may add a mandatory account, subscription, license fee, or hosted-platform dependency for Nirman itself. This invariant is mirrored as a binding product constraint in the Build Spec §1.5 (Distribution and licensing model). Future changes that would weaken it require a new accepted ADR and supersession of this one.

---

## ADR-206: Cross-compilation does not establish native target-runtime support or certification

**Locks:** `CONTRACT.RUNTIME.PLATFORM_CAPABILITY`
**Status:** Accepted
**Decision:** Host environment, target platform, validation platform, and certification status are four distinct state values and must never be collapsed into one build, validation, or completion result. Cross-compilation (or any host-platform compilation) establishes artifact-production capability only. Native target-runtime capability, target-specific validation, and certification require authoritative observation from a matching validation environment held under a durable lease, with evidence bound to the environment fingerprint, target platform, and source revision. Platform capability classification (`AVAILABLE`, `REPAIRABLE`, `USER_REQUIRED`, `UNAVAILABLE`) is decided by the deterministic `EnvironmentCapabilityPlanner` from observed preflight; a model, worker, or skill may never set or raise it. The names `CrossCompilationAuthority` and `NativeRuntimeValidationAuthority` denote existing decision points (the `ToolBroker`/`PolicyAuthority` admission decision point and the `EvidenceAuthority`/completion-evaluator gate, respectively), not new authorities. No container, VM, WSL, or simulated environment may substitute for the declared target platform's native validation.
**Rationale:** Without this distinction, an agent operating on a non-target host can honestly complete a cross-build and then represent it as target-runtime validation — "I launched Nirman and verified Windows ConPTY" — producing certification claims with no underlying observation. The existing invariants (model proposes, authorities decide; evidence is bound to source, toolchain, device, and environment state and invalidates on change; hidden-human dependencies resolve to an authorized action, `USER_REQUIRED`, or a truthful block) already forbid each piece of this behavior in isolation. This ADR locks their combination into one sealed platform capability contract (Build Spec §79, Technical Architecture §84) and makes the four-state invariant machine-checkable by the contract-graph verifier and the runtime fixtures.
**Consequences:** New contract `CONTRACT.RUNTIME.PLATFORM_CAPABILITY` (Build Spec §79, Technical Architecture §84, milestone M118, test family `TEST-PLAT-001`, evidence `EV-PLAT-001`). The task planner resolves environment capability before implementation commits (Build Spec §52.9/§52.10 extended); the planner splits work so independent host-platform work continues while target validation waits as a durable `USER_REQUIRED`/`UNAVAILABLE` node. The existing `EnvironmentCapabilityPlanner` (M71) is extended, not replaced. `EnvironmentCapabilityRecord`, `PlatformCapabilityEntry`, `ValidationEnvironment`, and `BuildGateRecord` join the `CanonicalSchemaRegistry` (TA §36.1); `WorkerContract` gains platform requirement fields. The hidden-human-dependency concept of Build Spec §69.10 is extended to cover an absent target validation environment. Future weakening requires a new accepted ADR and supersession of this one.

---

## ADR-207: Nirman supports cloud AI providers only

**Locks:** `CONTRACT.RUNTIME.INVARIANTS`
**Status:** Superseded
**Superseded by:** ADR-252
**Decision:** Nirman supports only cloud-hosted, network-reachable AI providers configured by the user with an API key, base URL, and model ID. Local, offline, on-device, and self-hosted model runtimes are out of scope. A provider base URL resolving to localhost, 127.0.0.0/8, ::1, or an RFC-1918 private range MUST be rejected at configuration time. This does not restrict Nirman's own local control plane, supervisor, build tooling, or Android development servers, which remain local by design.
**Rationale:** Local model runtimes have materially different context limits, tool-calling fidelity, structured-output reliability, and vision support. Supporting them as a first-class path would mean every capability claim carries an unstated "depending on your local model" qualifier, which conflicts with the evidence and capability-truth model. A single cloud provider contract keeps capability claims checkable.
**Consequences:** BS §8.3 local-endpoint allowance is removed. BS §8.1 gains base-URL validation. Privacy mitigations may no longer cite local models. AGENTS.md §2 and README provider rows become cloud-only. ADR-019's provider-neutral interface is unaffected — neutrality is across cloud vendors, not across locality. Nirman itself remains local-first and requires no account or subscription (ADR-205, unchanged). Future reversal requires a new accepted ADR superseding this one.

**Reversal trigger:** local coding models reach parity with cloud providers on structured-output reliability, tool-calling fidelity, and repair quality, such that capability claims would no longer require an unstated per-model qualifier.

---

## ADR-208: Two named provider compatibility modes with test-gated save

**Locks:** `CONTRACT.RUNTIME.INVARIANTS`
**Status:** Accepted
**Decision:** The AI Settings surface exposes exactly two provider compatibility modes: `OPENAI_COMPATIBLE` and `ANTHROPIC_COMPATIBLE`. Each profile declares its mode plus API key, base URL, and model ID. The `ModelGateway` maps `OPENAI_COMPATIBLE` to the Chat Completions / Responses-style request families and `ANTHROPIC_COMPATIBLE` to the message-oriented family, normalizing both into the existing single internal envelope. A profile MUST NOT be saved until a connection Test against the configured endpoint and model returns a successful validated response. Save is disabled while a profile is untested, and any edit to key, base URL, model ID, or mode invalidates a prior pass and re-disables Save.
**Rationale:** A free-form protocol picker pushes protocol archaeology onto a single user who only wants to paste a key. Two named modes cover the overwhelming majority of cloud providers, since most third-party endpoints advertise compatibility with one of the two. Test-gated save converts a class of silent runtime failures — wrong base URL, wrong model ID, revoked key — into one deterministic setup-time failure with a visible cause.
**Consequences:** BS §8.1 gains a Compatibility mode field and a test-gated save rule. BS §8.2 and TA §24, §38, §48 name the two modes as the user-facing surface over the existing normalization families. ADR-037 and ADR-038 are unaffected: the gateway stays provider-neutral internally and capability testing remains required. A provider matching neither mode is unsupported and must be reported as such rather than silently attempted.

**Reversal trigger:** a third protocol family gains enough provider adoption that OPENAI_COMPATIBLE and ANTHROPIC_COMPATIBLE together no longer cover the providers a user is likely to configure.

---

## ADR-209: Runtime interaction is mandatory behavioral evidence

**Locks:** `CONTRACT.RUNTIME.E2E`, `CONTRACT.RUNTIME.VERIFICATION`

**Status:** Accepted

**Decision:** When an Android acceptance condition is behaviorally executable, Nirman MUST validate it by driving the installed application through an admitted Android interaction mechanism and observing the resulting runtime state. Source inspection, compilation, static screenshots, model assertions, or predicted state cannot substitute for executable behavioral evidence.

**Rationale:** An autonomous Android builder must prove what the generated application does, not merely prove that its source appears plausible or that it renders an expected image.

**Consequences:** Stateful scenario execution, interaction evidence, runtime-state observation, and assertion results become mandatory parts of behavioral completion. Validation cost increases, but false-positive completion is materially reduced.

**Reversal trigger:** Evidence demonstrates that a declared Android behavior cannot be deterministically exercised through the available device/test adapters and an equivalent authoritative runtime observation contract is proven.

---

## ADR-210: Nirman-managed local emulator is the canonical primary preview runtime

**Locks:** `CONTRACT.RUNTIME.PREVIEW_SYNC`

**Status:** Accepted

**Decision:** Nirman's primary Android development preview MUST execute on a Nirman-managed local Android emulator running on the Windows host. The emulator MUST run headless and its actual rendering surface MUST be projected into Nirman's WinUI 3 Preview panel. The user MUST be able to inspect and interact with the running Android application inside Nirman without a physical Android phone.

Physical Android hardware is outside Nirman's product scope and MUST NOT be used as a preview, validation, recovery, completion, fallback, or delivery dependency.

The embedded preview is a projection of the actual running Android runtime, not a screenshot simulation, source-code visualization, HTML recreation, or detached emulator window.

**Rationale:** The defining Nirman workflow is local Android construction with an immediately inspectable live application inside the Nirman desktop experience. Requiring a physical phone would make the core development loop dependent on external hardware and would violate the intended integrated preview experience.

**Consequences:** PreviewCoordinator, AndroidDeviceAdapter, RenderTransport, PreviewSurface, PreviewHost, interaction forwarding, revision binding, recovery, validation, and evidence MUST treat the Nirman-managed local Android emulator as the sole Android runtime surface. All Android preview, runtime validation, recovery, evidence, and completion paths MUST use the Nirman-managed local Android emulator.

**Reversal trigger:** A Windows-hosted local Android runtime can no longer provide sufficiently reliable rendering, interaction, or validation for the supported Android capability classes, and a superior local embedded runtime is proven with equivalent evidence, interaction, recovery, and revision-binding guarantees.

---

## ADR-211: Make product content a first-class autonomous capability

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.CONTENT_INTELLIGENCE`, `CONTRACT.RUNTIME.EVIDENCE`, `CONTRACT.RUNTIME.VERIFICATION`

**Decision:** Product content is first-class development state and must participate in the unified revision, transaction, validation, evidence, invalidation, preview, and completion lifecycle. `ContentDependency` and `ContentRevision` schemas are governed normatively by BS §81, and TA §85 must implement them exactly. Content dependencies are modeled as explicit edges into the project `ImpactGraph` (`ContentRevision -> ContentDependency* -> ImpactGraph -> affected UI / locale / accessibility / preview / tests / evidence`), enabling generalized cascading invalidation rather than closed lists.

**Rationale:** UI and product correctness depends on content, accessibility, localization, terminology, and brand voice, not source code alone.

**Consequences:** Content requires durable schemas, validation, propagation, and evidence. Upstream dependency changes traverse the `ImpactGraph` to invalidate dependent content revisions, string resources, preview surfaces, and evidence.

**Reversal trigger:** Evidence that a separate content lifecycle creates materially worse correctness or provenance than the unified revision lifecycle.

---

## ADR-212: Make Conversation a durable development aggregate

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.CONVERSATION_CONTEXT`, `CONTRACT.RUNTIME.MEMORY`, `CONTRACT.RUNTIME.CONTEXT`

**Decision:** Conversation is a durable product aggregate connecting messages, attachments, requirements, decisions, suggestions, active goal, project revision, and task lineage. Continue resolves this aggregate rather than treating continuation as a new prompt. Conversation consistency is governed by the triple revision invariant `ConversationRevision ↕ ProjectRevision ↕ TaskRevision` with the strict `MATCH/MISMATCH/USER_REQUIRED` Continue state machine (`MATCH -> CONTINUE`, `MISMATCH + safely reconcilable -> RECONCILE / REBASE`, `MISMATCH + unresolved contradiction -> USER_REQUIRED`). Attachment transmission delegates to `ContextGovernance`. Conversation continuation integrates with `BackgroundContinuity` to form unified resume semantics (`Conversation continuation + Background continuity = resume semantics`).

**Rationale:** Long-horizon development requires durable conversational state in addition to task and memory state without resurrecting stale intent on revision divergence.

**Consequences:** Conversation persistence and continuation resolution become explicit runtime contracts. Conversation owns conversational lineage only. Conversation is NOT a second Memory, Context, or Task authority. Memory remains authoritative for durable semantic memory records. Context remains authoritative for context assembly/reconstruction policy. Task and project state remain authoritative for execution state. ConversationStore MUST NOT become a second memory, task, or project authority.

**Reversal trigger:** Evidence that another durable state model provides equivalent continuation semantics without loss of conversation lineage.

---

## ADR-213: Standardize post-mutation change intelligence

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.CHANGE_INTELLIGENCE`, `CONTRACT.RUNTIME.EVIDENCE`, `CONTRACT.RUNTIME.PREVIEW_SYNC`

**Decision:** Every committed ConstructionTransaction produces a canonical ChangeReportRecord and ChangeImpactReport derived from authoritative transaction, impact, validation, preview, and evidence state. The canonical reporting unit is strictly defined as `MutationReportUnit = committed ConstructionTransaction`. There is exactly one ChangeReportRecord per committed ConstructionTransaction. ChangeReportRecord is the durable lifecycle record. ChangeImpactReport is its immutable COMPLETE projection. Projector failure does not fail or roll back the committed parent transaction; failed reports record `ChangeReportRecord.status = INCOMPLETE` in `ChangeIntelligenceStore` and are reconstructed asynchronously by `ChangeIntelligenceRecoveryJob` under `RecoveryAuthority`. The report projects into WinUI 3 across Calm, Inspect, and Developer modes without inferring mutation facts from model prose.

**Rationale:** Autonomous development requires users and subsequent workers to understand exactly what changed, why, what was affected, what became stale, and what remains to verify.

**Consequences:** Change intelligence is a projection, not a new authority. Every ChangeImpactReport field must have an authoritative source:
ConstructionTransaction → mutation/files/revisions
ImpactAnalysis → affected surfaces
ValidationResult → tests/verification
PreviewRevision → preview state
EvidenceAuthority → evidence validity
RecoveryAuthority → recovery actions
Projector → read-only projection
The projector cannot invent authoritative facts.

**Reversal trigger:** Evidence that the canonical report cannot accurately represent mutation impact without introducing conflicting authority.

---

## ADR-214: Authoritative World State / Derived Context

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.CONTEXT`

**Decision:** The runtime establishes an absolute separation between authoritative world state and model context packages: `Authoritative world state != model ContextPackage`. A `ContextPackage` is strictly a derived, revision-bound projection of authoritative project, task, evidence, and memory state; it is never authoritative state itself. Context assembly is orchestrated dynamically across six normative retrieval modes (`EXACT`, `SEMANTIC`, `TEMPORAL`, `STRUCTURED_MEMORY`, `LARGE_CONTEXT`, `COMPACTED`) and twelve selection dimensions. This extends ADR-141 by establishing that `requiredItems` (active constraints, locked decisions, target-platform invariants) can never be evicted.

**Rationale:** Treating conversational context or model prompts as state authorities leads to state drift, hallucinated diffs, and catastrophic forgetting over long horizons. Binding context packages as immutable projections of ledger state ensures deterministic replay, verifiable provenance, and safe continuation.

**Consequences:** `ContextOrchestrator` generates cryptographically hashed, revision-bound `ContextPackage` projections. No model response or conversational history may mutate authoritative state outside a deterministic control-plane transaction.

**Reversal trigger:** Evidence that treating model context as direct mutable execution state provides equivalent determinism and safety without ledger drift.

---

## ADR-215: Hierarchical Context Fidelity

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.CONTEXT`

**Decision:** Context items within a `ContextPackage` are governed by explicit hierarchical fidelity levels (`EXACT`, `STRUCTURAL`, `SEMANTIC`, `SUMMARY`, `HISTORICAL`) mapped via `fidelityMap`. Edited regions and active interface definitions must always be provided at `EXACT` fidelity (verbatim byte-for-byte source); direct dependencies at `STRUCTURAL` fidelity (complete symbol signatures and type declarations); related distant code at `SEMANTIC` fidelity; and historical transactions at `SUMMARY` or `HISTORICAL` fidelity. Under context capacity constraints, semantic summaries cannot replace exact source code required for mutation or line-level reasoning.

**Rationale:** Code synthesis, line-level editing, and type checking require byte-exact source text. Replacing active mutation targets or referenced interfaces with lossy summaries causes syntax errors, type mismatches, and incorrect diff applications.

**Consequences:** `ContextFidelityManager` enforces fidelity rules during working-set assembly. Capacity adaptation omits or compacts distant/historical context before downgrading active fidelity.

**Reversal trigger:** Evidence that code generation against semantic summaries produces identical patch precision and compile pass rates as exact source code.

---

## ADR-216: Retrieval Completeness Before Consequential Mutation

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.CONTEXT`, `CONTRACT.RUNTIME.AUTHORITY`

**Decision:** Before any model invocation proposing code mutations, tool executions, or state transactions, the runtime enforces a mandatory two-stage sufficiency gate:
```text
CONTEXT_ASSEMBLE → COVERAGE_CHECK → INTEGRITY_CHECK → MODEL
```
The `RetrievalCompletenessChecker` verifies context confidence (`coverage`, `freshness`, `fidelity`, `dependencyCompleteness`, `evidenceCompleteness`, `uncertainty`). If context confidence is `MEDIUM` or `LOW`, model invocation is strictly prohibited; the runtime automatically expands bidirectional graph retrieval or triggers `RegroundingService`. Furthermore, if any referenced revision (`goalRevision`, `projectRevision`, `planRevision`, `evidenceRevision`) changes, the package is stale and execution halts.

**Rationale:** Allowing models to propose destructive modifications or tool executions when dependency neighborhoods are incomplete or evidence is contradictory causes widespread regressions and repeated failures.

**Consequences:** Retrieval completeness is an authoritative hard gate owned jointly by `PolicyAuthority` and `EvidenceAuthority`. Models cannot bypass coverage checks or execute mutations against partial or stale context.

**Amended by ADR-219:** the confidence dimension list gains `attentionReliability` as a seventh dimension, and the gate's recovery path adds re-projection into the DENSE block and step narrowing alongside retrieval expansion and re-grounding.

**Reversal trigger:** Evidence that optimistic model execution with post-hoc reconciliation resolves dependencies faster without increasing regression rates.

---

## ADR-217: Runtime Resource Integrity and Adaptive Execution Continuity

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.RESOURCE_INTEGRITY`, `CONTRACT.RUNTIME.DELIBERATION`
**Amended by ADR-229:** the ordered physical-pressure responses of this decision survive unchanged as the only response to physical pressure; what ADR-229 adds is the owner-approved set of numeric thresholds that trigger them and the single normative owner of those thresholds at build spec §26.6. No response order, authority, or continuation rule here is altered. Historical text follows.  

**Decision:** The runtime clarifies that cost governance operates as runtime resource integrity protecting physical host, workspace, process, and emulator stability, rather than imposing artificial completion ceilings. Tasks are not terminated, degraded, or blocked because of cumulative token consumption, provider request count, monetary expenditure, or elapsed task duration. Instead, `ResourceIntegrityAuthority` evaluates physical host memory pressure, disk free-space, process health, emulator slot contention, concurrency, and operating-system stability. When physical resource pressure occurs, the runtime must prefer queueing, concurrency reduction, worker scheduling, checkpointing, work serialization, resource reclamation, and recovery before considering task failure. Deliberation continues while progress is possible; diminishing returns trigger strategy changes rather than hard stops.

**Rationale:** Artificial token or request caps artificially truncate long-horizon autonomous problem-solving and violate Nirman's core promise of autonomous engineering. Hardware stability and process integrity are valid physical constraints, but accounting-driven usage ceilings are not.

**Consequences:** Clarifies `CONTRACT.RUNTIME.RESOURCE_INTEGRITY` (formerly `COST_GOVERNANCE`) and `CONTRACT.RUNTIME.DELIBERATION`. Deliberation continues based on state progress and diminishing-return detection rather than pass counts or artificial token budgets. `ResourceIntegrityRecord` tracks physical host stability signals and links usage telemetry. ADR-218 completes this clarification by removing the budget vocabulary entirely; the interim `CostAuthority` name is withdrawn and `ResourceIntegrityAuthority` (BS §72, TA §59) is the only authority over physical resource pressure, with physical-resource semantics only.

**Reversal trigger:** Physical demonstration that unlimited autonomous execution causes unrecoverable host instability that cannot be mitigated by queueing, serialization, or checkpointing.

---

## ADR-218: AI usage telemetry is observational and has no execution-authority semantics

**Locks:** `CONTRACT.RUNTIME.RESOURCE_INTEGRITY`, `CONTRACT.RUNTIME.DELIBERATION`, `CONTRACT.RUNTIME.REASONING`

**Status:** Accepted · **Amended by:** ADR-236
**Supersedes:** ADR-197

**Decision:** AI usage telemetry is observational and has no execution-authority semantics. Nirman does not enforce token, request-count, monetary, reasoning-token, reasoning-pass, or autonomous-goal-duration budgets. Physical runtime resource limits and provider technical capacity remain valid. The canonical model is: AI usage → telemetry only; physical resources (CPU, memory, disk, processes, emulator slots, workspace I/O, concurrency, network, liveness) → adaptive runtime authority under `CONTRACT.RUNTIME.RESOURCE_INTEGRITY` (BS §72); provider context window → technical capacity fitted by `ContextCapacityPlanner`; policy → permission authority; evidence → truth and completion authority. The former `COST_GOVERNANCE` contract identifier is renamed `CONTRACT.RUNTIME.RESOURCE_INTEGRITY`; `CostGovernanceRecord`, `DeliberationBudget`, `DeliberationBudgetManager`, `maxToollessPasses`, `BUDGET_EXHAUSTED`, `remainingBudget`, `budgetReservationId`, and every `resourceBudget`/`timeBudget` schema field are removed in favour of `ResourceIntegrityRecord`, `EvidenceAcquisitionTrigger`, `effortGrantId`, `resourceRequirements`, and `executionTimeout`. Deliberation continues while progress is possible; observation-free passes trigger evidence acquisition rather than termination; anti-thrash protection is `DiminishingReturnDetector`, `RepeatedFailureDetector`, and `StrategyChangeRequired`, with no fixed pass ceiling. A user MAY declare an explicit policy stop condition; it is a user decision under permission authority, off by default, and never a runtime budget.

**Rationale:** ADR-012, ADR-036, and ADR-041 already established that Nirman continues end to end without a default token or time completion lock, and ADR-217 clarified that cost governance meant physical resource integrity. What remained was a vocabulary — budgets, reservations, settlements, exhaustion outcomes, pass ceilings — that kept AI usage available as an execution control and invited implementations to throttle, degrade, or stop valid engineering work on an accounting figure. Removing the vocabulary removes the loophole. Physical exhaustion is a real constraint and is handled by adaptive scheduling, backpressure, checkpointing, reclamation, and recovery, blocking only when no safe path remains; provider context capacity is a real constraint and is handled as capacity. Real autonomy, in the ADR-036 sense, is preserved: termination stays explicit, bounded by evidence and progress, and truthful.

**Consequences:** BS §72 becomes the Runtime Resource Integrity Authority with `TEST-RESOURCE-001`/`EV-RESOURCE-001`; TA §77 becomes its implementation contract; M111 is the resource-integrity gate and no milestone exists for AI-cost governance; BS §68 and TA §72 lose every budget path, the former `RUNTIME_GRANTS_BUDGET` clause becomes `CLAUSE.DELIBERATE.RUNTIME_GRANTS_EFFORT`, and the former `COST.EXHAUSTION_EXPLICIT` clause is replaced by `CLAUSE.RESOURCE.NO_AI_USAGE_AUTHORITY` and `CLAUSE.RESOURCE.ADAPT_BEFORE_BLOCK`; ADR-197 is superseded and retained for history; ADR-170, ADR-172, ADR-174, ADR-176, ADR-177, and ADR-184 are amended where they named budgets; the verifier proves that BS §68 has exactly one authoritative owner (`CONTRACT.RUNTIME.DELIBERATION`) and exactly one declared extension (of `CONTRACT.RUNTIME.REASONING`). Agents MUST NOT introduce AI token, provider-request, monetary, reasoning, or autonomous-goal-duration budgets as execution controls; they MAY implement physical resource limits, provider technical-capacity handling, process liveness protection, and concurrency/backpressure.

**Reversal trigger:** Physical demonstration that autonomous execution without AI-usage controls causes harm that physical resource integrity, provider capacity handling, policy stop conditions, and evidence authority cannot prevent.

---

## ADR-219: Attention reliability is measured per model and context is placed, gated, and verified against it

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.CONTEXT`, `CONTRACT.RUNTIME.CONTEXT_GOVERNANCE`
**Amends:** ADR-199, ADR-216 (builds on ADR-214 and ADR-215)

**Decision:** A provider model's ability to attend to context is a measured, per-model `AttentionReliabilityProfile` (`DECLARED`, `PROBED`, `LEARNED`, or `UNPROFILED`), distinct from its declared context capacity. Context assembly places required items and mutation-target `EXACT` items inside the measured reliable recall span in a fixed layout — cache-stable prefix, SPARSE breadth, DENSE precision block, state digest, instruction — recorded in `placementPlan`; the sufficiency gate evaluates `attentionReliability` as a seventh confidence dimension; the mutation broker rejects a proposal whose anchors or premises do not match the originating `ContextPackage` with `PREMISE_MISMATCH` before any transaction opens; and compaction output never carries active constraints, locked decisions, acceptance criteria, or revision identity, which are re-projected from durable state after every compaction and verified by a recall probe. Reliability evidence derives only from deterministic recall probes and premise mismatches, never from model self-report.

**Rationale:** Nirman does not implement attention; the provider does (TA §19.2), and providers with hybrid sparse, linear, recurrent, or sliding-window attention recall distant literal content unevenly by position, window fill, and distractor density in ways they do not publish. Set-membership sufficiency — coverage, freshness, fidelity, dependency and evidence completeness, uncertainty — cannot detect an item that is present but not attendable, so the failure surfaces late as a wrong edit with a misleading failure fingerprint. Presence is necessary; attendability is what a consequential mutation depends on. The only levers Nirman holds are to measure, place, verify independently of recall, and recover, and each must be deterministic and evidence-backed.

**Consequences:** BS §53.11 and TA §59.12 define the profile, placement, probes, and learning; `ContextPackage` gains `attentionProfileRef`, `placementPlan`, `attendabilityMap`, and `recallProbes`; `ProviderProfile.attentionCapabilities` carries the profile; `StructuredPatch` gains `baseRevision`, `targetSymbolIds`, `anchorHashes`, and `premises`; the sealed clauses `CLAUSE.CONTEXT.ATTENDABILITY_REQUIRED` and `CLAUSE.CONTEXT.RECALL_EVIDENCE_ONLY` join `CONTRACT.RUNTIME.CONTEXT`; the prompt templates of BS §80.8 adopt the placement layout and the compaction prompt no longer carries constraints; the provider compatibility fixtures, the AI Settings capability badges, and the runtime quality metrics gain attention reliability; M81 and M113 gain attention fixtures. Probe results are telemetry and context-quality inputs with no execution-authority semantics (ADR-218): they may change placement, step size, and provider or model selection and may never pause, throttle, degrade, or fail valid work; probe cadence is bound to structural events, never to token, request, or pass counts. `ContextCapacityPlanner` keeps its name and its capacity role.

**Reversal trigger:** Measured literal recall is uniform within the configured threshold across all fill and position buckets for every approved provider model over a full evaluation run, or providers publish verifiable lossless literal recall across the declared context window.

---

## ADR-220: Ten root documents with declared authority, a single schema location, and non-authoritative navigation

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.EVIDENCE`
**Amends:** ADR-189

**Decision:** The repository root holds exactly ten Markdown documents: `README.md`, `AGENTS.md`, `INDEX.md`, `GLOSSARY.md`, `nirman-build-spec.md`, `nirman-technical-architecture.md`, `nirman-schemas.md`, `nirman-milestones.md`, `nirman-decisions.md`, and `nirman-adrs.md`. Authority does not move with text: the Build Spec remains the owner of product contracts, invariants, and the capability, contract, clause, and twelve-edge registries (§67 stays in the Build Spec); the Technical Architecture remains the owner of implementation architecture, protocols, and module boundaries; `nirman-milestones.md` is `nirman-development-plan.md` renamed whole and is the only home of every milestone identifier, matrix, mapping, fixture, and gate (its strategy sections stay with it because they cite milestones); `nirman-adrs.md` holds every ADR block byte-identical to its prior text and in the same order, and `nirman-decisions.md` keeps only the decision process (purpose, status values, ADR format, review rules); `nirman-schemas.md` is the single location of every fenced field-list schema previously carried by the Build Spec or the Technical Architecture together with the `CanonicalSchemaRegistry` list — each block is preceded by an owner line naming its owning Build Spec or Technical Architecture section and, where registered, its ContractId, and the block inherits the precedence of that owner section rather than holding authority of its own; enumeration, vocabulary, diagram, and flow fences do not move. Every former fence site is replaced by one projection line (a block quote beginning **Schema projection:** that names the schema, its `nirman-schemas.md` section, and its owner section), and a schema name has exactly one fence across all root documents. Where the Build Spec and the Technical Architecture both carried a fence for one name, the merged block is the Technical Architecture field set (the superset under the parity rule of §67.11) with the Build Spec's normative comments preserved and the owner already named by §67.7 or §67.11. Section addressing is unchanged (`§N.k`, `ADR-nnn`, `Mnn`); citations into the new documents use the qualifiers `SCHEMAS §` and `MILESTONES §`, while `development plan §` and `DP §` remain valid aliases for `nirman-milestones.md`. A bare `§N` inside historical ADR text is read against the Build Spec. `INDEX.md` is generated by the verifier (`--emit-index`) and fails certification when it drifts; `GLOSSARY.md` is hand-written reference; neither may carry a Locks field, an ADR or milestone block, a fenced schema, a contract-authority row, or an upper-case requirement statement. Precedence is: accepted ADRs in `nirman-adrs.md`, then `nirman-build-spec.md`, then `nirman-technical-architecture.md`, then `nirman-milestones.md`, then `README.md` (explanatory only); `AGENTS.md` binds agent process and never product or architecture content.

**Rationale:** The four canonical documents grew past the point where an agent can hold one of them in a single attentive read (the Build Spec alone exceeds 7,900 lines), and every earlier reduction proposal failed for the same reason: it moved text without saying who owned it afterwards. ADR-189 already made ownership a machine-readable property of a schema rather than of the prose around it, so a schema block can live in one place while its owner section keeps authority — provided the link is explicit in both directions and verified. Byte-identical ADR relocation and a whole-file milestone rename are the two moves that cannot lose meaning, so they are made unconditional; the schema move is the only step that touches many verifier rules, so it is the only step given a projection grammar the verifier can parse. Navigation and terminology material is useful precisely because it repeats what the owners say, which is why it is generated or checked and denied authority.

**Consequences:** `tools/verify_contract_graph.py` replaces its fixed four-document set with a document registry, resolves the new qualifiers, checks projection lines in both directions, enforces one fence per schema name across the root, regenerates `INDEX.md` and fails on drift, rejects authority markers in the reference documents, and reports the exact root document set; `tools/test_verify_contract_graph.py` copies every registry document into its fixtures and carries a negative case for each new rule. The migration lands as one gated commit per step, each leaving the repository certifiable: this decision and the AGENTS document set first, verifier machinery next, then ADRs, milestones, schemas in reviewable batches, and finally `INDEX.md`, `GLOSSARY.md`, and the wording sweep that retires "four canonical documents". Until the final step lands, AGENTS.md carries a transition note naming which documents already exist. Documentation relocation changes no capability maturity, certification, completion, or implementation status; every §5.6 capability reads exactly as it did before the move.

**Amendment (ADR-269, implementation phase):** the ten-document set, the declared authority of each document, and the single-schema-location rule above all remain in force. What is retired is the machinery that enforced them mechanically: `tools/verify_contract_graph.py` and `tools/test_verify_contract_graph.py` are archived under `attic/`, so projection lines, owner lines, and schema fences are no longer machine-checked on every commit, and `INDEX.md` is frozen generated reference rather than regenerated and drift-checked. The document set itself is unchanged by the retirements.

**Reversal trigger:** A verifier or agent audit shows that the projection lines and owner lines cannot keep the schema location and the owning section in agreement (a merged block is edited without its owner section being updated, or the parity that §67.11 required between the Build Spec and Technical Architecture copies is lost with no rule catching it), or an accepted ADR requires a document that cannot be placed inside the ten-file set without a second authority for the same concept.

**Fence taxonomy note:** fences in this document set are field-list, enumeration, vocabulary, diagram, or flow fences; a field block is defined by the field-line grammar, so blocks under three-level headings are field blocks inside the block set — the owner, block, and projection scans apply to them — while tree fences remain diagram fences, and enumeration, vocabulary, diagram, and flow fences do not move (`nirman-schemas.md` §3).

---

## ADR-221: The Android toolchain and emulator are provisioned by Nirman on first launch, never bundled and never built by Nirman

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.PLATFORM_CAPABILITY`
**Amends:** ADR-210 (builds on ADR-206)
**Amended by ADR-257:** Upstream emulator availability alone no longer activates Windows ARM64 support. Supporting another host architecture requires a new explicit product-scope ADR and complete host certification.

**Decision:** The Nirman-managed local Android emulator is the Google Android Emulator distributed through the Android SDK repository, running Google APIs x86_64 system images. On first launch, before any project exists and without waiting for an AI provider, the supervisor's `ToolchainProvisioner` (TA §49.4) downloads the pinned JDK, command-line tools, platform-tools, build-tools, platform, emulator, and system image into Nirman's own toolchain root, verifies every digest, creates the Nirman emulator device, boots it once, saves its snapshot, and proves readiness by delivering one frame through the `RenderTransport` (TA §10.7) into the Preview panel. The user performs at most three actions — accepting the Android SDK License Agreement together with the download and disk figures, confirming one elevation prompt for hypervisor enablement, and, only when firmware virtualization is disabled, changing that one UEFI/BIOS setting — each a durable `USER_REQUIRED` decision, never an installation guide. Nirman MUST NOT bundle, fork, patch, rebuild, or redistribute the emulator, a system image, or any Android SDK component, whether inside its installer or through a Nirman-operated server; MUST NOT accept the SDK licence on the user's behalf; MUST NOT write `ANDROID_HOME`, `JAVA_HOME`, or the user's `PATH`; and MUST NOT adopt an SDK or JDK already on the machine unless the user configures its path explicitly. The frame path is fixed as supervisor-owned: one loopback gRPC channel per emulator session opened by the supervisor, frames stamped with the revision binding and delivered to PreviewHost through a shared-memory ring (30 frames per second, drop-oldest) announced by volatile `FrameNotice` messages that are never logged or replayed — frames are pixels, `PreviewSyncEvent`s mark only stream-state changes and evidence captures — presented on a WinUI 3 `SwapChainPanel` with a `WriteableBitmap` fallback and painted as live only under a `CONNECTED` projection with a bound stamp, input returning through `PreviewInteraction`; WebRTC is the permitted upgrade under the same stamps and gate. The per-user root of every Nirman path is the fixed literal `C:\Nirman\<sid8>\` (BS §79.14).

**Rationale:** Before this record the specification named the emulator as "Nirman-managed" without saying which engine it was or how it reached the machine; BS §4.2 still told the user to install missing tools from a guide, which is a hidden human dependency under BS §69.10 and leaves an agent at M9 with nothing to launch. Building an emulator is not an option: the engine is a hypervisor-backed QEMU fork plus an Android system image whose build is Linux-only and needs hundreds of gigabytes — both outside a Windows-only product that forbids WSL, VMs, and containers — and a self-built image has no Google Play services, so maps, push, billing, and sign-in would not run, contradicting BS §5. Bundling is not an option either: the SDK licence is granted to the user and is non-sublicensable, so the components must be fetched by the user's machine under the user's acceptance. Provisioning on first launch gives the user what "prebuilt" means in practice — an emulator that is configured, warm, and already rendering inside Nirman before the first project — while keeping Nirman's installer small, the components current, and the licence flow honest. Fixing the frame-path mechanics in the same record closes the second half of the same gap: TA §10.8 named `RenderTransport` without a schema, an owner process, a frame format, or a presentation surface.

**Consequences:** TA §49.4 defines the provisioner, the toolchain root, the pinned manifest, the three user actions, preflight, readiness, the provisioning state machine and its mapping onto the four-state vocabulary, and the evidence record; `ToolchainProvisioningManifest` and `ToolchainProvisioningRecord` (SCHEMAS §2.87, §2.88) are its records. TA §10.7 gains the transport mechanics and `RenderTransport` (SCHEMAS §2.89) becomes a schema block. BS §4.2 replaces the installation guide with provisioning and BS §9.2 routes Android-toolchain diagnostics to the provisioning state. M4 and M9 gain the provisioning and transport work items and M9's exit gate requires a provisioned-from-empty machine. The verifier rejects the return of an installation-guide remedy for the Android toolchain, a §49.4 that permits bundling, a `RenderTransport` without its owner-line block, and an ADR-221 without these terms. Nothing here changes what counts as evidence: readiness, like every preview claim, is proven by an observed frame under CLAUSE.PREVIEW_SYNC.EVIDENCE_BOUND, and a machine without acceleration remains capped at `SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS` (BS §79.16).

**Reversal trigger:** Google stops distributing Windows builds of the Android Emulator or Google APIs x86_64 system images through the SDK repository, or the SDK licence stops permitting programmatic download under the user's acceptance; or a Windows-hosted engine other than the Google Android Emulator is proven to render, accept input, and expose Google Play services with equivalent revision-binding and evidence guarantees, in which case a superseding ADR names the new engine and this record's provisioning flow is re-targeted at it. Upstream emulator availability alone no longer activates Windows ARM64 support (ADR-257).

---

## ADR-222: Every worker is a NirmanWorker.exe process that reasons over a WorkerConnection and holds no authority, credential, file, socket, or child

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.AUTHORITY`
**Amends:** ADR-002A, ADR-111, ADR-119

**Decision:** Nirman's production installation consists of exactly three executables: `Nirman.exe` (WinUI 3 presentation), `NirmanSupervisor.exe` (the Rust/Tokio control plane and every authority), and `NirmanWorker.exe` (a Rust reasoning host). Every worker runs as its own `NirmanWorker.exe` process, spawned by the supervisor's `WorkerRuntime` from a committed lease and launch intent, one process per lease attempt, never pooled, never a thread or Tokio task inside the supervisor or the UI. The worker process is an AppContainer process with a per-lease container SID and no network capability, inside its own Job Object with an active-process limit of one and the memory limit of build spec §80.3; it holds no provider credential, opens no file in a workspace, toolchain, or ledger, opens no socket, and spawns no process. Its only input and output is the `WorkerConnection` (TA §57.11; SCHEMAS §2.90): one named pipe per lease, authenticated by a one-time launch token delivered on standard input. A model call is a `MODEL_CALL` message the supervisor's `ContextOrchestrator` and `ModelGateway` fulfil — the worker names the purpose and the context items it needs by reference and receives the normalized response, never the assembled `ContextPackage`, the raw request, or the key; an action is a `PROPOSAL` the kernel's AUTHORIZE step passes to `PolicyAuthority` and `ToolBroker`, executed by the supervisor under the worker's declared execution profile, its result returned as a `PROPOSAL_RESULT`. The placement rule of TA §3.5 decides where every component of TA §58, §71, and §72 runs: a component whose only inputs and outputs are messages is worker-hosted; a component that opens the ledger, a file, a socket, or a process handle, or that authorizes, grants, registers, schedules, or persists, is supervisor-hosted. The topology is a star centred on the supervisor: no edge exists between the UI and a worker, between two workers, or between a worker and the emulator, a tool process, a workspace, or the provider. A worker process lives for one lease attempt and is declared dead only from both the process handle and heartbeat freshness; a paused worker may be terminated and relaunched from durable state because every artifact it produced is already in the ledger. The pre-M7 in-process allowance of ADR-111 never applies to workers: from M5, the first milestone that runs a worker, every worker is a `NirmanWorker.exe` process.

**Rationale:** Before this record TA §3.3 said a worker "runs as a child process or isolated runtime task", an either/or that two agents would resolve differently, and nothing said whether a worker held the provider key, could touch its workspace, or could take the supervisor down with it. Hosting workers as tasks inside the supervisor is the simplest build, but one worker's panic, runaway allocation over a 200k-token context, or blocked thread then ends every task and the recovery scan itself, which contradicts the crash-isolation the supervisor exists to provide, and the restricted-token and Job-Object language the specification applies to workers means nothing for a task. A process per worker is the only host on which every isolation sentence already written — restricted token, Job Object, ACL-scoped workspace, process-tree supervision, resource quota — is literally true, and it is crash-only by construction: a worker that dies or hangs is killed through its Job Object and its lease re-issued, which the recovery ladder already assumes. Removing the provider key, the workspace, the network, and the ability to spawn from the worker process is what makes that process safe to treat as untrusted: prompt-injected model output can propose anything and obtain nothing except what `PolicyAuthority` and `ToolBroker` grant, and TA §3.3's phrase "may use the provider router" is satisfied by the router that lives in the supervisor. A hybrid — tasks for low-risk roles, processes for high-risk ones — was rejected because it doubles the code paths, tests, and failure modes of the same behaviour and lets the declared profile silently decide the execution model. The cost is one more executable to install and version and the serialization of every model call and proposal across a pipe; both are bounded and neither is on a per-frame or per-token hot path.

**Consequences:** TA §3 gains the process inventory, worker-host profile, placement rule, lifecycle, and edge table of §3.5, and §3.3 no longer offers a task as an alternative; TA §57.1 splits the former `nirman-agents` row into `nirman-worker-ipc`, `nirman-kernel`, and `nirman-agents` and states which crates each binary links; TA §57.2 draws the worker tier, §57.11 defines `WorkerConnection` and `WorkerConnection` becomes SCHEMAS §2.90; TA §14, §39, §44.2, §58.1, and §71.1 name the process boundary. BS §6.1.1 lists the third executable and invariant 12, §51.1 and §51.2 describe the worker tier, and §80.3 gains the worker process memory limit. M0 adds the third binary and the per-binary link check, M5 spawns its single worker as a process, M6 proves the worker host's four refusals, and M8's three workers are three processes. The verifier rejects a worker described as a task or thread, a worker that calls a provider or opens a file directly, a §57.1 table without the three-way split, a `WorkerConnection` without its owner-line block, and an ADR-222 without these terms. Nothing here changes what a worker may decide: it proposes, and the authorities of TA §21 decide, as before.

**Reversal trigger:** Measured evidence from the M5–M8 fixtures that per-lease process launch and pipe serialization make the worker cycle materially slower than the provider round trip it wraps and that the cost cannot be recovered by a pre-warmed process — in which case a superseding ADR may introduce a supervisor-owned pool of pre-launched `NirmanWorker.exe` processes, still one lease per process at a time, still under this record's token, Job Object, and no-authority rules; or Windows removes AppContainer or Job Object semantics on which the worker-host profile depends, in which case the superseding ADR names the replacement isolation primitive.

---

## ADR-223: One component and authority registry; a component name without a definition site is a defect

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.AUTHORITY`

**Decision:** Technical architecture §57.12 is the single registry of Nirman's authorities and of every component name that the build spec or the architecture uses without a heading, component table, or list definition of its own. Each row fixes the name's kind (authority, service, module, alias, or decision point), its crate in the §57.1 workspace, what it owns, what it commits to the ledger, and the section that defines it; alias rows name the owner they stand for and carry no crate. A PascalCase component name used in backticks, inside a fenced diagram, or in a table row of either document without one of those definition sites fails documentation certification. So that every registered component has a crate, the §57.1 workspace gains `nirman-provider` (`ModelGateway` and the provider adapters) and `nirman-context` (`ContextOrchestrator` and memory), and `nirman-control-plane` names the transaction-manager, lease, checkpoint, tool-broker, terminal, and update services it previously only implied.

**Rationale:** Some forty names — `ToolBroker`, `TaskScheduler`, `CheckpointManager`, `LeaseManager`, `RequirementAuthority`, `ProjectMemoryStore`, `GoalInterpreter`, `TaskGraphCompiler`, and the continuity and export aliases among them — appeared only in process trees, module graphs, or a single sentence, so two agents implementing the same tree would place one name in different crates, give it different decision rights, or read an alias as a new authority. The naming-identity rules of the M19 audit covered four such pairs one literal at a time; the remaining names had no rule, and nothing stopped the next edit from adding another undefined name. A registry with a machine-checked closure rule turns "every authority is named once" from a review habit into a certification condition, and gives the M0 crate layout its component-to-crate map.

**Consequences:** TA §57.12 holds the registry and the mapping of the §21 hierarchy onto registered components; TA §57.1 gains two crates and the extended `nirman-control-plane`, `nirman-kernel`, `nirman-android`, `nirman-preview`, `nirman-evidence`, and `nirman-agents` rows; TA §21, TA §44.2, and build spec §77.4 point at the registry; the `EvidenceStore` label in TA §71.1 becomes the evidence ledger of `EvidenceAuthority` and the malformed TA §65.1 row is repaired; AGENTS.md §3 and GLOSSARY.md name the registry; M0 gains the registry-parity check; the verifier enforces the closure rule, the row shape, the crate agreement with §57.1, and the alias-target rule, with harness negatives for a dropped row, an undefined name, a blank crate cell, a crate that contradicts §57.1, and an alias that claims a crate.

**Reversal trigger:** The Rust workspace of M0–M2 shows that a registered component cannot live in its declared crate without a dependency cycle, or the number of alias rows grows past the number of authority rows — either means the registry describes a structure the code does not have, and the superseding ADR re-cuts the crate graph rather than loosening the closure rule.

---

## ADR-224: Nirman's authority and involvement terminate at the certified local build artifact

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.SCOPE`

**Decision:** Nirman's product scope ends at producing a certified, evidence-backed local build artifact (APK, or AAB when the packaging profile requires it, with checksums, environment snapshot, validation evidence, and provenance per build spec §78 and technical architecture §83). Nirman holds no capability, service, schema, or contract for observing, monitoring, or receiving telemetry, crash reports, ANRs, or user feedback from a published or installed instance of a generated application once it leaves Nirman's local workspace; for ingesting field or usage data of any kind; or for proposing, generating, or auto-applying spec or code changes to a generated project based on such data. The Self-Improvement Manager (technical architecture §30) and its `ImprovementProposal` targets remain scoped exclusively to Nirman's own internal components (prompts, routing, tool schemas, worker roles, runtime code) and never to a generated project's post-publish behavior.

**Rationale:** Nirman has no backend, hosted service, or channel by which a published application could report back to it, and none is being added — same reasoning as ADR-020 (external side effects requiring a policy and audit model this product does not implement). Leaving this unstated invites an agent to infer a feedback-ingestion capability from similar-looking constructs (`ImprovementProposal`, `RuntimeTraceAnalyzer`, the evidence ledger, the ANR and crash signals of `CONTRACT.RUNTIME.ANDROID_INTEGRITY`) that in fact never reach past the local build, test, and repair loop on the Nirman-managed emulator.

**Consequences:** Build spec §1.4 gains this boundary alongside the existing publish/sign/spend-money boundary. Build spec §46 (Non-Goals) gains a paragraph naming store submission, post-publish monitoring, field-feedback ingestion, and usage-driven spec evolution as excluded. Technical architecture §30.1's improvement-sources list is annotated as Nirman-internal-only. No milestone, schema, or existing capability changes — nothing in M0–M122 or `nirman-schemas.md` assumes this capability (the usage and resource telemetry of M3, M19, and M113 is Nirman's own), so this is a clarifying record, not a corrective one.

**Reversal trigger:** None foreseeable — reversing this would require Nirman to acquire a hosted service or backend channel, which contradicts the no-hosted-platform-dependency invariant of build spec §1.5; a superseding ADR would first have to supersede that invariant.

---

## ADR-225: Machine-answerable by default — the emulator loop is autonomous unless proven otherwise

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.E2E`

**Decision:** Every situation the autonomous Android loop can reach is presumed answerable by the runtime; a human decision is the exception that must be justified, not the default. Nine mechanisms make the presumption concrete: (1) a text-native perception channel, `ScreenModel`, derived from the UI hierarchy of the running application, so workers act on structure and a vision model is optional; (2) bounded exploration of the installed application into a `ScreenGraph` and derivation of `E2EScenario` steps from acceptance criteria by `ScenarioSynthesizer`, so validation never waits for hand-written scenarios; (3) a `DeviceHygienePolicy` applied at boot and system-dialog handling inside the device adapter, so permission, crash, ANR, keyguard, and setup-wizard dialogs are runtime behavior rather than a hidden human dependency; (4) a per-session `GoldenSnapshot` restored before every scenario, so determinism is a mechanism rather than an aspiration; (5) answer-or-proceed for outstanding clarifying questions in unattended sessions; (6) a supervisor-owned, loopback-only `ContractDouble` for declared service integrations whose backend is absent; (7) a deterministic `RepairPattern` step in `AndroidRepairRegistry` tried before model reasoning; (8) single-writer shared Android surfaces with typed `SharedSurfaceChangeRequest`s in the swarm; (9) an explicit preview-versus-validation device rule. A `USER_REQUIRED` decision raised inside the loop MUST record which of the automatic paths were attempted and why none applied (`automaticPathsAttempted`); a decision without that record is a defect.

**Rationale:** The policy side of autonomy is already complete: build spec §23.7 and §29.7 forbid routine prompts, §28.2 forbids blind retries, §69.11 forbids mid-run questions, §69.10 forbids silent running, and the frozen battery scores any human touch as failure. What still turns a prompt into an attended session is the perception → action → repair side of the emulator loop: a blind agent, no scenario author, dialogs classified as human work, no deterministic baseline, a question with nobody to answer it, a backend that does not exist yet, repairs that never get cheaper, workers colliding on Gradle and manifest files, and one emulator serving two masters. Each mechanism removes one of those and none adds authority to the model: the runtime, not the model, performs every one of them.

**Consequences:** Build spec §29.3, §54.2, §56.2, §69.10, §69.11, and §76.5 and technical architecture §10.2, §10.3, §10.4, §51.1, §60.1, §62.1, §73.12, §74.1, and §74.2 gain the mechanisms; `nirman-schemas.md` gains `ScreenModel`, `ScreenGraph`, `DeviceHygienePolicy`, `GoldenSnapshot`, `ClarificationRecord`, `ContractDouble`, `RepairPattern`, and `SharedSurfaceChangeRequest`; TA §57.12 gains the registry rows; milestones M8, M20, M26, M31, and M82 gain work items. No new milestone, executable, crate, or capability is created; ADR-222's process model and ADR-224's scope boundary are unchanged — every mechanism runs inside the supervisor or a worker, on the local emulator, before the certified artifact exists. Evidence honesty is preserved by construction: double-backed evidence is labeled `DOUBLE_BACKED`, assumption-backed requirements are labeled `ASSUMED`, and a vision model's absence marks visual criteria `NOT_OBSERVED` instead of blocking functional completion.

**Amendment (kernel binding):** The presumption is bound into the kernel loop itself. `SELECT_ACTION` is frontier-first (build spec §52.3; technical architecture §58.2): while the active requirement has an unobserved or contradicted frontier item or an untested discriminating test, only observation actions are admissible and a mutation proposal is rejected `EVIDENCE_NOT_ACQUIRED`; every admitted mutation names the frontier item it targets. Recovery gains an ordered Android runtime sub-ladder (build spec §28.2) that `RecoveryAuthority` selects from the failure family — reload, reseed from the golden snapshot, relaunch, reinstall, re-boot the emulator, re-provision the toolchain — before any strategy change. `AndroidDeviceAdapter` gains the operations the required scenario events already presuppose: `setOrientation`, `setNetworkState`, `sendToBackground`, `waitFor`, and long-press, scroll, back, and home inputs. Worker handoffs carry `frontierDelta` and `remainingUnproven` so that every worker is an evidence producer, not only a code producer. No new component is introduced; the responsibilities named in each rule already belong to `AgentExecutionKernel`, `RecoveryAuthority`, `AndroidDeviceAdapter`, and the reconciliation worker.

**Reversal trigger:** A frozen-battery run in which one of the nine mechanisms, rather than the model, causes an incorrect completion claim that the evidence chain does not expose; the mechanism is then narrowed by a superseding ADR, never the presumption.

---

## ADR-226: One mode — Autonomous-build — and a control loop that cannot stop on its own

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.AUTHORITY`

**Decision:** Nirman has exactly one operating mode, **Autonomous-build**, and it is the default because it is the only one. The seven user-selectable operating modes of the former build spec §23.3 (Plan, Explore, Assisted build, Autonomous build, Review, Debug, Release) and the two approval profiles of the former technical architecture §16.2.1 (`Interactive / Review`, `Unattended / Full Autonomy`) are withdrawn as user-facing choices. What they encoded survives in two places only: observation/review modes are represented by the observation-only worker roles (`Repository Scout`, `Security Worker`, `Visual QA Worker`, `Performance Worker`, `Critic Worker`), while planning and architecture modes are represented by `Requirements Planner` and `Architecture Worker`, which may write only their declared planning/design artifacts and may not mutate application source; the *approval* profiles collapse into the one Autonomous-build policy, whose routine-allowed and hard-gated action sets are exactly those of ADR-048. The user never selects an autonomy level; the user states a goal.

Under the one mode, the control loop has no self-inflicted stopping state. Five rules bind it (build spec §23.7, §28.2, §29.4, §52.2, §72; technical architecture §16.2, §28.1, §57.4):

1. **A stall is a recovery event, never a pause.** The repeated-action guard of build spec §23.7 feeds `RecoveryAuthority`, which ascends the §28.2 ladder; `task.pause` remains a user command, and no runtime component issues it.
2. **Liveness containment is mandatory.** Every provider request, tool invocation, build step, ADB command, and emulator operation runs under an operation-scoped liveness timeout; a hung operation is contained, fingerprinted, and handed to the Android runtime sub-ladder or the recovery ladder. There is still no goal deadline (ADR-218 unchanged).
3. **The loop watches itself.** Every kernel transition stamps a `LoopHeartbeat` in the ledger; `SupervisorLifecycle` treats a `RUNNING` task with no transition inside the stall detection window as a hung loop and forces `RECOVER` with a fresh worker lease, exactly as it treats a stale worker.
4. **Blocked requirements never idle the goal.** A requirement that is blocked at any recovery level records its `BLOCKED` decision and the goal continues every requirement that does not depend on it; a requirement that reaches recovery level 8 or 9 records its `USER_REQUIRED` decision and the goal continues every requirement that does not depend on it; the goal is `PARTIALLY_BLOCKED` only when nothing independent remains, and that state is reported truthfully, never as completion.
5. **Recycled workers, not spinning workers.** A worker whose proposals are rejected `EVIDENCE_NOT_ACQUIRED` three consecutive times, or whose lease reaches the stale threshold without a transition, is retired by `WorkerRuntime` and its task re-leased with a fresh context, the failure fingerprint, and the rejected proposals attached.

**Rationale:** The mode table existed to make authority visible, but the authority hierarchy (technical architecture §21), the three-outcome policy engine, and the hard gates already make it visible per action; a per-task mode switch was a second, coarser authority surface that let a model or a user "narrow" the loop into an attended one. Every pause-for-human state in the loop was a hang with a friendly name: the ladder (§28.2), the answer-or-proceed rule (ADR-225), and the sub-ladder already give the runtime a next action in every situation the guard could detect, so a durable pause added nothing but idleness.

**Consequences:** Build spec §23.3 becomes the single-mode statement; §23.7's example policy loses its mode column and its pause sentence; §26.15, §27.1, §27.5, §28.5, §29.7, §52.2, §66.10, §69.10, §69.11, §72, and §79.11 drop attended/unattended conditionals; technical architecture §4.3, §7.5, §11.4, §16.2, §16.2.1, §16.2.2, §34.3, §34.5, and §57.4 follow; build spec §4.3 and the §80.3 liveness defaults are adjusted; `AgentProfile.autonomy_level` and `GoalContract.autonomyPolicy` are removed; `LoopHeartbeat` is added to nirman-schemas.md; the §80.2 rows quoting the withdrawn sentences are replaced; M21 and M31 are retitled; ADR-048 is superseded and ADR-171 amended in place. No new executable, authority, or budget is introduced.

**Amendment (rule 4 closure):** rule 4 was stated but three divergent stop lists survived it — §27.7 listed six conditions, §27.10 listed nine, and §27.11 listed seven, and the §80.2 row resolving the §27.7 sentence read "MUST stop only on those four conditions". §27.10 is amended in place to become the single owner of the stop vocabulary, split into requirement-level `BLOCKED`/`USER_REQUIRED` decisions (which the goal continues around) and a closed set of five goal-level terminal conditions; §27.7 and §27.11 now cite it rather than restating a list, and `PARTIALLY_BLOCKED` is confined to the §27.10 completion-classification vocabulary so it cannot become a fourth state set. Three §80.8 prompt templates that instructed the model to "Stop and escalate if blocked", "Stop and report if a check fails", and "Escalate if the cause is unclear" are rewritten to record a requirement-level decision and continue independent work. `RecoveryAttempt.continuationDecision` gains closed preconditions per value, and `TERMINATE` is legal only when it records one of the five goal-level terminal conditions. Technical architecture §28.1 is declared the canonical recovery ladder and §80.4.1 now carries its levels verbatim with applicability preconditions instead of a second, differently ordered list, so "recovery level 8 or 9" has one meaning. The contract-graph verifier gains three semantic-documentation rules — stop-condition closure, prompt stop language, and recovery ladder ownership — each with proving mutations in `tools/test_verify_contract_graph.py`. No new executable, authority, budget, state, or schema field is introduced beyond typing the existing `AgentLoopRecord.state` with technical architecture §71.4's own names.

**Reversal trigger:** A frozen-battery run in which the never-pause rule causes the runtime to consume an irreversible action (publish, sign, delete outside the workspace, spend a credential) that the former attended mode would have gated — that is a hard-gate defect, and the repair is the gate, never the reintroduction of a mode.

---

## ADR-227: Complete agent taxonomy — twenty-one canonical roles, three-level delegation, and the read-only critic pair

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.AUTHORITY`

**Decision:** The canonical worker taxonomy of ADR-049 grows from fourteen roles to twenty-one, and the growth is closure, not invention: every role added is one the build spec or the architecture already *uses* without a registry row. The seven added roles are (1) **Emulator Driver Worker** — the "emulator worker" of technical architecture §10.2: installs, launches, drives scenarios and `ScreenGraph` exploration through `AndroidDeviceAdapter`, applies `DeviceHygienePolicy`, and returns structured runtime evidence; (2) **Diagnostic Worker** — the "narrowly scoped diagnostic child" every worker may spawn: read-only root-cause localization (§63.2) producing a `FailureContextPackage`; (3) **Content Worker** — the `ContentWorker` of §85.2: product copy, localization, and accessibility text as `ContentMutation` proposals; (4) **Integration Double Worker** — authors and conforms `ContractDouble` fixtures (§74.1) so integration-heavy applications keep executing offline scenarios; (5) **Critic Worker** — the read-only adversarial reviewer that hosts `StrategyCritic` (§72.7) and the independent pre-promotion review of build spec §47.3; it emits findings and evidence requests only; (6) **Android Platform Worker** — owns Android SDK/platform APIs, Kotlin/Java interop, JNI/native modules, Gradle/plugin integration, lifecycle/process/background execution, permissions, services, device APIs (BLE/NFC/camera/sensors), widgets, OS-version compatibility, and platform-specific diagnostics; (7) **Backend & Service Engineering Worker** — owns the supporting backend/service layer the Android app consumes: REST/GraphQL API implementation, server-side business logic, database/server schema, authentication/authorization backend, webhooks, server-side validation, background jobs/queues, cloud functions/serverless, API versioning, backend integration tests, and deployment configuration for the user's external backend. The three role tables (build spec §22.1, §23.4; technical architecture §6.5) list exactly these twenty-one names, and a worker phrase in either document that is not one of them is a documentation defect.

Delegation deepens by one level. Nesting is three levels by default: the Primary Orchestrator delegates to workers; a worker may request one Diagnostic Worker child; a Diagnostic Worker may request one **probe child** — a Repository Scout or Emulator Driver Worker instance restricted to observation actions, spawned to acquire the single piece of evidence the diagnosis is missing. Every level obeys `ChildCapabilityCeiling ⊆ ParentCapabilityCeiling` and `ChildResourceRequirements ⊆ ParentAdmissibleResourceCapacity` (build spec §66.8) and the aggregate lives inside the §7.2 worker limits, so depth adds observation, never authority or unbounded fan-out. A probe child cannot create children.

The observation-only fan-out roles are Repository Scout, Security Worker, Visual QA Worker, Performance Worker, and Critic Worker. These roles may inspect the same revision in parallel without source/workspace mutation reservations. Requirements Planner and Architecture Worker may additionally write their permitted planning/design artifacts, but never mutate the application source workspace except through an explicitly authorized artifact path. Backend & Service Engineering Worker is write-capable and remains reservation-bound. Diagnostic Worker is a bounded child role, not a general fan-out role. No role or execution profile may bypass these mutation boundaries (build spec §22.1, §23.4, TA §6.5).

**Rationale:** ADR-049 fixed one taxonomy so that no document could name an undefined worker, yet the documents kept naming "emulator worker", "content worker", "diagnostic worker", "review workers", and "visual worker" because the work exists and had to be described. A builder agent that meets an unregistered phrase must guess which registered role performs it — the exact ambiguity these documents exist to remove. Registering the seven names closes the gap where it is; folding them into existing roles would have hidden distinct permission profiles (device access, content authority, read-only critique) inside roles that do not need them. Deeper diagnosis without wider authority is the same bargain ADR-225 struck for the loop: more observation, no new deciders.

**Consequences:** Build spec §22.1, §23.4, and technical architecture §6.5 gain seven rows and the three-level nesting rule; technical architecture §10.2, §10.4, §76.3, and §85.2 name the registered role where they used a lowercase phrase; build spec §47.3 and §66.9 do likewise; §80.3 gains the probe-child default; M8 and M30 gain the registry work; the verifier checks the three tables for identical role sets and rejects unregistered worker phrases. Skill packages already declare `compatibleWorkerRoles` against this list and need no change. ADR-049 is amended in place.

**Reversal trigger:** A frozen-battery run in which two of the twenty-one roles are found to require identical permission profiles, identical evidence outputs, and identical crate placement — the roles are then merged by amending this record, not by letting the documents drift back to unregistered phrases.

---

## ADR-228: Evidence-Driven Cognitive Development Loop (loop authority split)

**Status:** Accepted · **Supersedes:** none · **Amended by:** none

**Decision:** Nirman implements intelligence as a deterministic, evidence-bound cognitive development loop. The model layer proposes interpretations, candidate strategies, and hypotheses. The deterministic runtime services — `LifecycleAuthority`, `EvidenceAuthority`, `SupervisorAuthority`, `EvidenceAuthority (completion evaluator)` — own evidence state (`EvidenceFrontier`), action selection via `ReasoningArtifact` (§1.27), authorization, observation (`VisualObservation`), validation, memory admission, repair selection via `RepairPattern` (§2.96, extended), and completion decisions. No model proposal becomes authoritative state without passing the promotion gate.

**Reversal trigger:** If an implementation allows model confidence, pixel similarity alone, compilation success alone, or unverified predictions to advance the loop, or creates a second decision authority separate from the supervisor/evidence/completion authorities, this ADR is reversed.

**Rationale:** ADR-225, ADR-216, AgentExecutionKernel (§57.1), ReasoningArtifact (§1.27), Hypothesis (§1.29), HypothesisManager (TA §71.5), EvidenceFrontier (§53.6), RecoveryAuthority (§87), and DecisionNodeManager (§58.12) already provide loop surfaces. ADR-228 is the cross-document invariant/reconciliation contract binding them; it does NOT create CognitiveDevelopmentEngine or a second authority (`SupervisorAuthority` is an existing alias). Model proposes; deterministic runtime decides.

**Consequences:** Every cycle references its evidence-frontier state; repair records counterfactual hypotheses (RepairPattern extension) without promotion; interpreted observations use VisualObservation (not pixel similarity); M20 adds normative frontier rules; no new milestone, no new engine, no new authority.

**Locks:** `CONTRACT.RUNTIME.E2E`

**Locked surfaces:** EvidenceFrontier (§53.6); RepairPattern (§2.96, extended); VisualObservation (§2.97); LifecycleAuthority / EvidenceAuthority / EvidenceAuthority (completion evaluator) (TA §21); M20 milestone contract; ReasoningArtifact (§1.27); Hypothesis (§1.29); ReflectionRecord (§1.28).
---

## ADR-229: Owner-approved resource thresholds — the four §26.6 values are canonical

**Status:** Accepted · **Supersedes:** none · **Amended by:** none

**Decision:** The owner has approved the four values that build spec §80.10 formerly recorded as owner-pending, and they are now owner-approved canonical values rather than proposals. They are: the §26.6 graduated quota-response threshold for telemetry at 70 percent of quota; the §26.6 throttling threshold at 85 percent of quota; the §26.6 worker-admission reduction threshold at 95 percent of quota; and the constrained-host predicate `CONSTRAINED_HOST := (free_memory < 15%) OR (free_disk < 10 GB)`. Build spec §26.6 is the single normative authority for all four; no other section, table, schema, registry, or milestone restates a value, and a citation elsewhere resolves to §26.6.

**Rationale:** §80.1 states that an agent building Nirman MUST never have to guess a default value that is not specified, and §80.10 existed so that no reader mistakes partial resolution for full resolution. The four values were stated so the runtime was buildable but were honestly labelled proposals awaiting owner confirmation, which left §80's own buildability invariant satisfied only by disclosure. Owner approval converts them from disclosed gaps into derived requirements and closes the last open buildability decision in the §80.2 table. Keeping the definition in one section rather than repeating it in the §80.2 rows removes the second failure mode: two copies of a threshold that drift apart.

**Consequences:** §26.6 gains the normative threshold table, the constrained-host predicate, and the semantic boundary; the §80.2 rows for §26.3 and §26.6 resolve their "should" statements and restate no value; §80.10 records that no owner-pending value remains. §80.3 gains no row, because a row would require an override range the owner has not specified and §80.1 forbids inventing one. The boundary is preserved unchanged: these are resource and concurrency controls, so 70 percent is a telemetry response, 85 percent is a throttling response, and 95 percent stops admitting additional workers while already-admitted workers continue. Crossing a threshold or entering `CONSTRAINED_HOST` never terminates an autonomous goal, never cancels a task, and never kills a running worker merely because the threshold was crossed; goal termination remains governed exclusively by the five goal-level terminal conditions of §27.10, and the responses are the ordered responses of §72 applied before any blocking outcome. These thresholds carry no AI-usage, token, request, cost, or elapsed-time semantics (ADR-218 unchanged). No new authority, schema field, contract, clause, milestone, budget, hysteresis value, recovery timing, or resource policy is introduced.

**Reversal trigger:** If a threshold crossing is found to terminate an autonomous goal, cancel a task, or kill a running worker on the threshold alone, or if a second definition of any of the four values appears outside §26.6, this ADR is reversed and the repair is the boundary or the single-owner rule, never a new threshold.

**Locks:** `CONTRACT.RUNTIME.RESOURCE_INTEGRITY`

**Locked surfaces:** §26.6 graduated quota-response thresholds and constrained-host predicate; §80.2 rows for §26.3 and §26.6; §80.10 resolution coverage status; `ResourceIntegrityRecord.observedPressure` and `admittedCapacity` (§72) as the recording surfaces.
---

## ADR-230: One cycle machine at two resolutions — TA §71.4 is canonical, BS §52.2 is its projection

**Status:** Accepted · **Supersedes:** none · **Amended by:** none

**Decision:** The kernel reasoning cycle has exactly one state machine, and it is the thirteen-state machine of technical architecture §71.4. That section is the single authority over cycle transitions. Build spec §52.2 is withdrawn as a second state machine and reconstituted as the **coarse durable-projection vocabulary**: the nine names under which cycle states are recorded in `LoopHeartbeat.stateEntered` and reported to the supervisor. The relationship between them is a total, surjective projection, fixed in build spec §52.2 and reproduced here: `OBSERVE`←`OBSERVE`; `UNDERSTAND`←`UNDERSTAND`,`HYPOTHESIZE`; `PLAN`←`STRATEGIZE`,`SPECULATE`; `SELECT_ACTION`←`SELECT`; `AUTHORIZE`←`AUTHORIZE`; `EXECUTE`←`EXECUTE`; `OBSERVE_RESULT`←`OBSERVE_RESULT`,`REFLECT`; `UPDATE_STATE`←`UPDATE`; `EVALUATE_PROGRESS`←`DECIDE`,`DELEGATE`. Every fine state maps to exactly one coarse state and every coarse state has at least one fine preimage.

The former `VALIDATE` branch of `EVALUATE_PROGRESS` is folded into `DECIDE` and withdrawn as a cycle branch. Validation is owned by the completion evaluator and the evidence gates; a validated goal leaves the cycle through `DECIDE terminate -> COMPLETED`, never through a separate validation transition. The remaining coarse branches are the coarse view of the §71.4 `DECIDE` edges, and the §71.4 `branch` edge projects onto `PLAN` through `SPECULATE`.

**Rationale:** Two closed, mandatory state machines described the same object, with five names shared out of nine and thirteen, and the two durable records that observe the cycle bound to opposite sides — `LoopHeartbeat.stateEntered` to §52.2 and `AgentLoopRecord.state` to §71.4. Nothing mapped between them, so an implementing agent had to choose a machine or invent a mapping. An isomorphism was impossible: `HYPOTHESIZE`, `STRATEGIZE`, `REFLECT`, and `SPECULATE` have no §52.2 counterpart, and §52.2's branch set had no branch or speculate path at all, while §66.6 requires discriminating tests for open hypotheses, §80.4.1 makes strategy selection normative, and §88 provides speculative branching. A projection rather than an isomorphism resolves this without discarding either surface: the fine machine keeps full expressive power and remains authoritative for transitions, while the coarse vocabulary stays small enough for the supervisor's liveness scan and keeps `LoopHeartbeat` unchanged. Technical architecture owns the machine because ADR-220 assigns implementation architecture, protocols, and module boundaries to the Technical Architecture; a cycle state machine is implementation architecture. This follows the same discipline build spec §33.2 already applies to `TaskExecutionState`, `ProductLifecycleState`, kernel cycle outcomes, and completion classifications.

**Consequences:** Technical architecture §71.4 declares itself the canonical cycle machine. Build spec §52.2 restates its nine names as a projection vocabulary, carries the projection table, and loses `VALIDATE`. `LoopHeartbeat.stateEntered` keeps its nine values and gains a statement that they are the build spec §52.2 projection; `AgentLoopRecord.state` keeps the thirteen technical architecture §71.4 values and gains the reciprocal statement. Build spec §29.4 now attributes heartbeats to technical architecture §71.4 transitions carrying the coarse projection, rather than to §52.2 transitions. The six terminal cycle outcomes are unchanged and remain neither fine nor coarse cycle states. The contract-graph verifier gains a cycle-projection closure rule with proving mutations. No new state, schema field, authority, contract, clause, milestone, or budget is introduced, and no existing state is renamed.

**Reversal trigger:** Runtime evidence that the coarse projection loses information the supervisor needs — for example a hung loop whose last coarse state cannot distinguish two materially different fine states for recovery purposes. The repair is to refine the projection or the heartbeat, never to reintroduce a second transition authority.

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`

**Locked surfaces:** technical architecture §71.4 cycle state machine; build spec §52.2 coarse projection vocabulary and projection table; `LoopHeartbeat.stateEntered` (nirman-schemas.md §1.78); `AgentLoopRecord.state` (nirman-schemas.md §2.42); build spec §29.4 heartbeat attribution.
---

## ADR-231: Exhaustiveness claims are scoped and machine-checked — §80.8 and §80.6 withdraw unqualified reach

**Status:** Accepted · **Supersedes:** none · **Amended by:** none

**Decision:** A completeness claim of the form "everything of kind X is defined here" MUST state the scope it covers, and MUST be backed by a verifier rule that recomputes the claim rather than trusting it. Two such claims are withdrawn and restated. Build spec §80.8 no longer says that every system prompt used by the runtime is defined there; it says that every template the section provides is defined there, and it enumerates the prompt classes the runtime is required to hold — coordinator, worker, skill, deliberation, and review, from build spec §69.2 and technical architecture §73.1, plus the fixed release-evaluation prompt set of development plan §16.3. The coordinator prompt is fully derived (§80.8.1); the worker, skill, deliberation, and review prompts remain owner-pending. Build spec §80.6 no longer says "every test fixture referenced in the specification"; it says "every test fixture referenced in the build spec", and attributes `FIX-DEL-01`–`FIX-DEL-07` to milestones §M95, where they are already normatively defined.

Nirman uses a chat-first request model. The user describes the Android application in natural language; the runtime normalizes that request into requirements and constructs internal model instructions as implementation artifacts composed from role instructions, the `IntentSynthesisPromptContract`, policy constraints, retrieved context, task state, evidence, and provider/model requirements. Nirman has no user-facing prompt-template, prompt-library, prompt-authoring, or prompt-selection product layer, and the original user request is preserved as task provenance (`AgentTask.userRequest`) rather than treated as a prompt-template object or as the assembled provider instruction. The eight `FIX-PROG-*` prompts are frozen evaluation fixtures, not user-facing templates, and are separate from the runtime's internal model-instruction surface.

**Rationale:** §80.10's coverage figure had the same defect and was fixed by the same method: the claim was true of a narrower unit than the words said, and nothing recomputed it, so the gap was invisible. §80.8 is the more serious instance. The prompt contract makes conformance mandatory for five classes of prompt, and §80.8 supplies five templates by role — planning, code generation, validation, repair, context compaction — with no mapping between the two sets. Nothing in the corpus states that the planning template is the coordinator prompt, or that any template serves the worker, skill, deliberation, or review class. An agent told "every system prompt used by the runtime is defined here" would have concluded the surface was closed and composed the missing prompts itself, which §80.1 rule 5 forbids. The §80.6 claim was benign by comparison: every fixture the build spec references is defined in §80.6, so the requirement was met, but the wording claimed seven more fixtures than the section contains, and an agent auditing it would have searched for definitions that do not exist there. Scoping both claims and computing both is cheaper than either failure.

**Consequences:** Build spec §80.8 gains a prompt-class table with a row per contract class and an owner-pending record; §80.6 gains a scope note naming milestones §M95; §80.9 criteria 5 and 8 are annotated so neither is read as met corpus-wide; §80.10 gains a paragraph limiting its "no owner-pending" statement to the §80.2 table, so it cannot be read as contradicting §80.8. The contract-graph verifier gains a `§80.8 prompt-class coverage` rule that parses the class list out of the contract sentences in build spec §69.2 and technical architecture §73.1 — so adding a class to either contract without a §80.8 row fails certification — and a `§80.6 fixture scope` rule that requires every fixture identifier used outside §80.6 to be either defined there or attributed there to another location. Five proving mutations cover both rules. No prompt template is invented, no new schema field, authority, contract, clause, milestone, or budget is introduced, and no fixture definition moves.

**Reversal trigger:** Owner provision of the coordinator, worker, skill, deliberation, and review prompt templates, and of the fixed release-evaluation prompt set. The repair is to add them as §80.8 subsections and mark the rows as templated, not to widen the §80.8 claim back to the whole runtime prompt surface.

**Locks:** `CONTRACT.RUNTIME.PROMPT_CONTRACT`, `CONTRACT.RUNTIME.AGENT_BUILDABILITY`

**Locked surfaces:** build spec §80.8 prompt-class table and owner-pending record; build spec §80.6 scope note; build spec §80.9 criteria 5 and 8; build spec §80.10 owner-pending scope paragraph.

---

## ADR-232: Orchestration wiring is a closed-world contract

**Status:** Accepted · **Supersedes:** none · **Amended by:** none

**Decision:** The autonomous runtime has one canonical causal wiring graph. Every cross-component execution boundary is explicitly represented by exactly one `IntegrationBoundaryContract` (static definition) and every runtime traversal is represented by exactly one `OrchestrationWiringMatrix` (runtime record with unique `wiringId`). No undocumented side channel, implicit adapter, second authority, or direct worker/component edge is permitted. The supervisor validates every boundary before execution and the matrix is durable in the supervisor ledger, rebuilt/reconciled after restart.

**Rationale:** The architecture has many orchestration-capable components but their exact ownership boundaries and handoff choreography must form one deterministic causal pipeline. Without a closed-world contract, undocumented edges create undefined workers, inconsistent permissions, and impossible registry tests — the exact ambiguity these documents exist to remove.

**Consequences:** Build spec §84 gains the canonical pipeline and boundary rules; technical architecture §74.6 gains the wiring implementation subsection; M124 gains end-to-end pipeline certification; the verifier checks boundary completeness, exactly-one ownership, schema resolution, authority resolution, duplicate behavior, and restart reconstruction. ADR-049 is amended in place.

**Reversal trigger:** If an implementation allows an undocumented cross-component edge, a second authority, or a direct worker/component boundary that bypasses the supervisor-side boundary validation, this ADR is reversed.

**Locks:** `CONTRACT.RUNTIME.INTEGRATION_BOUNDARY`, `CONTRACT.RUNTIME.AUTHORITY`

**Locked surfaces:** build spec §84 Orchestration Wiring Matrix; technical architecture §74.6; M124 milestone; `OrchestrationWiringMatrix` schema block (§2.98); `IntegrationBoundaryContract` schema block (§1.36).

---

## ADR-233: Intelligence services for closed-loop Android engineering

**Status:** Accepted · **Supersedes:** none · **Amended by:** none

**Decision:** Nirman will implement three intelligence services that transform raw runtime data into actionable analysis:

1.  **ScreenGraph Analysis Service (§62.2)** - Computes reachability, identifies dead ends, suggests targeted tests
2.  **Requirement Coverage Service (§56.6)** - Maps requirements to scenarios/evidence, computes unproven gaps
3.  **Project Memory Learning Service (§31.3)** - Extracts cross-revision patterns, prevents recurring failures

**Rationale:** The existing runtime collects rich data (ScreenGraph, Episodes, Requirements) but doesn't reason about it. These services turn data into intelligence - identifying unreachable states, unverified requirements, and recurring failure patterns - without changing Nirman's authority model or product boundaries.

**Consequences:** Milestone M9 gains ScreenGraph analysis fixtures. M12 gains project memory learning. BS §56 gains requirement coverage gates. TA §62, TA §31 add new service sections. New schemas (`ScreenGraphAnalysisRecord`, `RequirementCoverageReport`, `ProjectMemoryEntry`) are added to SCHEMAS.

**Reversal trigger:** If these services evolve into authority-granting components (e.g., auto-promoting repairs, auto-completing tasks, or auto-blocking requirements), this ADR is reversed.

**Locks:** `CONTRACT.RUNTIME.E2E`, `CONTRACT.RUNTIME.VERIFICATION`, `CONTRACT.RUNTIME.MEMORY`

**Locked surfaces:** BS §56.6; TA §62.2; TA §31.3; SCHEMAS §2.99/2.100/2.101; M9/M12 milestones.

---

## ADR-234: Android Engineering Intelligence Graph

**Status:** Accepted · **Supersedes:** none · **Amended by:** none

**Decision:** Nirman will implement one canonical **Android Engineering Intelligence Graph** that orchestrates existing services into a closed-loop causal model. The graph connects:

```
User Intent → Requirements → Architecture/Technology → Code/Symbols → Runtime Screens/States → Scenarios/Observations → Failures/Hypotheses → Repairs → Evidence → Completion
```

**Rationale:** The existing runtime collects rich data (ScreenGraph, Episodes, Requirements, RepairPatterns, Evidence). What's missing is a unified reasoning layer that answers:

1.  **What is this app supposed to do?** (Requirements → Behavior mapping)
2.  **What is it actually doing?** (Runtime state → Evidence)
3.  **Why is it different?** (Causal surface identification)
4.  **What's the smallest reliable fix?** (Repair experimentation → validation)

**Consequences:**

**1. ScreenGraph becomes a semantic world model (TA §62.2 extension)**
- Each node stores: component roles, state dependencies, lifecycle bindings
- Each edge stores: state transitions, permission effects, persistence effects
- Analysis identifies: unreachable features, dead-end flows, lifecycle hazards

**2. State-space exploration expands beyond BFS (TA §62.1 extension)**
- Empty/loading/error/success states
- Invalid inputs, rotation, process death, permission denial
- Previously unexplored branches (deep links, notifications)
- Test generation from discovered states

**3. Causal surface identification (new service §62.7)**
- Requirement → UI → symbols → dependencies → scenario → evidence
- On failure: identify smallest surface to inspect/repair
- Replace broad "fix the crash" with "repair the lifecycle dependency"

**4. Repair experimentation (TA §30.3 extension)**
- Failure → hypotheses → discriminating probes → candidate repairs → isolated branches → validation → winner
- Learn which repair *caused* improvement, not just that it happened
- Promote repairs through evidence, not just success count

**5. Predictive failure prevention (TA §51.1 extension)**
- TechnologyPlan → risk analysis → proactively test risky surfaces
- Turn FailureModeRegistry from reactive to preventive
- Surface: capability → dependency → API level → permission → lifecycle hazards

**6. Definition of Done becomes proof synthesis (BS §56.6 extension)**
- Before completion: "What behavior proven? What unproven? What evidence?"
- RequirementCoverageReport becomes completion gate
- Unproven requirements → clarification or acceptance risk

**7. Architecture fitness evaluation (new service §62.8)**
- Post-generation: complexity, dependencies, lifecycle coupling, testability
- Propose technology-plan revision, not endless patching
- Continuous feedback loop to requirement synthesis

**Reversal trigger:** If intelligence services become authority-granting (auto-promoting repairs, auto-completing tasks, auto-blocking requirements) or replace deterministic evidence with predictions, this ADR is reversed.

**Locks:** `CONTRACT.RUNTIME.E2E`, `CONTRACT.RUNTIME.VERIFICATION`, `CONTRACT.RUNTIME.MEMORY`, `CONTRACT.RUNTIME.AGENT_BUILDABILITY`

**Locked surfaces:** TA §62.2/62.3/62.7/62.8; TA §30.3; BS §56.6; M9/M12/M58 milestones.

---

## ADR-235: Android Semantic World Model

**Status:** Accepted · **Supersedes:** none · **Amended by:** none

**Decision:** Nirman will implement one canonical `AndroidSemanticState` model that represents application state, lifecycle, and dependencies at a semantic level, beyond screen traversal.

**Decision:** The runtime will implement one canonical `StateSpaceCoverageModel` that defines required state-space dimensions and risk-driven expansion rules.

**Decision:** Nirman will implement one canonical `RequirementToImplementationGraph` that traces requirements to implementation symbols and dependencies.

**Decision:** Nirman will implement one canonical `ProofSynthesis` output that answers, before completion, what is proven, unproven, blocked, and eligible for completion.

**Rationale:** ScreenGraph, Repository Graph, Requirement Coverage, and Evidence services collect data but don't represent a unified application state model or causal trace from requirement to implementation. These four components make Nirman's Android engineering intelligence complete.

**Consequences:**

**1. AndroidSemanticState schema (SCHEMAS §2.102)**
- Screen → component → semantic role → current UI state → available actions
- Resulting state → persisted effect → lifecycle dependency → permission dependency
- Each ScreenGraph node references an AndroidSemanticState snapshot

**2. StateSpaceCoverageModel schema (SCHEMAS §2.103)**
- Required dimensions: empty/loading/error/success, invalid input, process death, config change, background/foreground, permission denial, offline/online, deep-link entry, migration states
- Coverage matrix tracks which dimensions have been exercised per requirement
- Risk-driven expansion: when a requirement touches a dimension (e.g., camera + rotation), expand testing automatically

**3. RequirementToImplementationGraph schema (SCHEMAS §2.104)**
- Requirement → behavior contract → UI state transition → implementation symbols → dependencies → scenario → observed state → evidence → artifact
- Causal surface identification: on failure, the smallest responsible surface

**4. ProofSynthesis schema (SCHEMAS §2.105)**
- Output: what is proven, unproven, blocked, and eligible for completion
- Linked to RequirementCoverageService and TaskResult.frontierDelta

**Reversal trigger:** If any of these four components (§2.102/2.103/2.104/2.105) become authority-granting (auto-completing tasks, auto-blocking requirements, auto-promoting repairs) or replace deterministic evidence with predictions, this ADR is reversed.

**Locks:** `CONTRACT.RUNTIME.E2E`, `CONTRACT.RUNTIME.VERIFICATION`, `CONTRACT.RUNTIME.INTEGRATION_BOUNDARY`

**Locked surfaces:** SCHEMAS §2.102/2.103/2.104/2.105; TA §62.2/62.5; BS §56.6; M9/M12/M58/M90 milestones.

---

## ADR-236: Evidence-driven performance intelligence for Windows preview and the Rust control plane

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.PREVIEW_SYNC`, `CONTRACT.RUNTIME.RESOURCE_INTEGRITY`, `CONTRACT.RUNTIME.PROFILING`
**Amends:** ADR-076, ADR-078, ADR-153, ADR-195, ADR-218

**Decision:** Nirman will optimize Android rendering and autonomous control-plane execution through measured, revision-bound performance intelligence rather than fixed product-level performance promises.

Preview performance MUST retain the canonical supervisor-owned RenderTransport, stamped frame identity, single PreviewProjectionReducer, 30 FPS shared-memory baseline, DROP_OLDEST backpressure, GPU/SwiftShader selection, and WebRTC_LOOPBACK as an optional transport upgrade. The runtime MUST measure frame capture, transport, render, age, dropped-frame, freeze, blank-surface, and presentation-path observations and feed only deterministic recovery, diagnostics, transport selection, or resource adaptation.

Control-plane performance MUST use existing fair-share scheduling, resource-aware concurrency, LoopHeartbeat liveness, RecoveryAuthority, ResourceIntegrityAuthority, ResourceProfile history, and evidence-driven continuation. Historical measurements MAY improve routing, concurrency, cache decisions, validation scheduling, and recovery strategy, but MUST NOT grant authority, weaken safety, bypass evidence, or create AI token/request/cost/duration budgets.

No fixed FPS, latency, recovery-time, scheduler-tick, or provider-response target is a product guarantee unless a named fixture establishes it on the declared Windows hardware/profile.

Performance degradation MUST be classified separately from functional correctness and MUST remain observable and recoverable.

**Rationale:** Nirman needs a faster preview and more capable control plane, but optimization cannot weaken truth, evidence, or authority. Measured degradation is more useful than arbitrary targets.

**Consequences:** M90, M108, M109, and M111 gain performance-intelligence acceptance coverage. Existing schemas are extended only where a missing observation cannot be derived from current records.

**Reversal trigger:** Runtime evidence shows that measured adaptive behavior causes unstable scheduling, preview truth violations, starvation, or materially worse recovery/reproducibility than the pre-optimization baseline.

**Locked surfaces:** TA §10.7/§10.8; TA §7.2; BS §71/§72; M90/M108/M109/M111 milestones.

---

## ADR-237: Adopt the Apache License 2.0 for the Nirman repository

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.INVARIANTS`

**Decision:** The Nirman repository — specification corpus, documentation verifier and conformance harness, skills, tooling, and all future implementation source — is licensed under the Apache License 2.0. The canonical license text lives in the repository-root `LICENSE` file; its appendix notice names the copyright holder, pavan53732. The grant satisfies the build spec §1.5 source-access invariant: full source code is available and users may build, modify, and redistribute, including commercially, under the license terms. Apache-2.0 is a copyright license, not a usage restriction: it introduces no account, subscription, license fee, or hosted-platform dependency, so the ADR-205 invariants are untouched and remain binding.

**Rationale:** Build spec §1.5 promises source access "per the eventual license" (ADR-205), but a public repository without a license file defaults to all-rights-reserved, contradicting the stated intent that users may build, modify, and redistribute. The decision was taken before implementation (M0) invites contribution. Apache-2.0 was selected over MIT for its explicit patent grant, trademark clause, and defined contribution terms — protections that matter for an AI-assisted development tool. Dual MIT OR Apache-2.0 licensing was considered and declined: it doubles the boilerplate every contributor and consumer must reason about for protection Apache-2.0 already provides alone.

**Consequences:** The repository root carries a `LICENSE` file (not a Markdown document, so the ADR-220 ten-file root set is unaffected); the README's license section states the license as an explanatory pointer, and the build spec §1.5 "eventual license" clause is now fulfilled. No other canonical document changes; no contract, schema, capability, milestone, or capability status changes. The license covers the repository's current contents and, unless a superseding decision states otherwise, the implementation source that M0 and later milestones add. Externally provisioned components that Nirman downloads but never bundles, forks, or redistributes — the JDK, Android SDK components, the Google Android Emulator, system images, and Gradle (ADR-221) — and user-configured AI provider services keep their own licenses; nothing in this record licenses, sublicenses, or redistributes them.

**Reversal trigger:** A legal, product, or compliance requirement incompatible with Apache-2.0's patent grant or contribution terms — for example, a decision to distribute a component that cannot accept the grant — recorded as a superseding ADR that names the replacement license and migrates the `LICENSE` file, the README section, and this record in one coherent change.

**Locked surfaces:** BS §1.5.

---

## ADR-238: English-only 1.0 user interface and the binding accessibility contract

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.INVARIANTS`

**Decision:** The 1.0 Nirman user interface is authored in English only. Every user-facing string Nirman.exe itself renders — the §18 screen contracts, the Action Center cards of §4.6, notification surfaces, evidence and recovery presentation, and error messaging — is written once, in English, and is not localized, translated, or locale-switchable in the 1.0 release. Model-directed content is outside this decision: the user converses with the model in any language the provider serves, and generated applications keep whatever localization their own manifests declare. In exchange for deferring localization, accessibility is binding, not aspirational: the §13.1 accessibility contract — keyboard operability for every §18 screen and every Action Center card, UI Automation name, role, and state for every interactive control, screen-reader-completable chat, preview, evidence, and approval flows, the §13.1 contrast floor, Windows high-contrast theme support, reduced-motion support, always-visible focus, and no color-only status — MUST hold at the 1.0 exit gate, and no milestone acceptance trades it away. This record governs UI language and Nirman's own accessibility only; `CONTRACT.RUNTIME.LOCALIZATION` is the regression-localization contract of ADR-147 and keeps its meaning unchanged.

**Rationale:** Localizing the 1.0 UI would multiply an unstable string surface — screens, policy-decision cards, evidence states, recovery language — across languages before any of it settles, and every accessibility repair would have to land once per language. A single authored English surface makes §13.1 testable and enforceable once. Deferring localization is reversible; deferring accessibility is not, because retrofitting keyboard operability and screen-reader semantics after the fact has failed reliably in comparable desktop products. The two decisions are therefore bound: localization waits, accessibility does not.

**Consequences:** BS §13 gains a UI-language requirement row and the §13.1 accessibility contract, and its Accessibility row now points at §13.1 instead of restating a weaker summary; M1 work item 6 cites §13.1 so the shell is accessible from its first screens rather than retrofitted. Keyboard and screen-reader coverage become acceptance criteria that the 1.0 exit gate can fail on. No schema, contract identity, capability, or milestone status changes.

**Reversal trigger:** A 1.x product decision to localize the user interface, recorded as a superseding ADR that names the launch languages, migrates every §18 screen contract and §13.1 clause to the localized-string model, and re-establishes the accessibility contract per language in the same change; or tooling evidence that a §13.1 clause is unachievable on the declared Windows platforms, which reverses this record together with §13.1.

**Locked surfaces:** BS §13/§13.1; BS §4; BS §18; M1 milestone.

---

## ADR-239: User-initiated MSIX updates; the application never updates itself

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.INVARIANTS`

**Decision:** Nirman ships as an MSIX package (BS §51.1), and update delivery is user-initiated only. The sole update path is a Check for updates action on the Settings screen (§18) that hands off to the Windows App Installer flow; the application never checks, downloads, stages, or installs updates on its own, and no background service, startup task, or scheduled trigger performs update work. Applying an update is an explicit user lifecycle command with the same standing as a user-initiated shutdown: active sessions checkpoint first, workers cancel cooperatively through the supervisor, the supervisor exits cleanly, and reopening the application resumes from durable state (§77). Nothing in this record changes the packaging decision itself: MSIX remains the packaging baseline of §51.1, and the optional MSI packaging path is unaffected.

**Rationale:** An autonomous agent that modifies developer workspaces must never mutate its own executable without an explicit instruction. A self-updating agent undermines reproducibility — a task started on one binary would continue on another — risks breaking an in-flight autonomous cycle, and takes a decision that belongs to the owner, not the tool. Windows App Installer already provides the trusted, signed, user-consented flow for MSIX updates, so reusing it keeps Nirman out of the update-implementation business entirely. The lifecycle cost is real but bounded: updates happen when the owner says so, and the §77 background-continuity contract already guarantees that a checkpointed, cooperatively drained, cleanly exited session resumes on reopen.

**Consequences:** BS §51.1 gains an Update flow row naming the user-initiated path and the never-automatic rule; the §18 Settings screen contract gains the Check for updates bullet; the §13.1 accessibility contract applies to the update surfaces like any other screen. No schema, contract identity, capability, or milestone status changes.

**Reversal trigger:** A product decision to distribute outside MSIX, or tooling evidence that Windows App Installer cannot serve the declared update path on the supported Windows builds — recorded as a superseding ADR that names the replacement mechanism and restates, or deliberately changes, the never-automatic rule and the user-lifecycle-command semantics of applying an update.

**Locked surfaces:** BS §51.1; BS §18; BS §77.

---

## ADR-240: Evidence-strengthened autonomous Android verification

**Status:** Accepted
**Locks:** `CONTRACT.RUNTIME.E2E`, `CONTRACT.RUNTIME.VERIFICATION`

**Decision:** Nirman adopts the following evidence-strengthened verification contract:

- Same-failing-scenario replay after repair is mandatory;
- Differential regression (rerunning previously passing scenarios) is mandatory;
- State-transition coverage across five dimensions (behavioral correctness, state-transition coverage, resilience correctness, regression safety, negative proof) is mandatory;
- Metamorphic/invariant verification (persistence-after-restart, rotation/state preservation, offline/online convergence, idempotent actions, repair-without-regression) is mandatory;
- Deterministic/flaky classification of scenario runs is mandatory;
- Negative proof (invalid/stale/contradictory/missing/mismatched evidence must prevent completion) is mandatory;
- Fault-injection certification (permission denial, process death, configuration change, network loss, UI/runtime faults, persistence faults) is mandatory;
- No completion from a single happy-path scenario when applicable dimensions exist.

**Rationale:** The original E2E contract (§56) established stateful verification but allowed completion on a single happy-path scenario. This creates false-positive completion when requirements have state-transition, failure, persistence, permission, lifecycle, or recovery dimensions. The strengthened contract ensures that verification actually tests resilience, regression safety, and evidence integrity.

**Consequences:** Build spec §56.7, §57.6, §80.6.9; technical architecture §62.1, §64.6; schemas §1.20, §2.103, §2.103.1. M80 fixture already injects dependency/provider/stale-worker/emulator/requirement/validation failures, so this extends rather than duplicates.

**Reversal trigger:** A product decision to accept completion from single happy-path scenarios, or a demonstrated inability to execute the strengthened verification without unacceptable runtime overhead (requiring a superseding ADR that proposes an alternative strength-preserving strategy).

**Locked surfaces:** BS §56.2, §56.7, §57.6, §80.6.9; TA §62.1, §64.6; SCHEMAS §1.20, §2.103, §2.103.1.

---

## ADR-241: The canonical schema registry is closed over field blocks and declared prose-defined identities

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.EVIDENCE`

**Status:** Accepted

**Decision:** `CanonicalSchemaRegistry` membership is machine-checkable. A name is registered if and only if it (a) owns a fenced field-list block in `nirman-schemas.md`, or (b) is enumerated in the §3.1 prose-defined identity list with its defining section. The §67.11 defect rule is amended accordingly: a registered name with neither a block nor an enumeration entry is a structure defect, and an enumeration entry whose identity gains a field block must be removed in the same change. The twenty-six identities registered without blocks are enumerated at §3.1 rather than rewritten as invented field blocks.

**Rationale:** The registry grew by ADR accretion while §67.11 already declared a block-less registration a defect; twenty-six names satisfied neither side and the verifier could not see the contradiction. Authoring retroactive field blocks for prose-defined normative identities would fabricate authority (build spec §67.12's no-hallucination discipline); an enumerable declared exception keeps the registry closed without inventing schema content.

**Consequences:** `nirman-schemas.md` §3.1 carries the membership rule and the prose-defined identity enumeration; build spec §67.11 names the new structure-defect classes; technical architecture §36.1 defers membership enumeration to §3.1; ADR-189 is amended; the verifier certifies registry closure.

**Reversal trigger:** Any of the twenty-six prose-defined identities acquiring an authoritative field shape at implementation time — the block is then written and the identity leaves the exception list in the same change.

---

## ADR-242: ProjectRevision identity semantics and derived current-tip representation

**Locks:** `CONTRACT.RUNTIME.CONVERSATION_CONTEXT`, `CONTRACT.RUNTIME.AUTHORITY`

**Status:** Accepted

**Amended by ADR-251:** the authoritative committed-transaction event that supplies the current-tip ordering is defined, and a transaction whose committed project-state witness set equals its base witness set terminates without commit and mints nothing; every other statement of this decision survives unchanged.

**Context.** The sealed Continue contract (CLAUSE.CONVERSATION.REVISION_CONSISTENT_CONTINUE; BS §82.1)
resolves `expectedProjectRevision` against `Project.currentRevision`, and the triple revision invariant
(BS §82.1; TA §86.5) names a `ProjectRevision` register — while the schema registry declared neither the
datum nor its identity. The commit machinery (ADR-160; TA §45.3/§36.5) already produces
`ChangeReportRecord.projectRevisionAfter` as the authoritative committed revision of every committed
ConstructionTransaction, and last-committed selection is well-defined by the authoritative commit-event
sequence order of the append-only EventStore (TA §45.2), over transactions committed under per-project
serialization (TA §45.3; ADR-161).

**Decision:**

1. Canonical semantic identity: `ProjectRevisionId` — opaque, non-content-derived, non-ordered;
   concrete representation is an implementation detail (e.g., random 128-bit/UUID-class). Consumers
   MUST NOT infer recency, ordering, freshness, or authority from the identifier's representation;
   revision freshness is established by the authoritative revision state and commit context.
2. Equality: identity-incarnation equality. Two revisions of identical project state are distinct
   identities (E-opaque).
3. Referent: the committed project-state witness set W = {workspace file tree, toolchain lock,
   dependency snapshot}. The project fingerprint is a detection/input mechanism only; it is neither
   the identity nor the complete semantic witness set and MUST NOT enlarge W.
4. Generation: a new ProjectRevisionId is minted iff the committed project-state witness set at the
   atomic commit boundary differs from the base witness set. No-op commits and aborted or rolled-back
   transactions mint nothing. Preview promotion, signing operations, artifact promotion, and
   AssetManifest/BrandManifest version transitions do not mint a ProjectRevisionId unless they also
   change W.
5. Reversion: a checkpoint restore mints a new ProjectRevisionId iff the committed resulting witness
   set differs from the current one; prior identities are never reused (opaque + no no-op mints).
6. Durability: the identity is stable across process restarts, sessions, compaction, and handoffs.
7. Mint authority: ConstructionTransactionManager is the sole authority permitted to mint a new
   ProjectRevisionId at the atomic project commit boundary; no other component may mint, replace, or
   advance ProjectRevision identity.
8. Representation: `Project.currentRevision` is a logical storage-authority projection equal to the
   `projectRevisionAfter` represented by the latest committed ConstructionTransaction in authoritative
   commit-event sequence order (TA §45.2) for that project. Aborted or rolled-back transactions
   MUST NOT become the projection source. ProjectRevisionId identity ≠ transactionId identity; the
   representation is not part of the identity.
9. Traceability: revision→transaction provenance is carried by `ChangeReportRecord`
   (transactionId + projectRevisionAfter); no dedicated revision-history record is created.

**Rationale:** Declaring `ProjectRevisionId` opaque and witness-set-generated fixes the identity's
semantics without canonizing a mechanism: the commit machinery (ADR-160) remains the sole mint
authority, while the storage-authority projection consumes the already-authoritative
`projectRevisionAfter` of committed transactions instead of inventing a second persistence surface.
Deriving the tip avoids the duplicated-state invariant a `Project.currentRevision` field would create,
and forbidding order-as-authority preserves the corpus's existing law that newest revision is never
authoritative by number alone.

**Consequences:** No new persistence record exists (A rejected) and no denormalized pointer exists
(C₁ rejected). The sealed BS operand is unchanged. The nine existing anchor sites that reference
`Project.currentRevision` become normatively defined by this decision. TaskRevision (D3) is closed by
ADR-248. AssetManifest/BrandManifest registry admission is an independent ADR-241 closure
question (PREP-M1), unaffected by this decision.

**Reversal trigger:** Revisit if (a) the authoritative commit-event sequence (TA §45.2) demonstrably
cannot yield a deterministic latest-committed tip under a legal runtime ordering, or (b) a new state
class enters the project change law — in which case the witness set or representation is amended only
through a superseding ADR.

---

## ADR-243: Plan and interface emission integrity

**Locks:** `CONTRACT.RUNTIME.AGENT_BUILDABILITY`, `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.CONTEXT`

**Status:** Accepted

**Decision:** A swarm plan or interface agreement MUST be complete, revision-bound, and internally consistent before any write-capable worker is launched. `SwarmPlanner` MUST emit the current `taskGraphRevision`, `planRevision`, `projectRevision`, `contextIntegrityHash`, explicit dependency/join semantics, worker assignments, interface agreements, capacity reservations, and integration checkpoints. `InterfaceAgreement` MUST pass a completeness gate before dispatch: every field required by the selected work shape is present or the omission has an explicit `INAPPLICABLE` reason; the agreement is bound to the graph, plan, project revision, and parent task. An active worker whose plan revision is superseded MUST be classified as RETAIN, REBASE, QUIESCE, CANCEL, or REPLACE before it can produce another consequential proposal. No worker may continue consequential work against a superseded plan without an accepted migration outcome.

**Rationale:** Parallel work fails when workers receive a plausible but incomplete interface, or when they continue executing a plan that has already been superseded.

**Consequences:** Plan emission becomes a deterministic pre-dispatch gate. Existing plan-revision machinery remains authoritative; this decision adds the missing active-assignment migration rule and interface completeness proof.

**Reversal trigger:** Evidence that complete interface metadata and explicit active-assignment migration are redundant because an existing authoritative state transition already rejects every stale or incomplete dispatch.

---

## ADR-244: Swarm coordination integrity

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.RESERVATION`, `CONTRACT.RUNTIME.RECONCILIATION`, `CONTRACT.RUNTIME.REASONING`, `CONTRACT.RUNTIME.RESOURCE_INTEGRITY`, `CONTRACT.RUNTIME.TRIGGER`

**Status:** Accepted

**Decision:** Swarm execution remains inside the existing `NirmanSupervisor.exe` control plane. No second supervisor, sandbox, VM, container, or swarm environment is introduced. Coordination integrity is enforced through durable task-graph synchronization, message delivery state, lease fencing, semantic-reservation ordering, handoff consistency, physical admission/backpressure, cancellation propagation, and reconciliation. A worker result is admissible only when its project/plan/context/lease/reservation/evidence bindings remain current. A coordination stall is distinct from process liveness: healthy processes with no frontier reduction, dependency resolution, validated evidence, or revision advancement over the configured coordination-stall window trigger deterministic recovery. SwarmPlanner may use historical validated outcomes as advisory routing input but cannot grant authority or alter evidence requirements.

**Rationale:** The physical worker boundary already exists. The remaining failure surface is stale, conflicting, duplicated, deadlocked, or non-progressing coordination between otherwise healthy workers.

**Consequences:** The supervisor remains the only coordination authority. Existing workers, leases, reservations, blackboard, commit barrier, and recovery ladder are strengthened rather than duplicated.

**Reversal trigger:** Evidence that the existing graph/lease/reservation/reconciliation protocol already detects every stale-result, deadlock, duplicate-delivery, and coordination-stall case required by M125 without additional state.

---

## ADR-245: Long-horizon execution epochs and provider resilience

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.RECONCILIATION`, `CONTRACT.RUNTIME.E2E`, `CONTRACT.RUNTIME.VERIFICATION`

**Status:** Accepted

**Decision:** Long-running execution MAY roll from one durable `ExecutionEpoch` to the next without changing the logical task or losing evidence. Each epoch records the authoritative continuation snapshot, event watermark, active graph revision, active plan revision, open leases, pending durable messages, and unresolved effects. The next epoch is admissible only from the prior sealed epoch. Provider interruption uses the existing operationality/recovery path plus a circuit state of CLOSED → OPEN → HALF_OPEN → CLOSED; an in-flight stream is resumed only when the provider protocol supports resumability, otherwise the logical model step remains durable and is restarted only through idempotent/reconciliation rules. Epoch rollover and provider recovery never count as AI-usage limits and never weaken evidence.

**Rationale:** Multi-hour execution needs bounded replay state and must survive provider interruptions without duplicating logical work.

**Consequences:** History compaction gains a deterministic continuation boundary. Provider failure remains within the existing ModelGateway and RecoveryAuthority ownership.

**Reversal trigger:** Evidence that the current history tiers and provider request/reconciliation state provide replay-equivalent recovery for unbounded runs without epoch rollover.

---

## ADR-246: Durable Coordination Fabric

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.RECONCILIATION`, `CONTRACT.RUNTIME.E2E`, `CONTRACT.RUNTIME.VERIFICATION`

**Status:** Accepted

**Decision:** All logical worker/swarm messaging physically crosses the Supervisor's durable coordination fabric; there is no peer-to-peer worker transport. Delivery and application are distinct states (`deliveryState` vs `processingState`): acknowledgement records receipt; `APPLIED` records a durably committed authoritative transition. Delivery is at-least-once with idempotent authoritative application. Ordering is explicit per coordination stream with hold/no-op/reconciliation semantics, never a global serialization. `CANCEL`, `FENCE`, `REPLACE`, `PLAN_SUPERSEDED`, `RECONCILE`, and `RECOVER` cross a reserved-capacity control lane, not merely a higher priority. Reconnections reconcile from durable mailbox/order watermarks. The enforceable contract lives in build spec §26.2, technical architecture §57.11.2/§58.11.2/§58.11.3, and `nirman-schemas.md` §1.13/§2.90/§2.119.

**Rationale:** Long-horizon, high-fan-out orchestration must survive transport and process failure through durable history and replay/retry rather than trusting a worker process to stay alive; receipt semantics alone conflate delivery with authoritative application.

**Consequences:** No new authority, executable, or transport is introduced; fabric evaluation remains inside the existing Supervisor control plane. Transport QoS text of §57.11 remains valid but is no longer the control guarantee.

**Reversal trigger:** Evidence that transport-state acknowledgement plus epoch pending-ID records provide replay-equivalent recovery for all delivery boundaries without an application state or control lane.

---

## ADR-247: Asynchronous waiting, durable join barriers, and the livelock ladder

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.RECONCILIATION`

**Status:** Accepted

**Decision:** No synchronous agent-to-agent waiting exists. Every cross-worker wait is a durable `AwaitCondition` (predicate, owner, cancellation lineage, wake condition); the Supervisor wakes the waiter only when the predicate is satisfiable. Fan-in state is a durable `JoinBarrierState` (expected/completed/failed children, accepted results, quorum count, join revision, join state); a parent wakes only when its join contract becomes satisfiable. Coordination progress monitoring detects repeated-state livelocks, not only stalls, and routes them through the recovery ladder REPLAN → REPARTITION → SERIALIZE → REPLACE → BACKTRACK → ESCALATE. The enforceable contract lives in technical architecture §58.5.1/§58.11.1/§58.13 and `nirman-schemas.md` §2.118/§2.120/§2.121.

**Rationale:** Synchronous wait chains are the leading source of orchestration deadlocks; implicit join state loses wake conditions across restart; stall-only detection cannot catch agents looping on near-identical coordination messages.

**Consequences:** Await and join evaluation are Supervisor control-plane responsibilities, not new components or authorities (no §57.12 rows). Cancellation and supersession wake awaiters deterministically with their reason.

**Reversal trigger:** Evidence that synchronous waits with cancellation propagation plus stall-only monitoring meet the no-deadlock and no-infinite-loop requirements at swarm scale.

---

## ADR-248: TaskRevision identity semantics

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.AGENT_BUILDABILITY`

**Status:** Accepted

**Decision:** `TaskRevision` is the immutable revision identity of a task's authoritative semantic contract — objective/scope, dependencies and dependency-failure semantics, required inputs/outputs/capabilities, validation/acceptance requirements, join semantics, and other contract-defining fields. It is never task lifecycle state, worker attempt or lease, heartbeat or progress, retry count, evidence state, or execution epoch. `taskRevisionId` is opaque and never derives authority or freshness from numeric ordering. `ConstructionTransactionManager` is the sole minter: a committed task-contract mutation atomically advances the applicable `TaskGraph.revision` and mints the affected task's new `taskRevisionId`; unaffected tasks retain their existing `TaskRevisionId`. A replan advances only tasks whose contract actually changes; migration classes (REBASE/REPLACE), task-state transitions, heartbeats, retries, evidence updates, lease/handoff, worker replacement, and execution-epoch rollover never advance a TaskRevision. `TaskGraph.revision` (graph-wide snapshot revision) and `TaskRevisionId` (per-task contract revision) are complementary: WorkerAssignment, InterfaceAgreement, AwaitCondition, and JoinBarrierState bind to both. In Continue, the state machine remains authoritative for the Conversation ↔ Project consistency check; TaskRevision is an additional task-lineage consistency check whose mismatch enters reconciliation/replan for the affected task and is never itself a USER_REQUIRED verdict. The durable `task_revisions` row carries provenance (`taskRevisionId`, `taskId`, `parentTaskRevisionId?`, `graphRevision`, `createdByTransactionId`, `createdAt`, `contractFingerprint`) as storage ground truth; per ADR-242 semantics the row is representation, not the semantic identity. This closes D3.

**Rationale:** TaskRevision is a named leg of the triple revision invariant and now has real coordination consumers (revision-bound assignments, messages, await conditions, and join barriers); leaving its identity open was a contract defect.

**Consequences:** No new authority, no new ContractId, and no new §57.12 rows. `task_revisions` remains owned by ConstructionTransactionManager; the CanonicalSchemaRegistry (nirman-schemas.md §3.1) admits the §2.122 field block in the same change.

**Reversal trigger:** Evidence that task-lineage consistency at graph-revision granularity alone, with no per-task contract revision, satisfies Continue reconciliation and revision-bound coordination without a TaskRevision identity.

---

## ADR-249: Dependency-aware premise invalidation and active-work quarantine

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.RECONCILIATION`, `CONTRACT.RUNTIME.AGENT_BUILDABILITY`

**Status:** Accepted

**Decision:** A falsified premise must become durable authoritative state and propagate to every currently dependent active assignment; no worker may continue consequential work until that dependency is revalidated or its plan/work is reconciled. The pipeline is evidence proposal → authoritative admission → invalidation record → dependency propagation → active-assignment marking → quarantine → revalidation OR replan/migrate, running through the existing kernel authority path of technical architecture §58.12 (UncertaintyRegistry `CONTRADICTED`/`BLOCKED`, ContradictionDetector, PlanCompiler/Replanner, PlanAssignmentMigrator). Active assignments carry an independent premise-validity dimension (`assignmentValidity: CURRENT | INVALIDATED | REVALIDATION_REQUIRED` + `invalidatedByRecordId`), never overloading lifecycle status or lease/fencing state. Output quarantine is the default (`quarantinedEvidenceIds`, `quarantinedArtifactIds`); compatibility may bypass replan only when the existing dependency graph proves independence (§36.4); discard requires proof that the affected output cannot be safely revalidated. Push + checkpoint/epoch reconciliation are mandatory dual paths: push is notification, the durable `PremiseInvalidationRecord` is authority; notification reuses the reserved-lane `RECONCILE` message with payload discriminator `reconcileReason = PREMISE_INVALIDATION` and `invalidationId`, and the record commits before dispatch.

**Rationale:** The §58.12 machinery detects contradictions and migrates assignments after replanning, but nothing bridged mid-flight fact falsifications to other workers' still-current assignments and outputs; without the bridge a swarm can silently build on a falsified premise.

**Consequences:** No new authority, no new ContractId, no new §57.12 row, and no new control-kind enum. The `premise_invalidations` ledger joins the CanonicalSchemaRegistry-admitted records in the same change.

**Reversal trigger:** Evidence that plan-level supersession plus evidence-dependency invalidation (§36.4) prevents consequential work on falsified premises without assignment-level premise validity and dual-path propagation.

---

## ADR-250: Independent trajectory reassessment

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.AGENT_BUILDABILITY`

**Status:** Accepted

**Decision:** Local task correctness is not global trajectory correctness: a worker can be entirely correct about its assigned task while the swarm converges on an implementation that no longer satisfies the original intent. Trajectory reassessment (technical architecture §72.7.1) evaluates the original intent and accepted requirements against current trajectory evidence and emits an evidence-backed `TrajectoryAssessment` — verdict `TRAJECTORY_ALIGNED` or `TRAJECTORY_DRIFTED`, proposal `CONTINUE`/`REPLAN`/`BRANCH_ALTERNATIVE`, scope `PROJECT`/`TASK`, with `triggerEventId` causal provenance and graph/plan/epoch snapshot bindings. A trajectory assessment may recommend a change in course, but only existing authoritative planning/reconciliation machinery may enact that change: the evaluator cannot edit code, invalidate evidence, veto completion, mint authority, or act as a second completion gate. Triggers are execution-boundary predicates only (`MEANINGFUL_GRAPH_PROGRESS`, `EPOCH_TRANSITION`, `STRATEGY_CHANGE`, `ACCUMULATED_CONTRADICTION`) — never standalone elapsed time — and within one (graphRevision, planRevision, executionEpochId, triggerKind) boundary an assessment is emitted at most once unless a later authoritative event creates a new trigger boundary.

**Rationale:** Pre-authorization critique (§72.7) and premise invalidation (§58.12.1) do not re-ask whether a long-running, locally-green build still serves the original intent; without trajectory-level reassessment, strategy drift is invisible until failure surfaces at completion.

**Consequences:** No new authority, no new ContractId, no new §57.12 row, and no standalone time trigger. The `trajectory_assessments` ledger joins the CanonicalSchemaRegistry-admitted records in the same change; build spec §52.3 remains the normative integration point, not a second authority.

**Reversal trigger:** Evidence that pre-authorization critique plus premise-level invalidation surfaces all strategy drift before consequential wrong-trajectory work, making an independent trajectory assessment redundant.

---

## ADR-251: Committed-transaction commit events and the no-op commit boundary

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.EVIDENCE`

**Amends:** ADR-242

**Status:** Accepted

**Context.** ADR-242 derives the project current tip from "the `projectRevisionAfter` represented by the latest committed `ConstructionTransaction` in authoritative commit-event sequence order (TA §45.2) for that project," and §4 of that decision states that no-op commits mint nothing. Two gaps follow from that text. First, the corpus never states whether a `ConstructionTransaction` whose committed project-state witness set W is identical to its base witness set may reach the committed state at all; `ChangeReportRecord` (SCHEMAS §1.74) carries a non-nullable `projectRevisionAfter`, TA §87.1 requires exactly one record per committed transaction, and BS §83.1 requires that field to equal the owning transaction's committed revision, so an unclassified no-op leaves `projectRevisionAfter` without a defined value. Second, the phrase "authoritative commit-event sequence order" is used by ADR-242 and technical architecture §45.2/§45.3 as the sole selection key for the tip, but the corpus defines only the EventStore's monotonic sequence numbers and its transaction event family; it never defines which event constitutes the authoritative committed-transaction event. This decision closes both gaps and is a new normative law, not a restatement of existing text.

**Decision:**

1. Witness-set commit boundary. A `ConstructionTransaction` may enter the committed state only when its committed project-state witness set W = {workspace file tree, toolchain lock, dependency snapshot} differs from its base witness set; `W_after == W_base` forbids commit. The criterion is a delta in W, never a delta in workspace files alone: a transaction that changes only the toolchain lock or the dependency snapshot has a nonzero W-delta and is equally eligible to commit and mint. A nonzero W-delta is necessary for commit but is not sufficient: the policy, validation, mutation-safety, test, build, preview, and evidence gates of TA §45.3 are evaluated before the atomic boundary, and a transaction that fails any of them rolls back rather than committing.

2. No-op transactions terminate without commit. A `ConstructionTransaction` whose committed project-state witness set is identical to its base witness set is a no-op and MUST terminate without commit at the atomic boundary. It MUST NOT enter the committed `ConstructionTransaction` state, MUST NOT mint a `ProjectRevisionId`, MUST NOT create a committed `construction_transactions` record, and MUST NOT create the `ChangeReportRecord` obligation of TA §87.5. The no-op is classified and recorded as an aborted transaction with its recovery/failure evidence, exactly as TA §87.1 already requires of aborted and rolled-back transactions; no `ChangeReportRecord` obligation is created for it. Consequently no committed transaction ever requires a `projectRevisionAfter` equal to its base revision, and `ChangeReportRecord.projectRevisionAfter` retains its single meaning: the authoritative committed revision of the transaction that produced it.

3. Exactly one committed revision. A committed `ConstructionTransaction` MUST mint exactly one new `ProjectRevisionId`, and its `ChangeReportRecord` MUST carry that same revision as `projectRevisionAfter`, consistent with CLAUSE.CHANGE.EXACTLY_ONE_REPORT (BS §83.1; TA §87.1). `W_after != W_base` is the only condition under which a transaction may become committed.

4. The authoritative committed-transaction event. Each successfully committed `ConstructionTransaction` MUST emit exactly one authoritative committed-transaction event. The event is emitted atomically with the transaction commit, as part of the same durable boundary that makes the parent `ConstructionTransaction` and its `ChangeReportRecord` obligation durable. The event carries an authoritative EventStore sequence number (TA §45.2), and that sequence number is the canonical committed-transaction ordering: the project current tip is the `projectRevisionAfter` of the highest-sequence committed-transaction event whose `projectId` equals the target project. An aborted or rolled-back transaction — including the no-op of clause 2 — MUST emit no committed-transaction event.

5. Project-scoped selection predicate. Resolution of the current tip MUST satisfy `projectId == targetProjectId` AND the event being a committed-transaction event of clause 4. Last-committed selection is never global across projects; it is taken over per-project serialized commits (TA §45.3; ADR-161).

6. Recovery and compaction provenance. Recovery and compaction MUST preserve sufficient committed-transaction provenance — at minimum the committed-transaction event identity and its sequence, and the revision it carried — to reconstruct the latest committed tip for a project without replaying discarded events. Compaction MUST NOT discard the provenance required to resolve `Project.currentRevision`, and `ProjectRevisionId` identity remains stable across compaction as ADR-242 §6 requires.

7. Derived representation unchanged. `Project.currentRevision` remains a logical storage-authority projection, not a persisted `Project` field and not a `nirman-schemas.md` §1.7 member. The number of anchor sites that reference it is a property of the corpus, not of this decision, and is computed by the verifier rather than asserted here.

**Rationale:** The revision model is only mechanically resolvable if the set of transactions eligible to mint a revision is closed and if the ordering key used to select the tip exists. Clause 2 closes the first: rather than inventing a second meaning for `projectRevisionAfter` (a value that was never minted) to serve a category with no consumers, it removes the category from the committed state, which is the form the corpus's mutation-driven transaction model already implies — staging, checks, candidate revision application, evidence collection, and commit-or-rollback have no meaningful output when W is unchanged. Clause 4 closes the second: ADR-242 and TA §45.2 cite an "authoritative commit-event sequence order" that was never defined, which made the derivation non-deterministic. Binding one event per commit, emitted atomically, sequenced by the EventStore, and preserved through compaction makes the tip reconstructible from durable state alone. Clause 5 removes an ambiguity that would otherwise let an implementation select a global latest transaction. No new authority, no new persistence record, and no new ContractId is introduced; `EventStore` already owns the events and `ConstructionTransactionManager` already owns the commit boundary.

**Consequences:** `nirman-technical-architecture.md` §45.2 gains the authoritative committed-transaction event definition of clause 4; §45.3 states the no-op termination of clause 2, the project-scoped predicate of clause 5, and the commit-or-abort boundary of clause 1. ADR-242 §4, §5, and §8 are read together with this decision, which supplies the event definition they presuppose. `nirman-build-spec.md` §83.1 and technical architecture §87.1 are unchanged: the exactly-one obligation continues to apply to committed transactions, and aborted transactions continue to produce no completed change impact report. The verifier locks the normative content of every clause of this decision — clause 1's commit boundary and its necessity-not-sufficiency qualification, clause 2's no-op prohibition set, clause 3's exactly-one mint, clause 4's exactly-one atomic event and the ban on a commit event for an aborted transaction, clause 5's project-scoped predicate, clause 6's minimum recovery and compaction provenance, and clause 7's derived-representation rule — together with the TA §45.2 event payload contract, both amendment pointers, and the §3.1 declaration-validity and anchor-count rules. Removing or weakening any locked sentence is a certification defect, and each has a mutation case that proves the lock fails when it is weakened. M122 `TEST-CHANGE-001` gains the no-op termination and revision-tip reconstruction cases (paragraph M); these are specification fixtures, not runtime evidence, and M122's exit gate remains unevaluated until executable source and fixtures exist.

**Reversal trigger:** Evidence that a legal runtime ordering produces a `ConstructionTransaction` whose committed project-state witness set is unchanged while still carrying authoritative product-state consequences that require a committed record, or evidence that the committed-transaction event of clause 4 cannot be emitted atomically with the commit under a legal crash ordering so that the tip becomes ambiguous.

---

## ADR-252: Permit a bounded Nirman-provisioned local auxiliary decision engine

**Locks:** `CONTRACT.RUNTIME.INVARIANTS`, `CONTRACT.RUNTIME.REASONING`

**Supersedes:** ADR-207

**Superseded by:** ADR-262

**Status:** Superseded

**Decision:** This ADR is fully superseded by ADR-262. Nirman MUST NOT ship, embed, provision, download, load, execute, or expose any local, on-device, self-hosted, or auxiliary AI model runtime for model inference or typed decision generation. All model inference uses the configured external provider path. The local auxiliary decision engine (`convaiinnovations/laya-typed-decisions`), its provisioning, lifecycle, persistence, acceptance profiles, proposals, and M126 milestone are removed. The external provider contract remains cloud-hosted and network-reachable only.

**Rationale:** ADR-262 eliminates the local auxiliary engine to simplify the architecture and remove a separate model artifact/runtime trust boundary without losing any correctness property. The existing deterministic runtime plus external-provider reasoning path is sufficient.

**Consequences:** All LDE contract text removed from BS, TA, Schemas, Milestones, and Glossary. M126 and its fixtures removed. Schema numbers 1.79, 1.80, and 2.129 remain reserved gaps. INDEX.md regenerated.

**Reversal trigger:** none foreseeable.

---
## ADR-253: Canonical construction requirements remain under ConstraintRegistry authority

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.CONVERSATION_CONTEXT`, `CONTRACT.RUNTIME.E2E`, `CONTRACT.RUNTIME.AGENT_BUILDABILITY`

**Status:** Accepted

**Decision:** `ConstraintRegistry` is the sole admission and persistence authority for canonical `ConstructionRequirement` records. It assigns one stable `requirementId` and preserves project/contract applicability with monotonic requirement revision, explicit or inferred origin, source-feature/message/evidence provenance, parent/derivation lineage, acceptance criteria, lifecycle state, and supersession. `AndroidConstructionContract.requirementIds`, `ConversationRequirementIndex.canonicalRequirementId`, requirement-to-implementation traceability, scenarios, evidence, proof, completion, clarification dependencies, and deltas reuse that identity. `ImplicitRequirementMiner` and model workers may propose requirements but cannot admit them or place requirement records inside `FeatureModel`.

**Rationale:** The corpus named `ConstraintRegistry` as the settled-requirement authority but lacked the canonical record and admission boundary. A typed record closes that gap without transferring authority to conversation, feature, or Android-contract projections.

**Consequences:** SCHEMAS §1.81 defines `ConstructionRequirement`; BS §42.1 defines admission and contract-revision rules; TA §59.1 defines persistence and consumers. The untyped `AndroidConstructionContract.inferredRequirements: string[]` is replaced by canonical `requirementIds`. All capability states remain `PLANNED`; these documentation changes are not runtime evidence.

**Reversal trigger:** A later accepted authority decision replaces `ConstraintRegistry` with a single explicitly migrated canonical owner and supplies deterministic identity migration for every consumer.

---

## ADR-254: Durable provider-request provenance and attempt reconciliation

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.CONTEXT_GOVERNANCE`, `CONTRACT.RUNTIME.EVIDENCE`

**Status:** Accepted

**Decision:** The supervisor records one metadata-only `ProviderRequestProvenance` for each logical provider request and one `ProviderRequestAttempt` for each externally issued attempt. Every attempt references its own `ExternalEffectRecord`; uncertain outcomes retain the existing `UNKNOWN → RECONCILING → RESOLVED` authority. `ModelRequest` remains transient, `ModelEvent` owns normalized stream/outcome events, `UsageRecord` owns usage attribution, `ProviderContextEnvelope` owns transmitted-context policy, and `ContextPackage` owns assembled context integrity. Provenance retention is local, project-scoped, and user-controlled; it never stores credentials, sensitive headers, raw private reasoning, excluded content, or unnecessary raw provider payloads.

**Rationale:** Existing request, event, usage, context, and external-effect records did not provide one durable logical-request identity across attempts or a narrowly scoped local provenance retention lifecycle.

**Consequences:** TA §24.4 and §24.6 define logical and attempt lineage, TA §45.2 defines local retention/deletion, TA §57.5 registers the ledger tables, and SCHEMAS §2.130–§2.131 define the records. Retention cannot delete records needed by active work, recovery, unresolved reconciliation, evidence, or usage attribution. Capability states remain `PLANNED` until executable fixtures prove runtime behavior.

**Reversal trigger:** A future accepted record subsumes the same logical-request and attempt lineage without collapsing any existing owner boundary and includes a deterministic migration and retention proof.

---
## ADR-255: Canonical locked decisions remain under ConstraintRegistry authority

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.CONVERSATION_CONTEXT`, `CONTRACT.RUNTIME.MEMORY`, `CONTRACT.RUNTIME.AGENT_BUILDABILITY`

**Status:** Accepted

**Decision:** `ConstraintRegistry` is the sole admission and persistence authority for canonical `LockedDecision` records. It assigns stable `decisionId` values, increments `decisionRevision`, and owns scope, source provenance, lifecycle, invalidation, and supersession. `ConversationDecision` is a proposal envelope and `ConversationDecisionIndex.canonicalDecisionId` is a reference. `MemoryRecord.class = DECISION` is a retrieval projection only. Neither Conversation nor Memory may admit, lock, revise, unlock, invalidate, or supersede a canonical decision.

**Rationale:** The corpus named `ConstraintRegistry` as the settled-decision authority while retaining a conversation record shaped like an authoritative decision and a semantic-memory decision class. Explicit proposal, index, retrieval, and canonical roles prevent competing authority.

**Consequences:** SCHEMAS §1.82 defines `LockedDecision`; BS §42.1 and §82 define authority and proposal boundaries; TA §59.1 and §86.1 define persistence and indexing. Capability states remain `PLANNED`.

**Reversal trigger:** A future accepted authority migration replaces `ConstraintRegistry` and deterministically migrates every canonical decision identity, revision, index, memory projection, and dependent context package.

---

## ADR-256: Requirement-delta invalidation and provider-attempt recovery closure

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.EVIDENCE`, `CONTRACT.RUNTIME.BACKGROUND_CONTINUITY`, `CONTRACT.RUNTIME.CONTEXT_GOVERNANCE`

**Status:** Accepted

**Decision:** A `RequirementDelta` is a proposal against an observed canonical requirement revision. `ConstraintRegistry` alone admits it, rejects stale targets, updates canonical revision/applicability, and returns the admitted identity and revision. Admission invalidates every dependent implementation, scenario, evidence, proof, completion, preview, and artifact projection until revalidation. Provider retries, failovers, cancellations, timeouts, disconnects, background operations, and restart recovery preserve one attempt record and one `ExternalEffectRecord` per issuance; unknown outcomes block retry until reconciliation. Provenance deletion is dependency-gated and tombstoned.

**Rationale:** Stable identities are insufficient unless stale updates are rejected and dependent proof is invalidated. Provider lineage is insufficient unless every uncertain network boundary has deterministic restart and reconciliation behavior.

**Consequences:** SCHEMAS §2.128 and §2.130–§2.131 gain revision, admission, recovery, and retention fields; TA §24.6, §44.3.3, and §45.2 define behavior; M22 and M55 define future executable fixtures. Documentation conformance is not runtime evidence.

**Reversal trigger:** Executable evidence establishes a simpler model that preserves stale-write rejection, complete dependency invalidation, per-attempt external-effect reconciliation, and deletion safety under every legal crash ordering.

## ADR-257: Lock Windows 10/11 x64 builder host and native Android-only generated architectures

**Locks:** `CONTRACT.RUNTIME.SCOPE`, `CONTRACT.RUNTIME.PLATFORM_CAPABILITY`, `CONTRACT.RUNTIME.PROMPT_CONTRACT`, `CONTRACT.RUNTIME.INVARIANTS`

**Status:** Accepted

**Amends:** ADR-210, ADR-221

**Decision:**
1. The Nirman builder host contract is locked strictly to 64-bit Windows 10/11 x64 (`hostArchitecture = X64`). Windows ARM64 is OUT_OF_SCOPE. Host preflight accepts only `hostArchitecture = X64` and stops before toolchain acquisition with a truthful unsupported host result (`HOST_OUT_OF_SCOPE`). Nirman MUST NOT claim build-only, partial, emulated, remote, containerized, WSL, physical-device, or reduced-capability ARM64 support.
2. The generated target application architecture is locked strictly to native Android. Permitted implementation technologies are Kotlin, Java, Android Views, Jetpack Compose, native modules using NDK/CMake, Android Gradle plugins, and Android platform APIs and background services.
3. React Native, Expo, Metro, JavaScript-based hybrid wrappers, Flutter, Cordova, Ionic, and other cross-platform application frameworks are formally retired and declared out of scope. `JavaScriptAndroidAdapter`, mixed native-plus-JavaScript adapters, and `RN_EXPO_FAST_REFRESH` preview mode are removed. Technology resolution selects only among permitted native Android architecture profiles.

**Rationale:**
Retaining partial Windows ARM64 toolchain provisioning created an unfulfillable promise: the Android SDK publishes no Windows ARM64 Android Emulator, so runtime validation on ARM64 was impossible without violating the invariant forbidding substitute emulators, containers, or remote devices. Stopping cleanly at preflight provides an honest boundary. Similarly, retaining React Native, Expo, and Metro runtime branches diluted Nirman's native Android focus, doubled toolchain surface area (Node, package managers, Metro bundler), and contradicted the native Android-only scope.

**Consequences:**
BS §79.17 and TA §49.4 enforce preflight rejection on non-x64 hosts; `ToolchainProvisioningRecord.hostArchitecture` is locked to `X64`. TA §57.12, §73.10, and §73.11 remove `JavaScriptAndroidAdapter`, `healthyMetroExpoRuntime`, and `RN_EXPO_FAST_REFRESH`. SCHEMAS §1.20 and §2.67 remove `RN_EXPO_FAST_REFRESH`. Milestones M22 and M108 parameterize exclusively over native Android fixtures. `README.md` and `AGENTS.md` explicitly reflect these scope boundaries.

**Reversal trigger:**
An explicit, versioned product decision and architecture record expanding Nirman's product boundary to additional host platforms or non-native mobile runtimes, accompanied by complete toolchain provisioning, emulator runtime, and evidence validation specifications; not merely upstream availability of a Windows ARM64 emulator or third-party framework updates.

---

## ADR-258: Deterministic integration fault scenarios and ContractDouble boundary

**Locks:** `CONTRACT.RUNTIME.INTEGRATION_BOUNDARY`, `CONTRACT.RUNTIME.EVIDENCE`

**Status:** Accepted

**Decision:**
1. External service integration boundaries use typed `ContractDoubleScenario` records (SCHEMAS §2.132, TA §74.1) defining deterministic simulation scenarios across 15 closed fault modes: `SUCCESS`, `VALIDATION_ERROR`, `AUTHENTICATION_FAILURE`, `AUTHORIZATION_FAILURE`, `RATE_LIMIT`, `RETRY_AFTER`, `TIMEOUT`, `DISCONNECT_BEFORE_HEADERS`, `DISCONNECT_DURING_BODY`, `MALFORMED_RESPONSE`, `PARTIAL_RESPONSE`, `DUPLICATE_RESPONSE`, `OUT_OF_ORDER_RESPONSE`, `UNKNOWN_SUBMISSION_OUTCOME`, and `SCHEMA_EVOLUTION`.
2. Scenario selection is deterministic, derived from integration characteristics (auth type, read/write, retry safety, idempotency, streaming, pagination, offline requirements, sensitive data, acceptance criteria) with an explicit record of why each fault mode is applicable or excluded.
3. Evidence produced from `ContractDouble` execution is permanently labeled `DOUBLE_BACKED`. `EvidenceAuthority` MUST NEVER count `DOUBLE_BACKED` evidence toward promoting an external integration to `FUNCTIONAL` for a real service.
4. No new virtualization authority is created; `ContractDouble` remains supervisor-hosted under existing integration analysis and evidence authorities.

**Rationale:**
Testing external service integrations solely against happy-path mocks or ad-hoc stubs leaves mobile apps vulnerable to real-world edge cases (network drops, rate limits, schema changes). Formalizing typed scenarios and deterministic fault selection ensures exhaustive integration testing while strictly preventing mock evidence from masquerading as verified real-world operationality.

**Consequences:**
TA §74.1 adds the scenario-selection procedure and `ContractDoubleScenario` projection. SCHEMAS §2.132 defines the schema and registers it in `CanonicalSchemaRegistry`. BS §70 and §76 require fault-mode coverage for integration boundaries. Milestone M31 adds `TEST-INT-DOUBLE-001`.

**Reversal trigger:**
An architectural revision replacing local loopback simulation with an alternative deterministic verification mechanism approved by product and security authorities.

---

## ADR-259: Canonical Android artifact content inspection and evidence binding

**Locks:** `CONTRACT.RUNTIME.INTEGRATION_BOUNDARY`, `CONTRACT.RUNTIME.EVIDENCE`, `CONTRACT.RUNTIME.PLATFORM_CAPABILITY`

**Status:** Accepted

**Decision:**
1. Packaging, preview promotion, and local export delivery require comprehensive structural and content inspection of candidate APK and AAB binaries via `AndroidArtifactInspector`, emitting a canonical `AndroidArtifactInspectionRecord` (SCHEMAS §2.133, TA §74.3).
2. The inspection record binds package coordinates (`packageName`, `versionCode`, `versionName`, `minSdk`, `targetSdk`), cryptographic signing identity (`signingIdentityRef`), digests (`manifestDigest`, `dexDigests`, `resourceTableDigest`), native library inventory (`nativeLibraryInventory`, `abiInventory`), security posture (`permissionInventory`, `exportedComponentInventory`, `debuggable`, `backupPolicy`, `cleartextPolicy`), asset fidelity (`assetManifestComparison`), static secret scan (`embeddedSecretFindings`), unexpected archive entries (`unexpectedEntries`), and SBOM reference (`sbomRef`).
3. `AndroidArtifactInspectionRecord` produces evidence only. It is committed to `EvidenceAuthority` and evaluated by `PreviewPromotionGate` and `ArtifactAuthority`. The inspector does not possess independent promotion authority.
4. Tampered, corrupted, debug-signed release, or secret-leaking artifacts fail inspection (`result: FAIL`) and block promotion and export.

**Rationale:**
Relying solely on build exit codes or file hashes is insufficient to prove artifact correctness and security. Autonomous builders must inspect the internal contents of the compiled archive (manifest, bytecode, resources, native binaries, signatures) before promotion to guarantee conformity to the construction contract and eliminate security vulnerabilities before export.

**Consequences:**
TA §74.3 and BS §78 incorporate mandatory artifact inspection before promotion or deployment. SCHEMAS §2.133 defines `AndroidArtifactInspectionRecord` and adds it to `CanonicalSchemaRegistry`. Milestones M10, M11, and M117 add positive and negative inspection fixtures.

**Reversal trigger:**
A product architecture change replacing container archive inspection with an alternative verified binary attestation standard.

---


## ADR-260: LaunchSession and FrameStamp are canonical schema identities

**Locks:** `CONTRACT.RUNTIME.PREVIEW_SYNC`

**Status:** Accepted

**Decision:**
1. `LaunchSession` is a first-class schema identity whose canonical field list lives in `nirman-schemas.md` §2.136 (owner TA §10.7). It carries no independent status field or lifecycle: launch state is derived from `DeviceTransaction.observationState` and `PreviewRevision.previewAuthorityState`.
2. `FrameStamp` is promoted from the nested §2.89 transport restatement into the canonical field list at `nirman-schemas.md` §2.137 (same owner, same contract) and is volatile transport metadata — never durable evidence, never an event, never a promotion input.
3. The §2.89 nested restatement moves to §2.137 under the single-location rule (ADR-220); the transport block keeps only the `frameStamp` field line.
4. No authority, lifecycle, completion, or promotion semantics change; no new authority is created.

**Rationale:**
The preview runtime chain of build spec §69.4.1 named `LaunchSession` and `FrameStamp` without canonical schema identities, so the `AndroidRuntimeObservation.launchSessionId` binding and the `FrameQualityObservation.frameSequence` equality could not resolve to registered field lists. Registering both as single-location identities makes the chain machine-resolvable while preserving the volatile classification of transport metadata.

**Consequences:**
SCHEMAS §2.136 (12 fields), §2.137 (18 fields), and §3.1; BS §69.4.1 mapping rows including the `LaunchTransactionCommitted` commit mapping; TA §10.7 projection lines and the LaunchSession/FrameStamp binding paragraph — persistence in the §36.5 transaction family, recovery/reconciliation via `DeviceTransaction.observationState` and `ExternalEffectTransaction.reconciliationState`, cancellation and restart under the existing lifecycle and external-effect compensation path, invalidation on a newer `previewRevisionId`, device loss, or artifact-fingerprint mismatch, evidence binding via `launchSessionId` with dependent-evidence invalidation, and M9 plus mutation-battery test ownership. `FrameStamp` must never be treated as durable evidence.

**Reversal trigger:**
A preview architecture change that removes the supervisor-owned render transport, replaces frame identity stamping with a different canonical mechanism, or relocates launch-session identity, persistence, or the launch commit mapping into another canonical owner (device-session or task-lifecycle family), making §2.136, §2.137, the §69.4.1 mapping, and the §10.7 bindings obsolete.

## ADR-261: Kernel cycle DECIDE branch selection criteria

**Status:** Accepted

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.REASONING`

**Amends:** ADR-230

**Decision:** TA §71.4's `DECIDE` state selects its branch by the ordered, first-match-wins criteria table of BS §80.4.6. The table has twenty rows covering every TA §71.4 branch and every TA §71.4 terminal outcome. Every selection records a `CycleDecisionTrace` (SCHEMAS §1.87). Selection is deterministic for equal inputs.

**Rationale:** BS §80.4.1–§80.4.5 specify criteria for five orchestration decisions; the sixth — the cycle's own branch selection — was unspecified, and two implementers reading TA §71.4 alone could build two different cycles. The gap is real and its remedy is a criteria table, not a container section. Every input the criteria draw on already exists in the corpus (`ReflectionRecord`, `EvidenceFrontier`, `RecoveryAttempt`, directives, `Hypothesis`, `TrajectoryAssessment`, `PremiseInvalidationRecord`, `ResourceIntegrityRecord`, `DecisionNode`), so no new infrastructure is required. Terminal rows anchor on the five goal-level terminal conditions of BS §27.10.

**Consequences:**
SCHEMAS §1.87 (16 fields) and §3.1; BS §80.4.6. ADR-230's `DECIDE` state now carries a specified selection rule; the coarse-projection table of BS §52.2 and the `AgentLoopRecord.progress_status` vocabulary are unchanged, because that field carries the §52.2 coarse branch projection by design rather than the fine branch set. Row 1 of the criteria table records user/policy cancellation as a BLOCKED disposition with a `cancelRequested` marker; the cancellation itself remains owned by `LifecycleAuthority` as before, and this ADR does not move it. Six TA §71.4 cycle terminal outcomes map to five BS §27.10 goal-level terminal conditions non-trivially: COMPLETED → condition 1; BLOCKED → condition 5; SAFELY_FAILED → condition 3 or 4 per recorded pressure cause; ESCALATED → condition 3, 4, or 5; and WAITING and RECOVERED end the cycle while the goal continues and carry no §27.10 anchor, discriminated by `CycleDecisionTrace.terminatesGoal`. The mapping is not 1:1 and is recorded here so that no reader assumes it is.

**Reversal trigger:**
Measured behaviour across M94 fixtures shows two runs with identical `CycleDecisionTrace.inputsUsed` selecting different branches, which would make the mechanism non-deterministic and require the criteria to be revised. The reachability obligation of the Decision clause — the twenty rows cover every TA §71.4 branch and every TA §71.4 terminal outcome — and the two-anchor terminal obligation of SCHEMAS §1.87 survive any revision of the rows themselves.

---
## ADR-262: Remove the local auxiliary decision engine

**Locks:** `CONTRACT.RUNTIME.INVARIANTS`, `CONTRACT.RUNTIME.REASONING`

**Status:** Accepted

**Supersedes:** ADR-252

**Decision:**
1. Nirman MUST NOT ship, embed, provision, download, load, execute, or expose any local, on-device, self-hosted, or auxiliary AI model runtime for model inference or typed decision generation.
2. All model inference — including planning, reasoning, coding, vision, embeddings, classification, routing, recovery recommendation, and escalation recommendation — MUST use the configured external provider path through `ProviderProfile` and `ModelGateway`.
3. `SessionProviderMode` describes only the external provider-backed model path. `PLANNING_ONLY` and `OFFLINE` provide no local-model fallback; deterministic local runtime facilities may continue where their own contracts permit.
4. Deterministic decision, recovery, permission, evidence, and completion authorities remain local runtime components, but they are not model runtimes and MUST NOT be implemented by a model.
5. This is a product/architecture prohibition, not a deferred extension point. Reintroducing local model inference would require a new explicit superseding product and architecture decision.

**Rationale:** The local auxiliary engine added a second model lifecycle, supply-chain surface, resource-management path, profile/acceptance machinery, persistence, evidence wiring, and recovery branches without adding a new authority or a correctness property unavailable to the existing deterministic runtime plus external-provider reasoning path. Removing it simplifies the architecture and eliminates a separate model artifact/runtime trust boundary.

**Consequences:** `nirman-build-spec.md` removes the local fast-decision path, local-model bootstrap behavior, local proposal semantics, and local-engine references; `nirman-technical-architecture.md` removes the local engine provisioning/lifecycle, component-registry rows, persistence records, and traversal; `nirman-schemas.md` retires `LocalDecisionProposal`, `LocalDecisionAcceptanceProfile`, and `LocalDecisionEngineProfile` while preserving later schema numbers; `nirman-milestones.md` removes M126 and its constituent evidence; `GLOSSARY.md`, `README.md`, and `AGENTS.md` remove active local-engine references. `TEST-RSN-001` / `EV-RSN-001` remain the reasoning capability test/evidence identities and no longer depend on a local-engine constituent.

**Reversal trigger:** none foreseeable.

---
## ADR-263: Canonical worker coordination contract closure

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.RECONCILIATION`, `CONTRACT.RUNTIME.AGENT_BUILDABILITY`

**Status:** Accepted

**Decision:** Four contracts are closed so that exactly one implementation of worker coordination is possible.

**P1 — Durable delivery and quarantine (build spec §26.2, TA §57.11.2, SCHEMAS §1.13).** Every application-critical `WorkerMessage` MUST identify its owning `TaskNode` through `taskNodeId`. The supervisor resolves `deliveryAttemptPolicy` from that `TaskNode` revision; it MUST NOT infer the policy from worker identity, message type, or task-level recovery policy. Worker-message delivery has durable state `PERSISTED → DISPATCHED → ACKED`, with `REJECTED` and `DEAD_LETTERED` terminal delivery outcomes. A duplicate `messageId` or deduplication key is a no-op only when its immutable payload fingerprint matches; a conflicting duplicate is rejected and quarantined. A message becomes `DEAD_LETTERED` when deserialization/digest verification fails or its TaskNode-identified, node-declared `deliveryAttemptPolicy` is exhausted without `ACKED`. `taskNodeId` is mandatory on every application-critical `WorkerMessage` so the supervisor can resolve the policy from the authoritative `TaskNode` revision. Quarantine is durable state on `WorkerMessage`: `quarantineReason` and `quarantinedAt` are required when quarantined, write-once, and retained outside ordinary message deletion. Late results after a terminal join are stored as non-mutating `WorkerMessage` records with `quarantineReason`/`quarantinedAt` and cannot alter authoritative state.

**P2 — Keyed dependency semantics and graph/node layering (build spec §80.5.4, SCHEMAS §1.58, §1.60).** `TaskGraph.dependencySemantics` is keyed by `toPhase`. Exactly one semantics entry applies to each dependent phase with incoming graph dependencies. `ALL` requires every incoming dependency to satisfy; `ANY` requires one; `QUORUM` requires `quorumCount`. `HARD` makes an unsatisfied dependency blocking, `SOFT` records failure without making it inherently blocking, and `INDEPENDENT` never blocks the dependent phase. `TaskNode.joinPolicy` and `dependencyFailurePolicy` apply only to `TaskNode.dependencies` after the containing phase is admitted. They do not reinterpret graph-level `dependencySemantics`. `OPTIONAL` is a node-level join policy and does not create a graph-level `HARD` dependency. `TaskNode.deliveryAttemptPolicy` governs transport redelivery only. It defaults to 3 and permits 1–8 attempts. Delivery redelivery does not increment `attemptCount` and does not consume `recoveryAttemptPolicy`.

**P3 — The reserved control lane is a closed eleven-kind set (TA §57.11, SCHEMAS §2.90).** The canonical reserved control lane carries exactly eleven control kinds: `HEARTBEAT`, `CANCEL`, `CANCEL_ACK`, `PAUSE`, `RESUME`, `FENCE`, `REPLACE`, `PLAN_SUPERSEDED`, `RECONCILE`, `RECOVER`, `CLOSE`. Every control kind has one direction, one correlation/causation contract, one typed payload shape, and one lifecycle effect. `CANCEL` is supervisor→worker and is acknowledged only by `CANCEL_ACK` worker→supervisor. All other control kinds are supervisor→worker except `HEARTBEAT` and `CANCEL_ACK`. No control kind is peer-to-peer. `PREEMPT` is not a wire kind. `SupervisorPreemptionProtocol` emits `FENCE` with `fenceReason=PREEMPTION`, target `leaseId`, `attemptId`, and cancellation watermark.

**P4 — The three `WorkerConnection` kind enums are the single transport vocabulary.** `workerMessageKinds` is `HELLO | HEARTBEAT | MODEL_CALL | PROPOSAL | CAPABILITY_QUERY | REASONING_ARTIFACT | DELIBERATION_RECORD | CANCEL_ACK | EXIT`; `supervisorMessageKinds` is `WELCOME | CYCLE_INPUT | MODEL_EVENT | PROPOSAL_RESULT | CAPABILITY_ANSWER | DECISION | PAUSE | RESUME | CANCEL | CLOSE | FENCE | REPLACE | PLAN_SUPERSEDED | RECONCILE | RECOVER`; `controlMessageKinds` is the eleven-kind set of P3. No control kind outside `controlMessageKinds` may cross the reserved control lane, and no kind set gains a member without a superseding decision.

**Rationale:** Each of the four was previously describable in more than one way, so two implementers reading the corpus could build two different coordination runtimes. P1 leaves `deliveryAttemptPolicy` indistinguishable from `recoveryAttemptPolicy` and leaves quarantine an unnamed store. P2 leaves `dependencySemantics` unkeyed, so a graph with two dependent phases cannot say which mode applies where, and leaves graph-level and node-level policy free to reinterpret each other. P3 leaves the control lane an open enumeration, and the previous corpus used `PREEMPT` as if it were a wire kind although the preemption protocol actually emits `FENCE`. P4 leaves the supervisor kind set silent on the five fencing/lifecycle kinds that the lane already carries. All four are now single-valued, and none introduces a new authority: ownership remains with the existing lifecycle, policy, recovery, and evidence authorities.

**Consequences:** SCHEMAS §1.13 makes `quarantineReason` and `quarantinedAt` the mandatory, write-once terminal quarantine fields; §1.13 adds `taskNodeId` for policy resolution; §1.58 keys `dependencySemantics` by `toPhase`; §1.60 gains `deliveryAttemptPolicy`; §2.90 states all three canonical kind enums. BS §26.2 states the durable delivery and quarantine contract and binds `deliveryAttemptPolicy` resolution to `taskNodeId`; §80.2 resolves the `WorkerMessage` field count to thirty-five; §80.3 states the explicit nesting-depth default (orchestrator 0, worker 1, diagnostic child 2, probe child 3). BS §80.5.4 states the keyed semantics, the graph/node layering rule, and the node-owned delivery policy. TA §57.11 states the eleven-kind lane, the direction/acknowledgement invariant, and the `PREEMPT`-is-not-a-wire-kind rule, and the channel `0x00` list is the same canonical set. TA §57.11.2 removes the `quarantined_messages` table reference and binds `deliveryAttemptPolicy` to the node. M125 required results 2, 3, and 9 and fixtures `FIX-SWARM-05`, `FIX-SWARM-11`, and `FIX-SWARM-15` are extended to prove P1–P4. `README.md`, `AGENTS.md`, and `nirman-decisions.md` are unchanged: their ownership and precedence rules already establish ADR → BS → TA → milestones.

**Reversal trigger:** Evidence from implementation fixtures demonstrating that one of these contracts cannot be implemented without changing the selected ownership model.

---

## ADR-264: Repository intelligence is structural and deterministic, never embedding-based

**Locks:** `CONTRACT.RUNTIME.CONTEXT`

**Status:** Accepted

**Amends:** ADR-011

**Decision:** Repository and codebase intelligence is served exclusively by deterministic local structure, and no embedding model, vector database, or precomputed embedding of repository source participates in it.

1. Repository retrieval MUST NOT depend on an embedding model, a vector store, or a precomputed semantic embedding of repository source. `EXACT` retrieval MUST be served by a deterministic local index over revision-bound repository source; `STRUCTURAL` retrieval MUST be served by parser-derived symbols, references, imports, and typed dependency relationships.
2. `SEMANTIC` retrieval is retained as a retrieval strategy, and is explicitly **not** vector similarity: it is the conversion of conceptual intent into typed search hypotheses and structural retrieval operations — identifier and synonym expansion, symbol discovery, Repository Semantic Graph traversal (TA §59.2), and advisory ranking. It MUST NOT be defined as vector similarity and MUST NOT create authoritative repository facts.
3. All authoritative mutation evidence MUST resolve to revision-bound deterministic repository artifacts. A ranking score, a similarity score, or a model-generated retrieval hypothesis is advisory ordering only and never becomes evidence, authority, or completion support.
4. Embeddings MUST NOT be a required bootstrap step. Opening a project, indexing it, and searching it MUST NOT require downloading a model, embedding the repository, or building a vector store before work can begin.
5. The provider-configuration embedding surface is removed: `ProviderProfile.embeddingModelId` and `ProviderProfile.rerankerModelId` are deleted (SCHEMAS §1.62), and `embeddings` is removed from `ProviderProfile.capabilities` and from the AI Settings capability-badge set (BS §8.1, TA §24.3, BS §80.2).
6. The deterministic index remains advisory for candidate discovery: repository source is authoritative, index staleness MUST be detectable, and a worker MUST be able to request full file source when index-backed discovery is insufficient. ADR-011's refresh-after-edit and full-file fallback survive unchanged.

**Rationale:** The corpus previously left a plausible path to an embedding pipeline. BS §8.1 offered an "Embedding model ID" described as an optional model used for project retrieval, while BS §43.1 required "full semantic indexing" before high-impact mutation and BS §19.1 named `SEMANTIC` as one of six normative retrieval modes. Read together, those three passages let an implementer build embedding generation, a vector store, and a similarity-scored retrieval path and claim full compliance — while no ADR addressed an embedding or vector index at all, so the question was unaddressed rather than answered. The corpus's own determinism commitments (EXACT source, revision binding, fingerprints, anchors, premises, evidence, dependency completeness, stale-context rejection) make a similarity score the wrong primary representation: it is neither revision-bound nor explainable as evidence, and it would have to be re-verified against source anyway. Symbol and relationship questions — where a symbol is defined, who calls or implements it, which tests cover it, what depends on it — are structural questions, and the corpus already owns the structures that answer them: the language adapters and symbol graph of BS §43 and TA §47, and the Repository Semantic Graph of TA §59.2.

**Consequences:** SCHEMAS §1.62 loses `embeddingModelId` and `rerankerModelId` and drops `embeddings` from the `capabilities` enum; BS §8.1 drops the "Embedding model ID" row and the `embeddings` value from "Enabled capabilities"; TA §24.3 and BS §80.2 state thirteen capability badges rather than fourteen; BS §43.1 replaces "full semantic indexing" with "full structural indexing" and restates ADR-011's refresh-after-edit and full-file fallback as the false-negative rule; TA §19 states the `SEMANTIC`-is-not-vector-similarity rule and the index-is-advisory rule. `CONTRACT.RUNTIME.CONTEXT` is locked because the decision fixes what repository retrieval may be. The two deleted fields are `ProviderProfile` fields owned by BS §80.5.5 under `CONTRACT.RUNTIME.AGENT_BUILDABILITY`; their removal is a consequent schema edit recorded here and is not a change to that contract's decision. No new authority, schema, contract, clause, milestone, or budget is introduced, and no retrieval component is added or renamed: the decision constrains an existing surface rather than creating one. ADR-262's enumeration of model-inference types is historical decision text and is not rewritten; its rule that all inference routes through `ModelGateway` is unaffected, because this decision removes a configured model rather than adding one. ADR-011's repository-map decision and its amended capacity language survive; this ADR amends ADR-011 only by fixing the representation through which the map is retrieved.

**Reversal trigger:** Evidence from implementation fixtures that a required repository question cannot be answered at acceptable latency or precision by the deterministic structural index and the Repository Semantic Graph without a vector representation — in which case an embedding index may be reintroduced only as an explicitly optional, non-authoritative, additive facility that is never required for repository correctness.

---

## ADR-265: The project index is a named, supervisor-owned retrieval substrate

**Locks:** `CONTRACT.RUNTIME.CONTEXT`

**Status:** Accepted

**Amends:** ADR-011, ADR-264

**Decision:** The repository retrieval substrate is the named component `ProjectIndex` (TA §47.6), registered in the TA §57.12 component and authority registry.

1. `ProjectIndex` is the supervisor-owned, local, rebuildable, revision-anchored, incrementally maintained retrieval substrate over the repository. It serves the "project index" of BS §6.5, the "lightweight index" of BS §43.1, and the repository map of BS §23.2.
2. It owns file and path indexing, lexical candidate discovery, the changed-file overlay, revision and fingerprint tracking, incremental refresh on the four BS §6.5 triggers, freshness and stale-region exposure, and advisory ordering of its own results.
3. It holds no authority. It MUST NOT own semantic interpretation, mutation authority, evidence authority, ranking authority, or `ContextPackage` assembly. Its results are advisory candidate discovery under ADR-264 rule 6.
4. No second independent repository index is permitted. `RepositorySemanticGraph` (TA §59.2) is a structural context projection over the same indexed repository and MUST NOT maintain an independent lexical index of its own; `AndroidSymbolGraph` and `ImpactGraph` remain the structural and mutation-impact graphs respectively and are not repository indexes.
5. Ranking of index results is advisory ordering only, is owned by `ProjectIndex`, and is never evidence, authority, or completion support (ADR-264 rule 3). It is the repository-map ranking whose unit tests BS §80.2 requires.
6. Index staleness MUST be detectable, and the incremental update path MUST be proven against a full rebuild on the same revision (BS §80.2).

**Rationale:** ADR-011 established repository-map retrieval and ADR-264 fixed its representation as deterministic and structural, but neither named the physical substrate. The corpus consequently referred to the same object by five unnamed descriptions — "lightweight index" (BS §6.5), "the map manager" (BS §80.2), "the project index" (BS §80.2), "build lightweight index" (TA §47.1), and "repository-map shards" (TA §19) — with no component owning index representation, revision anchoring, incremental refresh, or freshness exposure. A name with no owner cannot be implemented, tested, or certified: BS §80.2 requires the map manager to expose four freshness properties, BS §80.2 requires a unit-tested repository-map ranking, and ADR-223 fails certification for a component name with no definition site. ADR-264's Consequences declined to add a retrieval component because that decision constrained an existing surface; this decision supplies the missing name for the surface it constrained and changes none of its rules.

**Consequences:** TA gains §47.6 as the defining section and one §57.12 registry row; BS §6.5 and BS §43.1 name `ProjectIndex` as the owner of the index they already required; M81's component list gains `ProjectIndex`. `CONTRACT.RUNTIME.CONTEXT` is locked because the decision fixes what the repository retrieval substrate is. ADR-264's substantive rules survive unchanged: no embedding model, vector store, or precomputed embedding participates in repository intelligence; `SEMANTIC` is not vector similarity; ranking is advisory; the index is advisory for candidate discovery. This ADR adds no authority, no schema, no contract, no clause, no budget, and no new retrieval mode: the six normative modes of BS §19.1 are unchanged, and lexical candidate discovery is a substrate operation under ADR-264 rule 6, not a seventh mode. `ProjectIndex` is a component, not an authority, and creates no second authority.

**Reversal trigger:** Evidence from implementation fixtures that the single-index rule cannot be implemented without either a second authoritative index or an unacceptable coupling between lexical discovery and structural projection — in which case the substrate may be partitioned only by adding explicit, non-authoritative partitions of `ProjectIndex` rather than a second competing index.

---

## ADR-266: Symbol identity and the signature hash

**Locks:** `CONTRACT.RUNTIME.CONTEXT`, `CONTRACT.RUNTIME.SCOPE`

**Status:** Accepted

**Amends:** ADR-011

**Decision:** BS §43.2 requires `MutationBroker` to compare a patch's `premises` — "the symbol identities and signature hashes" — against the current project revision, and to reject a mismatch as `PREMISE_MISMATCH`. Neither *symbol identity* nor *signature hash* was defined anywhere in the corpus, so that comparison had no implementable meaning. This decision fixes both.

1. A **symbol identity** is the tuple `(symbolId, declarationKind, qualifiedName)`, minted by the language adapter when it parses the declaring file. `symbolId` is stable for the same declaration across revisions of the same project and MUST NOT be reused for a different declaration.
2. A **signature hash** is a deterministic content hash over the symbol's **canonical declaration signature**: declaration kind, qualified name, visibility, parameter types and names, return type, type parameters, and declared annotations. It is deliberately **not** a hash of the body, the formatting, the comments, or the byte offset.
3. `premises` is a list of `(symbolId, declarationKind, qualifiedName, signatureHash, observedFidelity)` entries, each recorded at the `STRUCTURAL` or `EXACT` fidelity at which it was observed in the originating package.
4. The comparison is exact and set-based. `PREMISE_MISMATCH` is produced when a `symbolId` does not resolve at the current revision, when `declarationKind` or `qualifiedName` differs, or when `signatureHash` differs. A premise with no matching declaration is a mismatch, never a warning.
5. A body-only change MUST NOT produce `PREMISE_MISMATCH`; a declaration change MUST produce it even when the body is untouched. Excluding the body from the hash is what produces this asymmetry, and the asymmetry is the design.
6. The comparison is a pure function of the patch and the revision: the same patch evaluated against the same revision always yields the same outcome.

**Rationale:** ADR-011 established context as an indexed retrieval problem and BS §43.2 made premise agreement a precondition for opening a `ConstructionTransaction`, but the identity being compared was never defined. An implementer could therefore satisfy the letter of BS §43.2 with any hash of anything, or with none, and the `PREMISE_MISMATCH` path that AGENTS.md §1.1 depends on would be unimplementable in practice. Defining the hash over the declaration alone — rather than the whole symbol or the whole file — is what makes the check useful: it catches the change that actually invalidates a premise, while not rejecting every patch whose target file was edited elsewhere in the body.

**Consequences:** `nirman-schemas.md` §1.15 types the previously opaque `anchorHashes` and `premises` fields; BS §43.2 carries the normative definition. No new authority, schema, contract, clause, milestone, or budget is introduced, and no component is added or renamed. The signature hash is a runtime constant function; like the index representation of ADR-265, its algorithm is an implementation choice and is not fixed here. `CONTRACT.RUNTIME.SCOPE` is locked because symbol identity is minted by the language adapter of BS §43.1, and `CONTRACT.RUNTIME.CONTEXT` is locked because `observedFidelity` is a §59.3 fidelity level.

**Reversal trigger:** Evidence from implementation fixtures that a required `PREMISE_MISMATCH` cannot be detected without hashing the symbol body or the file content — for example a language whose declarations cannot be canonicalized independently of their bodies — in which case the hash input may be widened only by an explicit amendment that records the added false-positive cost.

---
## ADR-267: Scoped Win32 FFI exception for named-pipe security descriptors

**Locks:** `CONTRACT.RUNTIME.AUTHORITY`, `CONTRACT.RUNTIME.SCOPE`

**Status:** Accepted

**Amended in place (rule 1, corrected to the shipped build):** rule 1's sentence "The workspace lint stays `unsafe_code = "forbid"`" described the workspace default and was incomplete about the crate that carries the licensed module. An inherited `forbid` cannot be narrowed by an inner `allow`, and `rustc` rejects the combination outright (`E0453`), so under the inherited value `win32_pipe.rs` could not compile at all and the exception rule 1 grants was unimplementable as written. The shipped resolution keeps the guarantee rule 1 exists to provide and changes no other rule: `crates/nirman-supervisor/Cargo.toml` declares its own `[lints.rust]` table with `unsafe_code = "deny"` — a crate cannot combine `lints.workspace = true` with an override in the same table, so that table also restates `missing_docs` and the clippy table — the workspace value stays `forbid` and governs the other fifteen crates, and `crates/nirman-supervisor/src/win32_pipe.rs` remains the single file in the workspace carrying `#[allow(unsafe_code)]`, while every other module of the supervisor crate and every module of every other crate still rejects `unsafe` outright. Rules 2–6, the rationale, the consequences, the locks, and the reversal trigger are unchanged; the reversal trigger still restores `forbid` to the supervisor crate when the FFI module is removed.

**Amended in place (rule 2, corrected to the shipped build):** rule 2's surface was written for pipe security alone, but TA §57.11's process containment is likewise served by this one module because none of it has a safe `std` expression: the `SandboxJob` job-object calls (`CreateJobObjectW`, `SetInformationJobObject`, `QueryInformationJobObject`, `AssignProcessToJobObject`, `TerminateJobObject`), the `ConPtySession` pseudo-console and spawn calls (`CreatePipe`, `CreatePseudoConsole`, `ResizePseudoConsole`, `ClosePseudoConsole`, `InitializeProcThreadAttributeList`, `UpdateProcThreadAttribute`, `DeleteProcThreadAttributeList`, `CreateProcessW`, `WaitForSingleObject`, `WriteFile`), and the suspended-start resume that lets a child be assigned to its job before it runs a single instruction (`CreateToolhelp32Snapshot`, `Thread32First`, `Thread32Next`, `OpenThread`, `ResumeThread`). All of them live in the same single module under rules 1, 3, 4 and 6: no raw handle or pointer crosses the boundary, a caller can only create a job for a named `SandboxProfile`, assign one process id to it, resume a suspended own child, and derive the deterministic per-lease AppContainer SID string. Rules 1, 3–6, the rationale, the consequences, the locks, and the reversal trigger are unchanged.

**Decision:** TA §57.3 requires `NirmanSupervisor.exe` to create its named pipe with an explicit security descriptor whose DACL carries exactly one access-allowed ACE (full control for `CURRENT_USER_SID`), to derive a session-discriminated pipe name through `ProcessIdToSessionId`, and to resolve the accepted client's process id to its image path and user SID before the handshake completes. TA §57.11 requires worker pipes to carry a two-ACE DACL naming the invoking user and the per-lease AppContainer SID. None of these has a safe-Rust or `std` expression: `std::os::windows::io` exposes no API that constructs a security descriptor from a SID list, calls `ProcessIdToSessionId`, or opens a process token for SID comparison. The workspace `unsafe_code = "forbid"` lint therefore made the §57.3 and §57.11 peer-authentication contract unimplementable. This decision admits exactly one exception.

1. Exactly one module, `crates/nirman-supervisor/src/win32_pipe.rs`, is permitted to contain `unsafe` code. It carries a module-level `#[allow(unsafe_code)]` attribute. The workspace lint stays `unsafe_code = "forbid"`; no crate-level, package-level, or workspace-level allow is added, and no other module, crate, or file in the workspace may carry an `unsafe` block or an `allow(unsafe_code)` attribute. *(Amended in place: the supervisor crate's own `[lints.rust]` lowers `unsafe_code` to `deny` so that this module's inner `allow` can compile, `forbid` still governs the other fifteen crates, and no `allow` exists outside this one file; see the amendment above.)*
2. The module's surface is limited to the pipe-security operations named above and nothing else: `ProcessIdToSessionId` for session-discriminated naming; `ConvertStringSecurityDescriptorToSecurityDescriptorW` / `ConvertSidToStringSidW` / `LocalFree` and the `SECURITY_ATTRIBUTES` construction that apply the one-ACE `CURRENT_USER_SID` DACL to the supervisor pipe and the two-ACE (invoking user plus per-lease AppContainer SID) DACL to worker pipes; and the post-accept peer check that resolves the client process id to its image path and token user SID.
3. The module exposes safe, total Rust functions only. No `unsafe` item is `pub`, no raw handle, `SID` pointer, or security-descriptor pointer crosses the module boundary, and every failure path closes the handle it opened. A caller cannot request a DACL that omits the user ACE, adds `ALL APPLICATION PACKAGES`, or widens access beyond the two named ACEs.
4. Every decision the module feeds — the pipe name, the DACL, and the peer verdict — remains owned by the supervisor's existing authority. The FFI module makes no admission decision of its own; it returns the descriptor or the observed peer identity, and `SupervisorConnection` applies the §57.3 rule.
5. The peer verdict is a verification, not a grant. A connection whose client image is not the installed `Nirman.exe` for this installation, or whose token user SID differs from the supervisor's, is closed before the handshake completes and recorded as an authentication failure; the module cannot upgrade a connection.
6. This exception licenses the Win32 calls and nothing more. It creates no dependency, no local model runtime, no container or VM boundary, and no second authority; it is not a precedent for `unsafe` elsewhere in the workspace.

**Rationale:** TA §57.3 and §57.11 state a modal security guarantee — no other user's process and no AppContainer other than the one named in the worker pipe's second ACE may open the pipe — and that guarantee is only real if the DACL is explicit and the peer is authenticated after accept. A workspace-wide `forbid` that has no safe path to the required API does not preserve the guarantee; it silently forces an implementer either to ship a default-DACL pipe (which grants far more than the contract allows) or to leave the requirement unimplemented. Confining the exception to one module with a safe, non-widening surface keeps the blast radius at the two operations the contract names while leaving the rest of the supervisor under the lint. Naming the module in the ADR also makes the exception auditable: a reviewer can read one file to see every `unsafe` line in the workspace.

**Consequences:** TA §57.3 and §57.11 cite this decision for the DACL, naming, and peer-verification operations. The workspace lint and every other crate's safety posture are unchanged. `CONTRACT.RUNTIME.AUTHORITY` is locked because the peer check feeds the supervisor's admission decision, and `CONTRACT.RUNTIME.SCOPE` is locked because the pipe DACL defines the process and session boundary of the control plane. No new authority, schema, contract, clause, milestone, or budget is introduced, and no component is added or renamed.

**Reversal trigger:** A safe or externally audited path that provides `ProcessIdToSessionId`, SID-list-derived security descriptors, and post-accept peer identity verification with the same guarantees — for example a vetted crate that constructs the DACL without exposing raw handles — in which case the exception is withdrawn and the module is returned to safe Rust.

---

## ADR-268: A node-level QUORUM join carries its own threshold

**Locks:** `CONTRACT.RUNTIME.AGENT_BUILDABILITY`

**Status:** Accepted

**Amends:** ADR-263

**Decision:** BS §80.5.4 names four node-level join policies and SCHEMAS §1.60 admits `QUORUM` in `TaskNode.joinPolicy`, but the `TaskNode` record carried no threshold: the only threshold in the corpus is the graph-level `TaskGraph.dependencySemantics.quorumCount`, which by ADR-263 P2 never applies to a node's own dependency set. A node-level `QUORUM` therefore had no defined satisfaction condition at all, and the only reading an implementer could construct was a join no dependency could ever satisfy. This decision supplies the missing field and fixes its validity rule.

1. `TaskNode` gains `quorumCount: integer?` (SCHEMAS §1.60), adjacent to `joinPolicy`.
2. `quorumCount` is REQUIRED when `TaskNode.joinPolicy` is `QUORUM`, where it MUST satisfy `1 <= quorumCount <= dependencies.len()`.
3. `quorumCount` MUST be absent for `ALL`, `ANY`, and `OPTIONAL`; a node record that carries it under any other join policy is refused.
4. A `QUORUM` node with an absent `quorumCount`, or with a `quorumCount` outside that range, is a validation defect on the node record which is rejected or repaired through the ordinary mutation path. It MUST NOT be defaulted, clamped, inferred from the dependency count, or left as a join that stays unsatisfiable forever.
5. The node-level `quorumCount` and the graph-level `TaskGraph.dependencySemantics.quorumCount` are two distinct thresholds for two distinct dependency sets. Neither substitutes for the other, and adding the node field leaves the graph-level keying and layering rule of ADR-263 P2 unchanged.
6. No authority is created or renamed. Validating the field is inference over an existing canonical record, so it belongs to the existing evidence/validation authority, and the schema's owner section (BS §80.5.4, under `CONTRACT.RUNTIME.AGENT_BUILDABILITY`) is unchanged.

**Rationale:** A join policy whose threshold is undefined is not a policy; it is a value that reads as implementable and is not. The failure is silent rather than loud: an implementer who cannot find a threshold either refuses `QUORUM` outright — as `crates/nirman-control-plane`'s `TaskNode` readiness evaluation did, recording the policy as unsatisfiable — or invents a threshold of its own, producing a second, undocumented join semantic that no fixture can certify. Placing the field on the node that owns the policy keeps the threshold adjacent to its authority, the same way `deliveryAttemptPolicy` sits on the node that declares its redelivery bound (ADR-263 P1). Constraining the range against `dependencies.len()` is what makes the field checkable at record validation instead of only at fan-in, so a bad threshold is caught where the record is written rather than where a parent node waits on it. Requiring absence for the other policies keeps each record free of a second source of truth for a join that does not use it.

**Consequences:** SCHEMAS §1.60 gains `quorumCount: integer?`; BS §80.5.4 states the required, bounded, and refused cases and the validation-defect rule, and distinguishes the node threshold from the graph-level one; milestones M125 required result 2 and fixture `FIX-SWARM-15` are extended to prove the threshold rule; `nirman-domain`'s `TaskNode` carries `quorum_count` with a validity predicate beside the existing delivery-attempt bounds check, and `crates/nirman-control-plane` consumes it for `QUORUM` readiness instead of refusing the policy. `JoinBarrierState` (SCHEMAS §2.121) already carries a quorum count and is unchanged. The field belongs to `CONTRACT.RUNTIME.AGENT_BUILDABILITY` by its owner section, so that contract is locked by this decision, and no new schema, contract, clause, milestone, component, or budget is introduced.

**Reversal trigger:** Evidence from implementation fixtures that a node-level `QUORUM` join can be specified and certified without a per-node threshold — for example a canonical rule deriving the threshold from the dependency count alone — in which case the field is removed and the derived rule takes its place.

---

## ADR-269: Retire documentation-phase certification to the implementation phase

**Locks:** `CONTRACT.RUNTIME.INVARIANTS`
**Status:** Accepted
**Amends:** ADR-204; ADR-220
**Decision:** The repository moves from the Documentation & Architectural Hardening Phase to the Implementation Phase. The documentation contract-graph verifier (`tools/verify_contract_graph.py`) and its mutation and conformance harness (`tools/test_verify_contract_graph.py`) are removed from the certification path and archived under `attic/` with a README that states why they were retired and the exact restore procedure. Local certification is now the five implementation gates — foundation, Rust workspace (format, clippy, tests), WinUI 3 host (build, analyzers, tests), fixture inventory, and the tracked-secret static baseline — executed by `tools/verify.sh` and `tools/verify.ps1`, which stay aligned per ADR-204. `INDEX.md` is frozen as generated reference and is no longer regenerated.
**Rationale:** The verifier certified the documents, not the product. Its harness reproduced roughly 555 mutation cases by materializing the whole canonical corpus (~2.2 MB of Markdown) per case and re-parsing it in a fresh interpreter, costing tens of minutes per run while covering none of the Rust control plane or the WinUI client. That cost was justified while the specification was the only artifact and every contract was being hardened; it is not justified now that the contracts are implemented and the implementation has its own failing-when-broken tests. Retaining the files under `attic/` preserves the invariants they encoded (contract graph, schema-owner-section correspondence, clause contradictions, twelve-edge traceability) for a future documentation pass instead of discarding them.
**Consequences:** `AGENTS.md` §1.0 states the implementation phase and §1.1 keeps the rule that a contract change must move every canonical surface in the same coherent change; the certification tables in `AGENTS.md`, `README.md`, `GLOSSARY.md`, `nirman-schemas.md` and `nirman-milestones.md` name the five implementation gates instead of the two documentation gates; ADR-204 and ADR-220 carry dated amendment notes rather than rewritten history. The responsibility for keeping `nirman-schemas.md` field blocks, the §80.2 field counts and the implementation types in agreement moves from an automated document verifier to the implementing agent, where it is enforced by parity tests in the crates (for example the `TaskNode` field-parity test) rather than by a corpus-wide parse. No contract, capability, clause, authority, schema, milestone, or budget is changed or removed by this decision, and nothing previously certified is retroactively uncertified.
**Reversal trigger:** A documentation pass in which the canonical documents are edited at contract level again — for example a schema redesign or a new capability registry — where the corpus-wide invariants must be machine-checked rather than reviewed by hand. Restoring `attic/verify_contract_graph.py` and `attic/test_verify_contract_graph.py`, re-adding the two gates to both verify entry points, and unfreezing `INDEX.md` reverses this decision without touching any implementation.

---

---

## ADR-270: Wire the validation, preview, and mutation gates to the evidence they actually observe

**Locks:** `CONTRACT.RUNTIME.SKILL`, `CONTRACT.RUNTIME.PREVIEW_SYNC`, `CONTRACT.RUNTIME.PLATFORM_CAPABILITY`
**Status:** Accepted
**Amends:** ADR-154, ADR-195, ADR-206
**Decision:** Four wiring decisions close the implementation gaps between the canonical contracts and the running control plane, each without introducing a new command kind, authority, or state token:

1. **Executable `ValidationPlan` check fields.** `ValidationPlan` (schema §2.49, owner TA §58.9) carries optional `program`, `args`, `expected_outcome` (`success` | `failure`, empty means `success`), and `owner`. `validation.run` executes the plan-declared `program`/`args` when `program` is non-empty and otherwise keeps the request payload's command (`MISSING_PROGRAM` when neither is given), and returns `VERIFIED` only when the observed exit matches `expected_outcome`; the existing `ADMITTED` binding, check-id, and current-revision requirements still precede the verdict.
2. **Runtime and recovery gate stages from real device probes.** After the preview device pipeline records `RunningObserved`, three post-launch `BuildGateRecord` stages (TA §84.1) are minted from real adapter observations with a `DeviceResult` `EvidenceRecord` bound to the device, emulator session, revision, and artifact fingerprint: `RuntimeValidation` from a captured screenshot (`screenshot_ref` non-empty), `PlatformSpecificValidation` from `send_to_background` (`process_survived`), and `RecoveryValidation` from `reload` (`reloaded`). A probe that fails is recorded `FAILED`, never skipped or `VERIFIED`. `validation.run` mints the `Certification` gate `VERIFIED` with the inherited evidence ids of the nine observation stages only when all nine are `VERIFIED` at the revision; an incomplete matrix mints no certification gate, so the decision honestly reports the stage as missing.
3. **Managed AVD provisioning at `preview.start`.** An optional payload flag `provisionManagedEmulator: true` (with optional `androidApiLevel`, default 34) makes `preview.start` provision a local `ManagedAvd` through an injected `ManagedEmulatorProvisioner` when no live managed device session exists, record the `device.session_started` session, and map provisioning failure to `MANAGED_EMULATOR_UNAVAILABLE`. `preview.stop` releases a provisioner-booted emulator and ends its managed session. The default provisioner still refuses with `NO_MANAGED_EMULATOR`, so hosts and tests without an emulator keep deterministic behaviour.
4. **Committed construction transactions on file mutations.** `ConstructionTransactionManager` (`nirman-control-plane`) is the single committer of a `ConstructionTransaction`; its commit writes the committed-unit row and the initial `INCOMPLETE` `ChangeReportRecord` obligation in one step. `write` and `patch` commit one transaction per mutation (revisions are the project event-stream positions bracketing the mutation event, `causeType` is `APPROVED_ACTION`), and conversation `intervening_changes` fills `changeReportIds` from the durable report records of those mutations instead of `[]`.

**Rationale:** The contracts define ten gate stages, a device pipeline, and a transaction-reporting unit, but the production paths emitted only six gate stages, never provisioned an emulator, and never committed a change-report obligation. Without these wires `CertificationDecision` could never reach `CERTIFIED` from real observations, `preview.start` could only use a pre-seeded device session, and the Continue state machine saw no intervening change reports. The alternatives were rejected: emitting `VERIFIED` gates from compile/screenshot facts alone would fabricate evidence; adding new command kinds for emulator provisioning or frame transport would open the closed 35-kind registry (AGENTS.md §19.5); provisioning implicitly without an explicit payload flag would silently start emulators for callers that expect the deterministic refusal.

**Consequences:** Schema §2.49 gains four optional fields (BS §52.10.1 and TA §58.9 state their semantics); the domain `ValidationPlan` carries them with `serde(default)` so existing JSON remains valid. `BuildGateRecord` rows for the last four stages are now produced by real observations, and the existing missing-gates test still observes the certification stage as missing when the matrix is incomplete. `preview.start` accepts two new optional payload keys. `ConstructionTransactionManager` is exported from `nirman-control-plane`. Still open and deliberately not faked: live frame transport from `capture_screenshot` into `PreviewCoordinator::deliver_frame` / `FrameRing` and WinUI `WorkspacePreviewStage.ApplyFrame` (no IPC frame channel exists), the export signing/promotion chain (`export.rs` still accepts opaque decision ids because no producer persists `SigningIdentityBinding`/`ArtifactPromotion`), and the `ChangeImpactProjection` surface in WinUI `WorkspacePage` (no projection IPC contract exists). These require canonical contract decisions before implementation.
**Reversal trigger:** Evidence that a declared-plan program must not override the request payload (for example a plan that is shared across workspaces), that the runtime probes must be driven by an explicit validation command rather than `preview.start`, or that a construction transaction must be committed outside file mutations, reverses the corresponding rule without touching the other three.
