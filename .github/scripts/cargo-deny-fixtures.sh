#!/usr/bin/env bash
# T-0068: proves that deny.toml bites. Each seeded fixture in .github/cargo-deny/fixtures/ is checked with the
# REAL policy (.github/cargo-deny/deny.toml) and must FAIL with the expected cargo-deny diagnostic code; a run that
# fails for any other reason (network, parse error) is reported as "not caught", never as a pass.
#
#   usage: cargo-deny-fixtures.sh <path to cargo-deny binary> [repo root, default .]
#
# Needs: cargo (for `cargo metadata`), jq, network (crates.io, github.com, RustSec advisory-db).
# Fixtures are copied to a temp dir first, so the checkout stays clean (lockfiles are generated there).
set -euo pipefail

deny="${1:?usage: cargo-deny-fixtures.sh <cargo-deny binary> [repo root]}"
repo="$(cd "${2:-.}" && pwd)"
config="$repo/.github/cargo-deny/deny.toml"
src="$repo/.github/cargo-deny/fixtures"
[ -f "$config" ] || { echo "FAIL: no deny.toml at $config"; exit 1; }
[ -d "$src" ] || { echo "FAIL: no fixtures at $src"; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp -R "$src/." "$work/"

passed=0; failed=0

# $1 = case name, $2 = check (advisories|licenses|sources), $3 = expected diagnostic code,
# $4 = fixture dir (relative to the copy), $5 = fixed string that must appear in an error diagnostic (names the
# seeded crate / source, so the case cannot pass on some other error), $6 = optional metadata json
expect_fail() {
  local name="$1" check="$2" code="$3" dir="$work/$4" needle="$5" meta="${6:-}"
  local out="$work/$name.jsonl" rc
  local args=(--color never --format json --config "$config" --manifest-path "$dir/Cargo.toml")
  [ -n "$meta" ] && args+=(--metadata-path "$meta")
  set +e
  "$deny" "${args[@]}" check "$check" >"$out" 2>&1
  rc=$?
  set -e
  # Every diagnostic of severity error, as "<code>".
  local codes
  codes=$(jq -Rr 'fromjson? | select(.type == "diagnostic" and .fields.severity == "error") | .fields.code // "?"' "$out" | sort -u | tr '\n' ' ')
  # The diagnostics carrying the expected code, as compact JSON (labels hold the source span / crate name).
  local hits
  hits=$(jq -Rc --arg c "$code" 'fromjson? | select(.type == "diagnostic" and .fields.severity == "error" and .fields.code == $c)' "$out")
  if [ "$rc" -ne 0 ] && [ -n "$hits" ] && grep -qF -- "$needle" <<<"$hits"; then
    echo "ok   $name: cargo-deny check $check exit $rc, error code(s): $codes"
    passed=$((passed + 1))
  else
    echo "FAIL $name: expected check $check to fail with '$code' naming '$needle', got exit $rc and error code(s): ${codes:-none}"
    echo "---- output ($name) ----"; cat "$out"; echo "----"
    failed=$((failed + 1))
  fi
}

# 1) git dependency → sources
expect_fail git-source sources source-not-allowed git-source 'git+https://github.com/rust-lang/cfg-if'
# 2) unknown registry → sources. Same graph as (1), with the git crate's source rewritten to a registry that is
#    not crates.io (a real alternative registry would need a server; cargo-deny only reads `source`).
cargo metadata --format-version 1 --manifest-path "$work/git-source/Cargo.toml" >"$work/git-source.meta.json"
# cargo-deny derives the source from the package ID, so the ID is rewritten everywhere (packages, resolve
# nodes, deps) together with `.source`, keeping the graph consistent.
jq '
  ([.packages[] | select(.source != null and (.source | startswith("git+")))] | first) as $p
  | "registry+https://example.invalid/fake-index" as $reg
  | ($reg + "#" + $p.name + "@" + $p.version) as $new
  | walk(if type == "string" and . == $p.id then $new
         elif type == "string" and . == $p.source then $reg
         else . end)
' "$work/git-source.meta.json" >"$work/unknown-registry.meta.json"
grep -q 'example.invalid' "$work/unknown-registry.meta.json" || { echo "FAIL unknown-registry: metadata rewrite found no git source"; exit 1; }
expect_fail unknown-registry sources source-not-allowed git-source 'registry+https://example.invalid/fake-index' "$work/unknown-registry.meta.json"
# 3) copyleft license not on the allow-list → licenses
expect_fail license licenses rejected license 'GPL-3.0-only'
# 4) crate version with a RustSec vulnerability → advisories
expect_fail advisory advisories vulnerability advisory 'RUSTSEC-2021-0003'

echo "cargo-deny fixtures: $passed passed, $failed failed (of $((passed + failed)))"
[ "$failed" -eq 0 ]
