# Nirman — Chief of Staff Execution Plan

## Decisions assumed (override before starting if you prefer)

1. **Baseline handling:** keep all dirty work and commit it as one checkpoint on `integration/nirman-runtime-gates-20261227`, not on `main`. Do not split the 39 changed/new files by hunk before the checkpoint; the work overlaps in `tools.rs`, `ledger.rs`, and `main.rs`.
2. **First parallel workstreams:** one implementer for M119 skill admission, one implementer for M109 preview resilience, one read-only contract auditor, and one read-only greenwatch/verifier.
3. **Worker layout:** each writer gets its own worktree under `C:/Users/pavan/PROJECTS/Nirman-worktrees/` and its own non-default branch. All PRs target `integration/nirman-runtime-gates-20261227`.
4. **GitHub:** sign in with `gh auth login` before expecting automatic PR creation. Without sign-in, workers push their branches and provide GitHub compare URLs; you merge in the browser.
5. **Assumed:** you accept the branch names, worktree paths, and milestone choices below. If not, change them consistently in the messages.

---

## 1. Repository recon (observed in this session)

- **HEAD:** `8f78c9a` — `feat: add terminal session commands and durable sequenced output`.
- **Branch/remote:** `main`, ahead of `origin/main` by 5 commits.
- **Working tree:** 36 tracked files modified, 3 untracked source files, no staged changes. Diffstat: **+3774 / -418**.
- **Untracked files:**
  - `crates/nirman-evidence/src/certification.rs`
  - `crates/nirman-evidence/src/gate.rs`
  - `crates/nirman-supervisor/src/skill_admission.rs`
- **Uncommitted work is not one feature.** It is a stack of related runtime work from prior sessions:
  1. Terminal session commands and ConPTY/pipe policy handling, including the host command registry growing to 35 command kinds.
  2. Preview/device pipeline and build-gate persistence: `preview_commands.rs`, `artifact_build.rs`, `nirman-evidence/gate.rs`, ledger tables.
  3. Validation-plan check bindings plus certification/completion chain: `validation.rs`, `certification.rs`, `tools.rs`, ledger migration v13, host validation UI.
  4. Skill admission gate: `skill_admission.rs` compiles and has tests, but is **not wired to any supervisor command or external caller**; it records ledger events but does not yet persist full skill packages/admissions/invocations through SQLite tables.
  5. Android platform cleanup, host projection/test updates, and `.gitignore` entries for `scratch/`.
- **Certification status:** ran `tools/verify.ps1` on the current dirty tree with `~/.dotnet` first on `PATH`; exit code 0. All five gates PASS: `foundation`, `rust`, `host`, `fixture`, `static`. Final line: `CERTIFICATION: LOCAL_CERTIFICATION_PASS`.
- **Important limitation:** local certification proves build/test health, not contract review, runtime certification, or capability promotion. Environment-gated emulator/runtime tests remain ignored or unavailable and must not be counted as runtime evidence.
- **Next milestone targets:** M109 (preview projection resilience and runtime-certification evidence) and M119 (platform skill registry persistence and fail-closed selection). M110 and M124 follow after these.

---

## 2. Dirty-tree handling: exact steps

**Recommendation:** commit the whole dirty tree as a review checkpoint on a non-default integration branch. Do not revert it and do not commit it to `main`.

Run in `C:/Users/pavan/PROJECTS/Nirman-full-stack-app-builder`:

```bash
git switch -c integration/nirman-runtime-gates-20261227
git add -A
git diff --cached --name-only
git diff --cached --check
git commit -m "wip: checkpoint runtime gates, terminal surface and preview pipeline"
git tag wip-runtime-gates-20261227
git status -s
git log -1 --oneline
git push -u origin integration/nirman-runtime-gates-20261227
```

Before committing, confirm `git diff --cached --name-only` contains the 36 modified tracked files and 3 new Rust modules, and no `scratch/` files. The `.gitignore` change should ignore scratch output.

If `git push` fails for authentication, do not retry with another credential and do not force anything. Sign in first:

```bash
gh auth status
gh auth login --hostname github.com --git-protocol https --web
gh auth setup-git
gh auth status
```

Never paste a token into chat, commit it, or place it in the repository.

The final PR from `integration/nirman-runtime-gates-20261227` to `main` will include the 5 unpushed local `main` commits plus this checkpoint. That is expected; do not push `main` directly.

---

## 3. Work decomposition and ownership

| Workstream | Owner | Branch | Worktree | Parallel-safe scope |
|---|---|---|---|---|
| W1 — M119 skill admission | Implementer | `ws/nirman-m119-skill-admission` | `C:/Users/pavan/PROJECTS/Nirman-worktrees/nirman-m119-skill-admission` | `crates/nirman-skills/**`, `crates/nirman-supervisor/src/skill_admission.rs`, minimal supervisor/ledger wiring, tests, skill documentation |
| W2 — M109 preview resilience | Implementer | `ws/nirman-m109-preview-resilience` | `C:/Users/pavan/PROJECTS/Nirman-worktrees/nirman-m109-preview-resilience` | `crates/nirman-supervisor/src/preview_commands.rs`, `crates/nirman-android/src/managed_avd.rs`, `crates/nirman-android/src/platform.rs`, preview/device and host projection tests |
| W3 — Baseline contract audit | Reviewer, read-only | Detached worktree | `C:/Users/pavan/PROJECTS/Nirman-worktrees/nirman-review-baseline-audit` | No file edits; audits checkpoint diff against canonical documents |
| W4 — Greenwatch | Verifier, read-only | Detached worktree | `C:/Users/pavan/PROJECTS/Nirman-worktrees/nirman-review-greenwatch` | No file edits; independently runs `tools/verify.ps1` and checks PR heads |

**No-overlap rule:** W1 and W2 must not edit the same files. W2 never edits root canonical documents; if it discovers a contract gap, it stops with a `GAP REPORT` and asks CoS. W1 is the only writer allowed to touch skill contract/document sections in its branch.

### W1 acceptance criteria — M119

- `skill_admission.rs` is reached by a real invocation path, not dead code.
- Skill packages, admissions, and invocation records persist through the M2 SQLite ledger and survive supervisor restart with version pinning.
- Fail-closed selection uses `SkillSelector` and `EnvironmentCapabilityRecord`.
- Revoked or unscanned packages yield `NOT_INVOCABLE`.
- Required capability classified `UNAVAILABLE` or `USER_REQUIRED` blocks admission with `BLOCKED`.
- Environment fingerprint change invalidates dependent invocation evidence.
- M119 exit-gate tests derive the built-in skill load set from manifests, not a hardcoded count.
- Focused tests and full `tools/verify.ps1` pass.
- No new authority, command kind, lifecycle state, or schema name is invented; any contract gap is reported as a `GAP REPORT` per `AGENTS.md` §19.11.

### W2 acceptance criteria — M109

- Preview resilience fixtures cover duplicate events, conflicting duplicates, out-of-order delivery, sequence gaps, stale revisions, late device observations, stream loss, UI reconnect, supervisor restart, failed candidates, last-known-good preservation, rollback, recovery, and deterministic replay.
- Frame/presentation evidence covers frozen frame, blank frame, sequence gap, dropped-frame burst, SwapChainPanel degradation, and WriteableBitmap fallback.
- `PreviewSyncEvidenceRecord` is persisted for each displayed completed stage with required projection/revision/fingerprint/evidence/invalidation lineage.
- Device loss invalidates device-bound preview/evidence.
- The production preview path uses the Nirman-managed local Android emulator adapter, not a fake production adapter.
- Compile-only tests and fake adapters are never presented as runtime validation; environment-gated emulator tests stay ignored and are reported as `UNAVAILABLE` or `USER_REQUIRED` where the host lacks the environment.
- Focused preview tests and full `tools/verify.ps1` pass.

### Verification command for workers

In Git Bash:

```bash
export PATH="$HOME/.dotnet:$PATH"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1
```

In PowerShell:

```powershell
$env:PATH = "$HOME\.dotnet;$env:PATH"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tools\verify.ps1
```

Required result: exit code 0, all five gates show `PASS`, and final line is `CERTIFICATION: LOCAL_CERTIFICATION_PASS`.

---

## 4. Chief of Staff message script: literal copy-paste blocks

Send these in order. Do not replace anything unless you changed the agreed branch/worktree names consistently.

### Message 1 — create the Nirman warp

```text
Chief of Staff — new project commission: Nirman.

Project warp name: Nirman.
Repo: C:\Users\pavan\PROJECTS\Nirman-full-stack-app-builder (Windows x64, Git Bash; default branch main; current main HEAD 8f78c9a).
Standing authority: AGENTS.md and the canonical root documents are binding. Local certification is tools/verify.ps1 and must end with LOCAL_CERTIFICATION_PASS. Compilation or passing unit tests are never runtime certification.
Your role for this warp: orchestrate worker threads only. Do not edit the repository yourself.

First action only: create the Nirman warp and a persistent /warp-captain for it. Do not spawn workers yet and do not modify the repository. Reply with the warp name/ID and confirm you did not change the repo. Wait for my next message.
```

### Message 2 — spawn Worker 1 (M119 skill admission)

```text
Nirman warp — spawn Worker 1 (implementer).

Create its own branch and worktree from integration/nirman-runtime-gates-20261227:
git -C C:/Users/pavan/PROJECTS/Nirman-full-stack-app-builder worktree add -b ws/nirman-m119-skill-admission C:/Users/pavan/PROJECTS/Nirman-worktrees/nirman-m119-skill-admission integration/nirman-runtime-gates-20261227

Worker 1 role: implementer. Branch: ws/nirman-m119-skill-admission. Worktree: C:/Users/pavan/PROJECTS/Nirman-worktrees/nirman-m119-skill-admission.
Before any read or edit, declare identity per AGENTS.md §19.8 (session_role SUB_AGENT, parent_agent_id chief-of-staff).

Task: advance M119 (Platform Skill Registry Persistence and Fail-Closed Selection) and close the unwired skill-admission gap in the baseline checkpoint.
Read first: AGENTS.md §§1.1, 5, 9, 15, 16, 19; nirman-milestones.md M119 and M118; nirman-build-spec.md §23 and §79.7; nirman-technical-architecture.md §19.1; nirman-schemas.md blocks for SkillPackage, SkillAdmission, and SkillInvocationRecord.
Scope you own: crates/nirman-skills/**, crates/nirman-supervisor/src/skill_admission.rs, the minimal existing supervisor/ledger integration files needed for skill admission and SQLite persistence, their tests, and the skill contract/document sections only if a schema or prose gap requires it (nirman-technical-architecture.md §19.1, nirman-build-spec.md §23/§79.7, nirman-schemas.md, nirman-milestones.md M119; nirman-adrs.md only if an accepted decision genuinely changes).
Do not touch preview/device code (crates/nirman-supervisor/src/preview_commands.rs, crates/nirman-android/**); Worker 2 owns those. Do not invent a new command kind, authority, lifecycle state, or schema name. If a contract gap blocks implementation, stop and return a GAP REPORT per AGENTS.md §19.11 to CoS.

Required outcome: skill_admission.rs is reached by a real invocation path, not dead code; packages, admissions, and invocation records persist through the M2 SQLite ledger; fail-closed selection uses SkillSelector and EnvironmentCapabilityRecord; revoked or unscanned packages return NOT_INVOCABLE; capability-bearing skills with an unavailable required capability return BLOCKED; invocation records survive restart with version pinning; environment fingerprint changes invalidate dependent invocation evidence. Cover the M119 exit gate with tests derived from skill manifests, not hardcoded prose counts.

Checks: run focused tests, then run the full verification from your worktree. In Git Bash: export PATH="$HOME/.dotnet:$PATH"; powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1. In PowerShell: $env:PATH = "$HOME\.dotnet;$env:PATH"; .\tools\verify.ps1. Report exact gate results, git diff --stat, and git status --short.
Commit only your scope on your branch; push the branch; open a PR against integration/nirman-runtime-gates-20261227 if gh is usable, otherwise reply with the compare URL:
https://github.com/pavan53732/Nirman-full-stack-app-builder/compare/integration/nirman-runtime-gates-20261227...ws/nirman-m119-skill-admission?expand=1
Do not merge and do not push main. Report to CoS; do not ask the principal directly.
```

### Message 3 — spawn Worker 2 (M109 preview resilience)

```text
Nirman warp — spawn Worker 2 (implementer).

Create its own branch and worktree from integration/nirman-runtime-gates-20261227:
git -C C:/Users/pavan/PROJECTS/Nirman-full-stack-app-builder worktree add -b ws/nirman-m109-preview-resilience C:/Users/pavan/PROJECTS/Nirman-worktrees/nirman-m109-preview-resilience integration/nirman-runtime-gates-20261227

Worker 2 role: implementer. Branch: ws/nirman-m109-preview-resilience. Worktree: C:/Users/pavan/PROJECTS/Nirman-worktrees/nirman-m109-preview-resilience.
Before any read or edit, declare identity per AGENTS.md §19.8 (session_role SUB_AGENT, parent_agent_id chief-of-staff).

Task: advance M109 preview projection resilience and runtime-certification evidence on the baseline checkpoint.
Read first: AGENTS.md §§1.1, 7, 9, 10, 15, 16, 19; nirman-milestones.md M108 and M109; nirman-build-spec.md §71.4-§71.5; nirman-technical-architecture.md §73.10-§73.12 and §75.3-§75.4; nirman-schemas.md blocks for PreviewSyncEvent, PreviewProjection, PreviewProjectionReducer, and PreviewSyncEvidenceRecord.
Scope you own: crates/nirman-supervisor/src/preview_commands.rs, crates/nirman-android/src/managed_avd.rs, crates/nirman-android/src/platform.rs, and preview/device tests in supervisor and host preview-projection test files.
Do not touch crates/nirman-supervisor/src/tools.rs, crates/nirman-control-plane/src/ledger.rs, crates/nirman-supervisor/src/main.rs, skill admission files, or root canonical documents; Worker 1 owns skill admission and root skill documentation. If a contract or documentation change is needed, stop and return a GAP REPORT to CoS instead of editing root docs.

Required outcome: complete M109 resilience and evidence coverage: duplicate events, conflicting duplicate payloads, out-of-order delivery, sequence gaps, stale revisions, late device observations, stream loss, UI reconnect, supervisor restart, failed candidates, last-known-good preservation, rollback, recovery, deterministic replay; frozen frame, blank frame, sequence gap, dropped-frame burst, SwapChainPanel degradation, WriteableBitmap fallback. Persist PreviewSyncEvidenceRecord for each displayed completed stage with required revision, fingerprint, evidence, and invalidation lineage. Device loss must invalidate device-bound preview and evidence. The production preview path must use the Nirman-managed local Android emulator adapter, not a fake production adapter. Do not represent compile-only tests or fake adapters as runtime validation; environment-gated emulator tests stay ignored and are reported as UNAVAILABLE or USER_REQUIRED where the host lacks the environment.

Checks: run focused preview tests, then run full verification from your worktree. In Git Bash: export PATH="$HOME/.dotnet:$PATH"; powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1. In PowerShell: $env:PATH = "$HOME\.dotnet;$env:PATH"; .\tools\verify.ps1. Report exact gate results, git diff --stat, and git status --short.
Commit only your scope on your branch; push the branch; open a PR against integration/nirman-runtime-gates-20261227 if gh is usable, otherwise reply with the compare URL:
https://github.com/pavan53732/Nirman-full-stack-app-builder/compare/integration/nirman-runtime-gates-20261227...ws/nirman-m109-preview-resilience?expand=1
Do not merge and do not push main. Report to CoS; do not ask the principal directly.
```

### Message 4 — spawn Worker 3 (baseline contract auditor, read-only)

```text
Nirman warp — spawn Worker 3 (reviewer, read-only).

Create a detached worktree at the baseline checkpoint:
git -C C:/Users/pavan/PROJECTS/Nirman-full-stack-app-builder worktree add --detach C:/Users/pavan/PROJECTS/Nirman-worktrees/nirman-review-baseline-audit integration/nirman-runtime-gates-20261227

Worker 3 role: reviewer, read-only. No file edits, no commits, no pushes.
Before any read, declare identity per AGENTS.md §19.8 (session_role SUB_AGENT, parent_agent_id chief-of-staff).

Task: independently audit the baseline checkpoint commit (36 modified files plus 3 untracked modules) against the canonical documents.
Read: AGENTS.md; nirman-build-spec.md §5.7.7, §23, §52.10.1, §71, §76.1, §79.7; nirman-technical-architecture.md §19.1, §57.7, §57.12, §58.9, §73-§75, §84.1; nirman-schemas.md for BuildGateRecord, ValidationPlan, PreviewSyncEvidenceRecord, SkillPackage, SkillAdmission, SkillInvocationRecord; nirman-milestones.md M108-M110, M119, M124; relevant accepted ADRs in nirman-adrs.md.

Check especially: dead or unwired code, especially skill_admission.rs; production fake adapters or compile-only claims; canonical document/schema/ADR/milestone divergences; schema fields and the 35 command-kind count across BS, TA, IPC, and host; ledger migrations v12/v13, persistence, restart, and invalidation; violations of Nirman constraints (no AI token, time, request, or money budgets as execution controls; Windows x64 only; emulator-only primary preview; no web/container/VM/WSL target; no model authority); secrets or scratch files in the diff.
Return a structured report per AGENTS.md §19.1 and §19.11: role, assigned documents, findings with kind, severity, exact file:line, quoted text, proposed resolution, explicit no_finding_sections, and review_revision. Deliver it inline to CoS. Do not modify anything.
```

### Message 5 — spawn Worker 4 (greenwatch, read-only)

```text
Nirman warp — spawn Worker 4 (greenwatch, read-only).

Create a detached worktree at the baseline checkpoint:
git -C C:/Users/pavan/PROJECTS/Nirman-full-stack-app-builder worktree add --detach C:/Users/pavan/PROJECTS/Nirman-worktrees/nirman-review-greenwatch integration/nirman-runtime-gates-20261227

Worker 4 role: greenwatch/verifier, read-only. No file edits, no commits, no pushes.
Before any read, declare identity per AGENTS.md §19.8 (session_role SUB_AGENT, parent_agent_id chief-of-staff).

Task: independently verify the baseline and every ready PR head before it is sent to the principal.
For each target, use a clean worktree or detached checkout at the exact commit. Run full verification: in Git Bash, export PATH="$HOME/.dotnet:$PATH"; powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools/verify.ps1. Require exit code 0, all five gates PASS, and CERTIFICATION: LOCAL_CERTIFICATION_PASS.
Also check git diff --check, git status --short, commit scope against the owning worker's allowed files, no secrets or generated/scratch files, and that new tests actually fail if the feature is removed where feasible. Rerun any flaky failure once and record both results.
Do not accept "tests pass" without the actual command output. Report exact commands and results to CoS. If a gate fails, report FAIL with the first failing test or error.
```

### Message 6 — start the review loop

```text
Nirman warp — run the review loop for Workers 1 and 2 now.

When Worker 1 or Worker 2 reports a branch/PR ready:
1. Have Worker 3 review that PR diff against the same canonical sections and return a structured findings report.
2. Have Worker 4 independently verify the PR head with tools/verify.ps1 and report exact gate results.
3. Send blocking findings back to the owning worker. The worker fixes on the same branch, re-runs verification, and reports again. Keep Workers 3 and 4 read-only.
4. Do not merge any PR yourself. When Worker 3 reports no blocking findings and Worker 4 reports LOCAL_CERTIFICATION_PASS, put the PR on Needs you with branch, PR or compare URL, changed files, exact verification result, Worker 3 verdict, and any open findings. If gh is unavailable, give the exact compare URL and say so.
5. If any worker returns GAP REPORT, BLOCKED, or a contract conflict, do not let it invent a contract; surface it to me with the worker's report verbatim.
```

### Message 7 — status check

```text
Nirman warp — status check. For each of the four workers report: state, branch, last commit, PR or compare URL, exact verification result, blockers, and next action. Do not edit files or merge anything.
```

### Message 8 — prepare final integration PR

```text
Nirman warp — prepare the final integration PR after the approved worker PRs are merged into integration/nirman-runtime-gates-20261227.

Base: main. Head: integration/nirman-runtime-gates-20261227. Do not push main and do not merge.
Have Worker 4 run tools/verify.ps1 on the final integration head and have Worker 3 confirm no unresolved blocking findings remain. Then open the PR to main if gh works, or give me this compare URL:
https://github.com/pavan53732/Nirman-full-stack-app-builder/compare/main...integration/nirman-runtime-gates-20261227?expand=1
Include: commit list, changed files, exact verification output, reviewer verdict, environment-dependent or unverified items, and a note that the 5 earlier local main commits are included.
Put it on Needs you. After I merge, retire the worker threads, keep the worktrees until I confirm cleanup, and write one project digest.
```

---

## 5. Verification and review loop

1. **Worker self-check:** worker commits only its owned files, runs focused tests, then full `tools/verify.ps1` from its worktree. It must report actual output, not a summary claim.
2. **Reviewer check:** Worker 3 reads the PR diff against BS/TA/schemas/milestones/ADRs and returns structured findings with file:line, quoted text, severity, and `no_finding_sections`. CoS must pass findings through verbatim to the owning worker and to you; do not paraphrase away quoted evidence.
3. **Greenwatch check:** Worker 4 independently checks the PR head and runs `tools/verify.ps1`. It also checks scope drift, secrets, scratch files, and whether new tests are non-vacuous.
4. **Fix loop:** blocking findings go back to the owning worker on the same branch. Worker fixes, reruns verification, and replies. No new branch unless CoS decides the branch is unusable.
5. **PR handling without `gh` login:** workers can still `git push -u origin <branch>` if git credentials work. They then report the compare URL. If push fails for authentication, report it as a Needs-you blocker; do not retry with another credential, force-push, or edit remotes.
6. **Merging:** CoS must ask you first for any merge or push to `main`. You merge approved worker PRs into `integration/nirman-runtime-gates-20261227` through GitHub or locally, then merge the final integration PR to `main`. CoS never merges or pushes `main` itself.

Exact sign-in commands for you, if needed:

```bash
gh auth status
gh auth login --hostname github.com --git-protocol https --web
gh auth setup-git
gh auth status
```

---

## 6. Risks and handling

- **Baseline is green but unreviewed.** Mitigation: Worker 3 audits the checkpoint before any of it is considered merge-ready. Passing `verify.ps1` is not contract approval.
- **`skill_admission.rs` is currently dead code.** Mitigation: Worker 1 must either wire it into a real invocation path or report a `GAP REPORT`; it must not leave another standalone module and call the milestone done.
- **Canonical document drift.** The dirty tree only updates two canonical prose sections while adding substantial runtime code. Worker 3 must check schema, milestone, ADR, and command-count alignment. Any contract change must update BS, TA, schemas, milestones, ADRs, tests, and fixtures in the same branch.
- **No fake runtime evidence.** Never present compilation, unit tests, a fake adapter, or a screenshot as target-runtime validation. Missing emulator or Windows validation environment is reported as `UNAVAILABLE` or `USER_REQUIRED`.
- **Nirman execution-control rule.** Workers must not introduce AI token, request, time, or money budgets as execution controls. Only physical host/resource/concurrency limits are allowed.
- **Windows x64 only.** No WSL, VM, container, web target, or cross-platform framework substitution.
- **Primary preview invariant.** Production Android preview must use the Nirman-managed local Android emulator, not a simulated UI or fake adapter. Worker 2 owns that path.
- **File collisions.** W1 and W2 have disjoint source ownership. W2 must not edit shared supervisor/ledger/root-doc files. Reviewers edit nothing.
- **Build/worktree contention.** Two writer worktrees plus verification can use significant CPU/disk. Use each worktree's own build output; if `verify.ps1` runs contend, serialize the heavyweight runs. This is a physical resource constraint, not an AI budget.
- **Unpushed commits and GitHub auth.** `main` is 5 commits ahead of `origin/main`, and `gh` is not signed in. Do not push `main` or rewrite history. Resolve GitHub sign-in before relying on automatic PR creation, or use compare URLs and browser merges.

---

## 7. Quick execution order

1. Run the Step 2 baseline commands; resolve `gh` sign-in if needed.
2. Send **Message 1**; confirm the Nirman warp and `/warp-captain` exist.
3. Send **Messages 2-5** to start the two writers and two read-only reviewers in parallel.
4. Send **Message 6** to establish the review loop before results arrive.
5. When needed, send **Message 7** for status.
6. Merge approved worker PRs into `integration/nirman-runtime-gates-20261227` when they appear on Needs you.
7. Send **Message 8**; review and merge the final PR to `main` yourself.

**Assumed:** you want M119 and M109 as the first parallel units, with baseline audit and independent verification alongside them; M110 and M124 start only after these land.
