# attic/ — retired documentation-phase tooling

These two files are the documentation contract-graph verifier and its mutation
harness. They were part of the canonical document set while the repository was
in the Documentation & Architectural Hardening Phase (ADR-220). The repository
is now in the Implementation Phase, so they are out of the certification path:

- `verify.ps1` / `verify.sh` no longer call them.
- Nothing in `AGENTS.md` requires them for a commit.
- `INDEX.md` is frozen as generated reference; it is no longer regenerated.

Why they were retired: the harness ran ~555 mutation cases, each materializing
the whole ~2.2 MB canonical corpus and spawning a Python process to re-parse it
(~35 minutes on a workstation), for zero coverage of the Rust and WinUI
implementation — the actual product.

They are kept, not deleted, because they encode real invariants about the
documents (contract graph, schema/owner/section correspondence, clause
contradictions, twelve-edge traceability) that a future documentation pass may
want back.

Restoring them:

```text
mv attic/verify_contract_graph.py attic/test_verify_contract_graph.py tools/
```

then re-add the `documentation` and `documentation-conformance` gate blocks to
`tools/verify.ps1` and `tools/verify.sh` (they were removed verbatim, and both
scripts still support the `-Quick` / `--quick` flag shape they used).

Note: the working tree contains uncommitted refinements to both files from the
implementation session (schema corrections and four new verifier checks), so the
archived copies are the newest versions, not the last committed ones.
