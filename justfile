# Tasks of the project (D165). `just ci` runs every gate (D8, D647).

set shell := ["bash", "-euo", "pipefail", "-c"]

rust := "1.100.1"
verus_version := "0.2026.12.13.c2ee748"
verus_sha256 := "89abcab3d7c28414c3f6b8a438e67a5d1f45d4432e67a6f565130be60d76e865"
verus_dir := env("HOME") / ".cache/wiki-tools/verus" / verus_version / "verus-x86-linux"
vale_version := "3.31.0"
# D29: the open fonts, pinned by version and SHA-256 of each package.
fonts_version := "5.3.2"
fonts_sha256 := "source-serif-4:78a93c15ee0ba92457f5364e04cc5caa2428d258268337135af0b1f6116c7e39 source-sans-3:099695dd1c15b84df121fc4ee650558c6b0b7bb41889a5ad8181143ab381850c source-code-pro:0aa077a9fb1a7d361c1ff7b8269c9023c43b65bfa6a40a34f98a594cffa10be4"

# D706: commit messages after this tag pass Vale. Older ones are history.
prose_since := "v2026.12.20.2"
# D120: the data of the parser tables, pinned by SHA-256.
unicode_version := "17.0.0"
unicode_sha256 := "2e1efc1dcb59c575eedf5ccae60f95229f706ee6d031835247d843c11d96470c"
entities_sha256 := "d741d877ac77c4194c4ad526b5b4a19aef8dfe411ab840a466891cdbb9f362e6"
database_url := env("DATABASE_URL", "postgres://wiki:wiki@127.0.0.1:5432/wiki")
pg_data := justfile_directory() / "target/pgdata"

export DATABASE_URL := database_url

# List the tasks.
default:
    @just --list

# Every gate, in the order of cost. CI runs the same gates as jobs.
ci: toolchain actions-pinned registry budgets holes npm-bans commit-msg commit-prose fmt lint patterns test coverage deny vet web e2e prose proofs mutants fuzz

# The fast gates, for the pre-push hook.
quick: toolchain actions-pinned registry budgets holes npm-bans fmt lint patterns test

# D157, D660: the toolchain pin and the Rust version of Verus agree.
toolchain:
    grep -qx 'channel = "{{rust}}"' rust-toolchain.toml

# D169: each action in a workflow is pinned by a full commit SHA.
actions-pinned:
    ! grep -rnE '^\s*-?\s*uses:\s' .github/workflows | grep -vE 'uses:\s+[^@]+@[0-9a-f]{40}(\s|$)'

# D496 to D499: the registry matches the enforcement map.
registry:
    cargo run -q -p xtask -- check-registry

# Write docs/decisions.toml from the private decision log, which is split by subject.
registry-update +logs=(env("HOME") / "kb/notes/wiki/wiki-*-decisions.qmd"):
    cargo run -q -p xtask -- registry {{logs}}

# D34, D500: the budget file.
budgets:
    cargo run -q -p xtask -- check-budgets
    cargo test -q --release --locked -p wiki-render --test budget -- --ignored --nocapture
    cargo test -q --release --locked -p wiki-search --test budget -- --ignored --nocapture

# D656: the holes in the proofs match VERIFICATION.md.
holes:
    cargo run -q -p xtask -- check-holes

# D503: the npm part of the ban list.
npm-bans:
    cargo run -q -p xtask -- check-npm-bans

# D11, D507, D515: the commit messages from `base` to HEAD.
commit-msg base="HEAD~1":
    #!/usr/bin/env bash
    set -euo pipefail
    msg=$(mktemp)
    if ! git rev-parse -q --verify "{{base}}" >/dev/null; then range=HEAD; else range="{{base}}..HEAD"; fi
    for c in $(git rev-list --no-merges "$range"); do
        git log -1 --format=%B "$c" > "$msg"
        cargo run -q -p xtask -- check-commit "$msg" || { echo "in commit $c"; exit 1; }
    done

# D706: the prose of the commit messages from `base` to HEAD.
commit-prose base="HEAD~1":
    #!/usr/bin/env bash
    set -euo pipefail
    msg=$(mktemp)
    if ! git rev-parse -q --verify "{{base}}" >/dev/null; then range=HEAD; else range="{{base}}..HEAD"; fi
    since=()
    if git rev-parse -q --verify "{{prose_since}}^{commit}" >/dev/null; then since=("^{{prose_since}}"); fi
    for c in $(git rev-list --no-merges "$range" "${since[@]}"); do
        git log -1 --format=%B "$c" > "$msg"
        scripts/commit-prose.sh "$msg" || { echo "in commit $c"; exit 1; }
    done

fmt:
    cargo fmt --all -- --check

# D8: Clippy at the pedantic level, warnings as errors, no unsafe code.
lint:
    cargo clippy --workspace --all-targets --locked -- -D warnings

# D504: forbidden code patterns.
patterns:
    ast-grep scan --error

test:
    cargo test --workspace --locked

# D8: at least 95 percent of the lines of the product crates.
coverage:
    cargo llvm-cov --workspace --exclude xtask --locked --fail-under-lines 95

# D158, D503
deny:
    cargo deny --locked check

# D158: an audit for each crate.
vet:
    cargo vet --locked

# D163: each mutant of a core crate dies.
# The parser has over 1,000 mutants, so a push tests those in the lines
# changed since `base`, and the nightly run (`just mutants all`) tests all.
mutants base="HEAD":
    #!/usr/bin/env bash
    set -euo pipefail
    cargo mutants --package wiki-text --no-shuffle -- --locked
    cargo mutants --package wiki-diff --test-package wiki-diff,wiki-render --no-shuffle -- --locked
    cargo mutants --package wiki-sync --no-shuffle -- --locked
    parser=(cargo mutants --package wiki-markdown --test-package wiki-markdown,wiki-render --no-shuffle)
    if [ "{{base}}" = "all" ] || ! git rev-parse -q --verify "{{base}}^{commit}" >/dev/null; then
        "${parser[@]}" -j 4 -- --locked
        exit 0
    fi
    diff=$(mktemp)
    trap 'rm -f "$diff"' EXIT
    git diff "{{base}}" -- crates/markdown > "$diff"
    if [ -s "$diff" ]; then
        "${parser[@]}" --in-diff "$diff" -- --locked
    else
        echo "No change in crates/markdown since {{base}}."
    fi

# D162: a short fuzz run of each target. The nightly runs last for hours.
fuzz seconds="30":
    cd fuzz && for t in $(cargo +nightly fuzz list); do cargo +nightly fuzz run --target x86_64-unknown-linux-gnu "$t" -- -max_total_time={{seconds}}; done

# D164, D260: lint, types and unit tests of the TypeScript.
web:
    cd web && npm ci --no-audit --no-fund && npx biome ci . && npx tsc --noEmit && npx vitest run --coverage

# D164, D498: browser tests against a real server and database. They need
# `just db` and the browsers from `npx playwright install`.
e2e *projects:
    #!/usr/bin/env bash
    set -euo pipefail
    projects="{{projects}}"
    if [ -n "${PW_BROWSER_LIBS:-}" ] && [ -z "$projects" ]; then
        # PW_BROWSER_LIBS names a folder of system libraries for a machine
        # that has none. Such a folder supplies those of Chromium only. CI
        # runs all three browsers.
        projects=chromium
        echo "Chromium only here. CI runs Firefox and WebKit."
    fi
    args=()
    for p in $projects; do args+=("--project=$p"); done
    cd web
    [ -d node_modules ] || npm ci --no-audit --no-fund
    # The server puts the editor bundle into its binary when it is built.
    npm run build
    npx playwright test "${args[@]}" --grep-invert @timing
    # Tests of a time budget run one at a time, so no other test takes the
    # processor from them.
    npx playwright test "${args[@]}" --grep @timing --workers=1

# D12: Vale with the Plain rules.
prose:
    test -f vale/styles/Plain/Vocabulary.yml || { echo "the vale submodule is missing: git submodule update --init"; exit 1; }
    vale README.md VERIFICATION.md CONTRIBUTING.md docs

# D660: install the pinned Verus release and check its SHA-256.
verus-install:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -x "{{verus_dir}}/verus" ]; then exit 0; fi
    dir=$(dirname "{{verus_dir}}"); mkdir -p "$dir"; cd "$dir"
    zip="verus-{{verus_version}}-x86-linux.zip"
    curl -sSfLO "https://github.com/verus-lang/verus/releases/download/release/{{verus_version}}/$zip"
    echo "{{verus_sha256}}  $zip" | sha256sum -c -
    python3 -I -c "import sys, zipfile; zipfile.ZipFile(sys.argv[1]).extractall('.')" "$zip"
    chmod +x "{{verus_dir}}"/{verus,rust_verify,z3,cargo-verus}

# D120: regenerate the Unicode and entity tables of the parser.
# D29: gets the font packages, checks them, and writes the font files,
# their licenses, static/fonts.css and src/fonts.rs of the server. The
# output is committed, so a build needs no network.
fonts:
    #!/usr/bin/env bash
    set -euo pipefail
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    for pair in {{fonts_sha256}}; do
        name=${pair%%:*}
        sum=${pair#*:}
        curl -sSfL "https://registry.npmjs.org/@fontsource/$name/-/$name-{{fonts_version}}.tgz" -o "$tmp/$name.tgz"
        echo "$sum  $tmp/$name.tgz" | sha256sum -c --quiet
        mkdir "$tmp/$name"
        tar -xzf "$tmp/$name.tgz" -C "$tmp/$name"
    done
    rm -rf crates/server/static/fonts
    cargo run -q -p xtask -- gen-fonts "$tmp" crates/server {{fonts_version}}

tables:
    #!/usr/bin/env bash
    set -euo pipefail
    dir=$(mktemp -d)
    trap 'rm -rf "$dir"' EXIT
    curl -sSfL -o "$dir/UnicodeData.txt" "https://www.unicode.org/Public/{{unicode_version}}/ucd/UnicodeData.txt"
    curl -sSfL -o "$dir/entities.json" "https://html.spec.whatwg.org/entities.json"
    printf '%s  %s\n%s  %s\n' "{{unicode_sha256}}" "$dir/UnicodeData.txt" "{{entities_sha256}}" "$dir/entities.json" | sha256sum -c --quiet -
    header="Sources: UnicodeData.txt of Unicode {{unicode_version}} (SHA-256 {{unicode_sha256}})
    and entities.json of the WHATWG HTML standard (SHA-256 {{entities_sha256}})."
    cargo run -q -p xtask -- gen-tables "$dir/UnicodeData.txt" "$dir/entities.json" "$header" crates/markdown/src/tables.rs
    rustfmt --edition 2024 crates/markdown/src/tables.rs

# D654, D661: Verus proofs, with a time limit for the whole job.
proofs: verus-install
    #!/usr/bin/env bash
    set -euo pipefail
    export PATH="{{verus_dir}}:$PATH"
    for crate in crates/text crates/markdown crates/diff; do
        (cd "$crate" && timeout 1800 cargo verus verify)
    done

# D646: a git bundle of all branches and tags, for a second place.
bundle dest=(env("HOME") / "wiki-bundles"):
    mkdir -p {{dest}} && git bundle create {{dest}}/wiki-$(date +%Y-%m-%d).bundle --all

# D647: each gate fails on a planted fault.
selftest:
    scripts/selftest.sh

# D165: start the test database. Docker when it works, else a local PostgreSQL 19.
db:
    #!/usr/bin/env bash
    set -euo pipefail
    if docker info >/dev/null 2>&1; then docker compose up -d --wait postgres; exit 0; fi
    command -v pg_ctl >/dev/null || { echo "no Docker and no pg_ctl: install PostgreSQL 19"; exit 1; }
    if [ ! -d "{{pg_data}}" ]; then
        initdb -D "{{pg_data}}" -U wiki --auth=trust --no-instructions >/dev/null
    fi
    if ! pg_ctl -D "{{pg_data}}" status >/dev/null 2>&1; then
        pg_ctl -D "{{pg_data}}" -l "{{pg_data}}/log" -o "-k {{pg_data}} -h 127.0.0.1 -p 5432" -w start >/dev/null
    fi
    psql -h 127.0.0.1 -U wiki -d postgres -tAc "select 1 from pg_database where datname = 'wiki'" | grep -q 1 \
        || createdb -h 127.0.0.1 -U wiki wiki
    echo "database ready at {{database_url}}"

# Stop the local test database.
db-stop:
    pg_ctl -D "{{pg_data}}" stop -m fast

# Use the hooks of the repository.
hooks:
    git config core.hooksPath .githooks
