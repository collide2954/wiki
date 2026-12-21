#!/usr/bin/env bash
# D647: each gate fails on a planted fault.
#
# For each gate, the script copies the repository, plants one fault in the
# copy and runs the gate. The test passes when the gate fails. The copies
# share one target folder, so only the changed crates build again.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
export CARGO_TARGET_DIR="${SELFTEST_TARGET:-$root/target/selftest}"
trap 'rm -rf "$work"' EXIT
only="${1:-}"
passed=0
failed=()

fresh() {
    rm -rf "$work/repo"
    mkdir -p "$work/repo"
    (
        cd "$root"
        git ls-files -co --exclude-standard -z | while IFS= read -r -d '' f; do
            if [ -f "$f" ]; then printf '%s\0' "$f"; fi
        done
        git submodule --quiet foreach --recursive \
            'git ls-files -z | while IFS= read -r -d "" f; do printf "%s\0" "$sm_path/$f"; done'
    ) | (cd "$root" && xargs -0 cp --parents -t "$work/repo")
    (cd "$work/repo" && git init -q && git add -A && git -c user.name=t -c user.email=t@t commit -qm "test: base" --no-verify)
}

# expect_fail <gate> <recipe> <command that plants the fault> <pattern>
# The gate must fail, and its output must match the pattern, so that the
# gate fails for the planted reason and not for another one.
expect_fail() {
    local gate=$1 recipe=$2 plant=$3 pattern=$4
    if [ -n "$only" ] && [ "$only" != "$gate" ]; then return; fi
    fresh
    (cd "$work/repo" && bash -c "$plant")
    if (cd "$work/repo" && just $recipe >"$work/$gate.log" 2>&1); then
        echo "FAIL  $gate: the gate passed with the fault"
        failed+=("$gate")
    elif ! grep -qiE "$pattern" "$work/$gate.log"; then
        echo "FAIL  $gate: the gate failed, but not with /$pattern/"
        tail -5 "$work/$gate.log"
        failed+=("$gate")
    else
        echo "ok    $gate"
        passed=$((passed + 1))
    fi
}

lib=crates/text/src/lib.rs

expect_fail toolchain toolchain \
    "sed -i 's/channel = .*/channel = \"stable\"/' rust-toolchain.toml" \
    "recipe .toolchain. failed"
expect_fail actions-pinned actions-pinned \
    "sed -i '0,/uses: [^ ]*/s//uses: actions\/checkout@v4/' .github/workflows/ci.yml" \
    "checkout@v4"
expect_fail registry registry \
    "printf '\n[decisions.D2]\nmilestone = \"M1\"\n' >> docs/enforcement.toml" \
    "D2: milestone M1 has started"
expect_fail registry-unknown-check registry \
    "sed -i 's/just:budgets/just:no-such-recipe/' docs/enforcement.toml" \
    "no recipe no-such-recipe"
expect_fail budgets budgets \
    "sed -i '0,/decisions = \[\"D34\"\]/s//decisions = [\"D99999\"]/' budgets.toml" \
    "D99999"
expect_fail holes holes \
    "sed -i 's|^} // verus!|proof fn planted() { assume(false); }\n} // verus!|' $lib" \
    "holes that VERIFICATION.md does not list"
expect_fail npm-bans npm-bans \
    "sed -i 's/\"devDependencies\": {/\"devDependencies\": {\n    \"react\": \"19.0.0\",/' web/package.json" \
    "names react"
expect_fail commit-msg "commit-msg HEAD~1" \
    "echo x >> README.md && git commit -qam 'added stuff' --no-verify" \
    "type\\(scope\\): summary"
expect_fail commit-prose "commit-prose HEAD~1" \
    "echo x >> README.md && git commit -qam 'fix: add the very important axum route' --no-verify" \
    "Plain\\.(Filler|Spelling)"
expect_fail fmt fmt \
    "printf 'pub fn planted( )->u8{1}\n' >> crates/render/src/lib.rs" \
    "Diff in"
expect_fail lint-unwrap lint \
    "printf '/// Planted.\n#[must_use]\npub fn planted() -> u8 { \"1\".parse().unwrap() }\n' >> crates/render/src/lib.rs" \
    "unwrap_used"
expect_fail lint-unsafe lint \
    "printf '/// Planted.\n#[must_use]\npub fn planted() -> u8 { unsafe { core::mem::zeroed() } }\n' >> crates/render/src/lib.rs" \
    "unsafe"
expect_fail patterns patterns \
    "printf '/// Planted.\npub const PLANTED: &str = \"\xe2\x9c\xa8 done\";\n' >> crates/render/src/lib.rs" \
    "no-emoji-rust"
expect_fail test test \
    "sed -i 's/    start <= pos \&\& pos < end\$/    start <= pos || pos < end/' $lib" \
    "test result: FAILED"
expect_fail coverage coverage \
    "printf '/// Planted.\n#[must_use]\npub fn planted(a: u32) -> u32 {\n    let b = a + 1;\n    let c = b * 2;\n    let d = c / 3;\n    d + b + c\n}\n' >> crates/render/src/lib.rs" \
    "fail-under-lines|coverage.*less than"
expect_fail deny deny \
    "sed -i 's/^\[dependencies\]\$/[dependencies]\nonce_cell = \"1\"/' xtask/Cargo.toml && cargo metadata --format-version 1 >/dev/null" \
    "banned"
expect_fail web-types web \
    "printf 'export const planted: number = \"text\";\n' >> web/src/editor.ts" \
    "TS2322"
expect_fail web-test web \
    "sed -i 's/{ from: 2, to: 5 });/{ from: 2, to: 6 });/' web/src/editor.test.ts" \
    "AssertionError|expected"
expect_fail e2e "e2e chromium" \
    "sed -i 's/>Save</>Store</' crates/server/templates/edit.html" \
    "1 failed"
expect_fail prose prose \
    "printf '\nThe gates are very important.\n' >> README.md" \
    "Plain.Filler"
expect_fail proofs proofs \
    "sed -i 's/    start <= pos \&\& pos < end\$/    start <= pos || pos < end/' $lib" \
    "postcondition not satisfied"
expect_fail mutants mutants \
    "printf '\n/// Planted.\n#[must_use]\npub fn planted(a: u32) -> bool {\n    a > 3\n}\n\n#[cfg(test)]\nmod planted_tests {\n    #[test]\n    fn runs() {\n        let _ = super::planted(1);\n    }\n}\n' >> $lib" \
    "MISSED|missed"
expect_fail fuzz "fuzz 60" \
    "sed -i 's/    start.checked_add(len)\$/    if len > 1000 { None } else { start.checked_add(len) }/' $lib" \
    "panicked|deadly signal"

echo "$passed gates failed on their fault."
if [ ${#failed[@]} -gt 0 ]; then
    echo "These gates did not fail: ${failed[*]}"
    exit 1
fi
