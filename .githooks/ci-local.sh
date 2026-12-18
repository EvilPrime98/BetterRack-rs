#!/usr/bin/env bash
# Local replica of the `windows` job in .github/workflows/ci.yml.
set -u
cd "$(dirname "$0")/.." || exit 2
export CARGO_TERM_COLOR=always

summary=()
failed=0

step() {
  local name="$1" blocking="$2" result=ok
  shift 2
  printf '\n==> %s\n' "$name"
  if ! "$@"; then
    if [ "$blocking" = 1 ]; then result=FAIL; failed=1; else result="warn (non-blocking)"; fi
  fi
  summary+=("$name: $result")
}

step "windows: Format" 1 cargo fmt --all --check
step "windows: Black-box cases" 1 bash tests/run.sh
step "windows: Test" 1 cargo test --locked --workspace
step "windows: Clippy" 0 cargo clippy --locked --workspace --all-targets -- -D warnings

printf '\n==> Summary\n'
printf '%s\n' "${summary[@]}"
exit "$failed"
