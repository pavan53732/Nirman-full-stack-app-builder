#!/usr/bin/env bash
# tools/verify.sh — Nirman local certification entry point (Unix-like environments).
#
# Contract: ADR-204 (local certification is authoritative; hosted CI is optional)
#           development plan M0, work item "Local certification pipeline".
#
# Counterpart: tools/verify.ps1 (Windows). ADR-204 requires the two entry points
# to stay aligned: same gates, same order, same status vocabulary. Any change to
# this file requires the equivalent change to the other.
#
# Status vocabulary
#   PASS           the gate was evaluated and passed
#   FAIL           the gate was evaluated and failed
#   UNAVAILABLE    the subject this gate evaluates does not exist yet
#   USER_REQUIRED  the subject exists but the toolchain needed to evaluate it is
#                  not installed on this host
#
# Exit codes
#   0  no gate failed. If any gate is UNAVAILABLE or USER_REQUIRED the run is
#      incomplete and the terminal status says so. Exit 0 therefore means zero
#      defects among the gates that could be evaluated, NOT complete evaluation.
#   1  at least one gate failed
#   2  usage error
#
# Usage: tools/verify.sh [--quick]
#   --quick  accepted for compatibility; the documentation conformance harness
#            it used to skip is retired (ADR-269), so it changes nothing today.

set -uo pipefail

TOOLS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "${TOOLS_DIR}/.." && pwd)"
cd "${ROOT}" || exit 1

QUICK=0
for arg in "$@"; do
  case "${arg}" in
    --quick) QUICK=1 ;;
    -h|--help)
      echo "usage: tools/verify.sh [--quick]"
      exit 0
      ;;
    *)
      echo "unknown argument: ${arg}" >&2
      echo "usage: tools/verify.sh [--quick]" >&2
      exit 2
      ;;
  esac
done

GATE_IDS=()
GATE_STATUS=()
GATE_DETAIL=()

record() {
  GATE_IDS+=("$1")
  GATE_STATUS+=("$2")
  GATE_DETAIL+=("$3")
}

have() { command -v "$1" >/dev/null 2>&1; }

LOGDIR="$(mktemp -d)"
KEEP_LOGS=0

# Run a command as a gate. Exit status 0 => PASS, anything else => FAIL.
run_gate() {
  local id="$1"
  shift
  local log="${LOGDIR}/${id}.log"
  if "$@" >"${log}" 2>&1; then
    record "${id}" "PASS" ""
  else
    KEEP_LOGS=1
    record "${id}" "FAIL" "log: ${log}"
  fi
}

PYTHON_BIN=""
# Existence alone is not enough: the Microsoft Store execution alias makes
# `python3` resolve to a stub that prints an install prompt and exits non-zero,
# and a stub named first would otherwise be chosen over a real interpreter
# further down the list. Probing is what separates them. Without it a broken
# toolchain is recorded as FAIL, which claims a documentation defect that does
# not exist; a toolchain that cannot run is USER_REQUIRED, the branch this
# makes reachable. Kept aligned with tools/verify.ps1 (ADR-204).
for candidate in python3 python py; do
  if have "${candidate}" && "${candidate}" --version >/dev/null 2>&1; then
    PYTHON_BIN="${candidate}"
    break
  fi
done

echo "Nirman local certification — ADR-204, development plan M0"
echo "root: ${ROOT}"
echo "python: ${PYTHON_BIN:-<none>}"
echo

# The documentation contract-graph gates (verify_contract_graph.py and its
# mutation battery) are coding-phase-retired: they are archived under attic/
# and are not part of the local certification pipeline. This script certifies
# the implementation: workspace foundation, Rust, host, fixtures and the
# security baseline.

# -------------------------------------------------------------------- foundation
# M0 foundation: the Cargo workspace must exist and parse; the module-boundary
# rule (TA §57.1 dependency directions) is enforced once the workspace exists.
if [ ! -f "Cargo.toml" ]; then
  record "foundation" "UNAVAILABLE" "Cargo workspace not created yet; no subject to evaluate"
elif ! have cargo; then
  record "foundation" "USER_REQUIRED" "Cargo.toml present but cargo is not installed"
else
  run_gate "foundation" cargo metadata --format-version 1 --no-deps
fi

# ------------------------------------------------------------------------- rust
# Subject first, then toolchain. A tree with no Cargo.toml has no Rust subject
# to evaluate, so it is UNAVAILABLE whether or not cargo is installed; the
# toolchain question is only reachable once the subject exists. The PowerShell
# entry point applies the same order (ADR-204 keeps the two aligned).
if [ ! -f "Cargo.toml" ]; then
  record "rust" "UNAVAILABLE" "Rust supervisor sources not created yet"
elif ! have cargo; then
  record "rust" "USER_REQUIRED" "cargo is not installed"
else
  run_gate "rust" bash -c 'cargo fmt --all --check && cargo test --workspace'
fi

# ------------------------------------------------------------------------- host
# WinUI 3 / Windows App SDK / .NET host. There is no web frontend (DP M0).
HOST_SOLUTION=""
for candidate in $(find . -maxdepth 3 \( -name '*.sln' -o -name '*.slnx' \) \
    -not -path '*/target/*' -not -path '*/bin/*' -not -path '*/obj/*' 2>/dev/null); do
  HOST_SOLUTION="${candidate}"
  break
done

# Subject first, then toolchain (same order as the rust and foundation gates).
# The search above deliberately runs whether or not dotnet is installed, so a
# host-less tree is UNAVAILABLE on every machine; otherwise the same tree would
# report USER_REQUIRED on a machine without dotnet and UNAVAILABLE on one with
# it. The -maxdepth 3 bound matches -Depth 3 in verify.ps1 (ADR-204 alignment).
# Existence alone is not enough: a machine can have a global `dotnet` that
# cannot resolve the SDK pinned by global.json while a user-local SDK install
# can. Probe each candidate from the repository root, the way the host gate
# invokes it, and keep the first one that runs. Kept aligned with
# tools/verify.ps1 (ADR-204).
DOTNET_BIN=""
for candidate in dotnet "${DOTNET_ROOT:-}/dotnet" "${HOME:-}/.dotnet/dotnet"; do
  case "${candidate}" in
    dotnet) have dotnet || continue ;;
    /dotnet|/.dotnet/dotnet) continue ;;
    *) [ -x "${candidate}" ] || continue ;;
  esac
  if "${candidate}" --version >/dev/null 2>&1; then
    DOTNET_BIN="${candidate}"
    break
  fi
done

if [ -z "${HOST_SOLUTION}" ]; then
  record "host" "UNAVAILABLE" "no .NET solution found; host sources not created yet"
elif [ -z "${DOTNET_BIN}" ]; then
  record "host" "USER_REQUIRED" "dotnet is not installed or cannot resolve the required SDK"
else
  run_gate "host" env DOTNET_BIN="${DOTNET_BIN}" HOST_SOLUTION="${HOST_SOLUTION}" bash -c '"${DOTNET_BIN}" build "${HOST_SOLUTION}" --nologo && "${DOTNET_BIN}" test "${HOST_SOLUTION}" --nologo'
fi

# ---------------------------------------------------------------------- fixture
# M0 requires at least three representative Android projects under fixtures/.
FIXTURE_COUNT=0
if [ -d fixtures ]; then
  for candidate in fixtures/*; do
    [ -d "${candidate}" ] || continue
    if [ -f "${candidate}/settings.gradle" ] || [ -f "${candidate}/settings.gradle.kts" ] \
       || [ -f "${candidate}/build.gradle" ] || [ -f "${candidate}/build.gradle.kts" ]; then
      FIXTURE_COUNT=$((FIXTURE_COUNT + 1))
    fi
  done
  if [ "${FIXTURE_COUNT}" -lt 3 ]; then
    record "fixture" "FAIL" "M0 requires at least 3 Android fixtures, found ${FIXTURE_COUNT}"
  else
    record "fixture" "PASS" "${FIXTURE_COUNT} Android fixtures present"
  fi
else
  record "fixture" "UNAVAILABLE" "fixtures/ not created yet; no subject to evaluate"
fi

# ----------------------------------------------------------------------- static
# Security baseline (DP M0): secret material must never be tracked. This gate is
# evaluated on every run because its subject is the tracked file set itself.
if ! have git; then
  record "static" "USER_REQUIRED" "git is not installed"
else
  SECRETS=""
  while IFS= read -r tracked; do
    base="$(basename "${tracked}")"
    # Case-insensitive, matching the PowerShell gate's -like operator: Windows
    # filesystems are case-insensitive, so SECRET.PEM and secret.pem are the
    # same file and both entry points must catch it (ADR-204 alignment). Uses
    # tr rather than ${base,,} so the script still runs on bash 3.2 (macOS).
    base_lc="$(printf '%s' "${base}" | tr '[:upper:]' '[:lower:]')"
    case "${base_lc}" in
      .env|.env.*|*.pem|*.key|*.p12|*.pfx|*.keystore|*.jks|*.mobileprovision|\
*.publishsettings|secrets.json|id_rsa|id_dsa|id_ecdsa|id_ed25519)
        SECRETS="${SECRETS}    ${tracked}"$'\n'
        ;;
    esac
  done < <(git ls-files)
  if [ -n "${SECRETS}" ]; then
    record "static" "FAIL" "tracked secret material detected:"$'\n'"${SECRETS}"
  else
    record "static" "PASS" "no tracked secret material"
  fi
fi

# ------------------------------------------------------------------- reporting
echo "gate results"
max_id_len=0
for id in "${GATE_IDS[@]}"; do
  [ "${#id}" -gt "${max_id_len}" ] && max_id_len="${#id}"
done

failed=0
unevaluated=0
for i in "${!GATE_IDS[@]}"; do
  printf "  %-14s %-${max_id_len}s" "${GATE_STATUS[$i]}" "${GATE_IDS[$i]}"
  if [ -n "${GATE_DETAIL[$i]}" ] && [ "${GATE_STATUS[$i]}" != "PASS" ]; then
    printf "  %s" "${GATE_DETAIL[$i]}"
  fi
  printf "\n"
  case "${GATE_STATUS[$i]}" in
    FAIL) failed=$((failed + 1)) ;;
    UNAVAILABLE|USER_REQUIRED) unevaluated=$((unevaluated + 1)) ;;
  esac
done

echo
if [ "${KEEP_LOGS}" -eq 1 ]; then
  echo "gate logs retained at: ${LOGDIR}"
else
  rm -rf "${LOGDIR}" 2>/dev/null || true
fi

if [ "${failed}" -gt 0 ]; then
  echo "CERTIFICATION: LOCAL_CERTIFICATION_FAIL"
  exit 1
fi

if [ "${unevaluated}" -gt 0 ]; then
  echo "UNEVALUATED GATES (${unevaluated}) — required subject or toolchain absent:"
  for i in "${!GATE_IDS[@]}"; do
    case "${GATE_STATUS[$i]}" in
      UNAVAILABLE|USER_REQUIRED)
        echo "  [${GATE_IDS[$i]}] ${GATE_STATUS[$i]}: ${GATE_DETAIL[$i]}"
        ;;
    esac
  done
  echo
  echo "exit code 0 reflects zero defects among the evaluated gates, not complete"
  echo "evaluation, and is not RUNTIME_CERTIFIED."
  echo "CERTIFICATION: LOCAL_CERTIFICATION_INCOMPLETE"
  exit 0
fi

echo "CERTIFICATION: LOCAL_CERTIFICATION_PASS"
exit 0
