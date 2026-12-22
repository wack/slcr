#!/bin/sh
# Runs one of this repository's tests against binaries that are already
# built, building them first, once, if they are out of date. The
# repository's own tool descriptors (cargo-insta, cargo-insta-features,
# cargo-nextest-lib) run every validator through it:
#
#   prebuilt-test.sh insta ARGS...    runs `cargo insta ARGS...`, whose
#                                     nextest runs are prebuilt-nextest.sh's
#   prebuilt-test.sh nextest ARGS...  runs `prebuilt-nextest.sh ARGS...`
#
# `slcr check` runs many validators at once. When each ran cargo, every
# cargo that needed the `slcr` binary replaced `target/debug/slcr`, even
# with nothing to rebuild, and a test that spawned it at that moment
# failed to find it. Here, only one validator builds, while the others
# wait, and none runs a test until the build is done; after that no
# validator runs cargo to build anything, so nothing replaces a binary
# while a test runs, unless the sources change mid-check.
#
# The build is every test binary of the root package, and the `slcr`
# binary its CLI tests spawn, with $features on: one build that every
# validator shares, whatever features it asks for (prebuilt-nextest.sh
# fails a validator that asks for one this build lacks). Its inputs are
# the files git lists (tracked, or untracked and not ignored) that exist.
# It is out of date when it never ran, when another checkout made it,
# when a file was added to or removed from its inputs or one of them is
# newer than it, or when `target/debug/slcr`, which the CLI tests spawn,
# isn't the build's own: any cargo command that builds the binary, such
# as `cargo run`, replaces it. A build that failed fails every validator,
# without building again, until its inputs change. Its state lives in the
# target directory, so `cargo clean` resets it.
set -eu

# The features the shared build turns on.
features=schemars

tools=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)
root=$(dirname -- "$tools")
self="$tools/prebuilt-test.sh"

die() {
    printf 'prebuilt-test: %s\n' "$*" >&2
    exit 1
}

target=$(cargo metadata --no-deps --format-version 1 --offline --manifest-path "$root/Cargo.toml" |
    sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
[ -n "$target" ] || die "couldn't find the target directory with \`cargo metadata\`"
dir="$target/debug/prebuilt-tests"
# The last build's outcome, `ok` or `failed`, then the root of the
# checkout it built, with the modification time of when it started, so
# that a file changed while it ran is newer. It is removed before a build
# replaces anything, and written once everything else is in place.
stamp="$dir/stamp"
# The last build's inputs, as `inputs` lists them when it started.
recorded="$dir/inputs"
log="$dir/build.log"
binaries="$dir/binaries.json"
metadata="$dir/cargo-metadata.json"
# The binary the CLI tests spawn (`CARGO_BIN_EXE_slcr`), and a file with
# the modification time it had when the build finished. Cargo keeps a
# binary's modification time when it copies or links it there.
bin="$target/debug/slcr"
bin_ref="$dir/slcr.mtime"

# Prints the build's inputs, relative to the root, each with a leading
# `./` so that none reads as an option, and sorted: the files git lists
# that exist. Fails if git does, or if git quotes a name (one holding `"`,
# `\`, a tab, or a newline), which would be read wrong.
inputs() {
    names=$(cd "$root" && git -c core.quotePath=false ls-files --cached --others --exclude-standard) ||
        return
    quoted=$(printf '%s\n' "$names" | sed -n '/^"/{p;q;}')
    if [ -n "$quoted" ]; then
        printf 'prebuilt-test: git quotes the name %s, which this can'\''t read; rename it, or have git ignore it\n' "$quoted" >&2
        return 1
    fi
    printf '%s\n' "$names" | (
        cd "$root" &&
            while IFS= read -r name; do
                if [ -e "./$name" ]; then
                    printf './%s\n' "$name"
                fi
            done
    ) | LC_ALL=C sort -u
}

# Prints why the build is out of date, or nothing when it is fresh: when
# it succeeded and `target/debug/slcr` is its own, or when it failed, as
# it will again until its inputs change. Fails if it can't tell.
stale_reason() {
    if [ ! -f "$stamp" ]; then
        echo "the tests haven't been built"
        return
    fi
    if [ "$(sed -n 2p "$stamp")" != "$root" ]; then
        echo "another checkout, $(sed -n 2p "$stamp"), built them last"
        return
    fi
    current=$(inputs) || return
    if [ "$current" != "$(cat "$recorded" 2>/dev/null)" ]; then
        echo "a file was added, removed, or renamed since the last build"
        return
    fi
    # The inner shell expands its own `$0` and `$@`.
    # shellcheck disable=SC2016
    if ! newer=$(printf '%s\n' "$current" | tr '\n' '\0' | (cd "$root" &&
        xargs -0 -r sh -c 'exec find "$@" -prune -newer "$0" -print' "$stamp" 2>/dev/null)); then
        echo "couldn't compare the files' modification times with the last build's"
        return
    fi
    if [ -n "$newer" ]; then
        printf '%s\n' "$newer" | sed -n '1s/^/a file changed since the last build: /p'
        return
    fi
    [ "$(sed -n 1p "$stamp")" = ok ] || return 0
    if [ ! -f "$binaries" ] || [ ! -f "$metadata" ]; then
        echo "the last build's metadata is missing"
        return
    fi
    if [ ! -f "$bin" ]; then
        echo "$bin is missing"
        return
    fi
    # `find -newer` fails, printing why, if either file is missing.
    if [ -n "$(find "$bin" -newer "$bin_ref" 2>&1)" ] ||
        [ -n "$(find "$bin_ref" -newer "$bin" 2>&1)" ]; then
        echo "another build replaced $bin"
    fi
}

# Holding the lock: build, unless another validator just did.
build() {
    reason=$(stale_reason) || die "couldn't tell whether the tests are up to date"
    [ -n "$reason" ] || return 0
    echo "prebuilt-test: building the tests with \`--features $features\`, because $reason (log: $log)" >&2
    # Nothing vouches for the build while it is replaced. What a builder
    # killed mid-build left is removed too.
    rm -f "$stamp" "$binaries.new" "$metadata.new"
    : >"$dir/started"
    inputs >"$dir/inputs.new" || die "couldn't list the files git lists"
    if (
        cd "$root" &&
            cargo nextest list --locked --features "$features" \
                --list-type binaries-only --message-format json >"$binaries.new" &&
            cargo metadata --locked --format-version 1 >"$metadata.new"
    ) >"$log" 2>&1 && [ -f "$bin" ]; then
        mv "$binaries.new" "$binaries"
        mv "$metadata.new" "$metadata"
        touch -r "$bin" "$bin_ref"
        status=ok
    else
        rm -f "$binaries.new" "$metadata.new"
        status=failed
    fi
    mv "$dir/inputs.new" "$recorded"
    printf '%s\n%s\n' "$status" "$root" >"$stamp.new"
    touch -r "$dir/started" "$stamp.new"
    mv "$stamp.new" "$stamp"
}

if [ "${1-}" = --locked-build ]; then
    build
    exit
fi

[ -n "${1-}" ] || die "usage: prebuilt-test.sh insta|nextest ARGS..."
# The descriptors run a validator in the nearest directory that holds a
# Cargo.toml, which is another package's for a validator file inside it.
[ "$(pwd -P)" = "$root" ] ||
    die "this runs only the tests of the package at $root, but the validator runs in $(pwd -P), the nearest directory with a Cargo.toml"
git -C "$root" rev-parse --is-inside-work-tree >/dev/null 2>&1 ||
    die "$root isn't a git work tree, which this needs to tell whether the tests are up to date"
mkdir -p "$dir"

# The lock helper, compiled from tools/build-lock.rs and named by the
# checksum of the source it was compiled from, build-lock-CRC-SIZE, so a
# helper is reused only for the very same source, whichever checkout
# compiled it. It is compiled with plain rustc, run from the root so that
# rust-toolchain.toml applies, never with cargo, which would replace
# target/debug/slcr. Each validator compiles a copy of the source, named
# by that copy's checksum, in a scratch directory of its own
# (build-lock-scratch.PID), and moves the result into place, so
# validators compiling it at once, or a source edited meanwhile, are
# harmless. Helpers for older sources are left for `cargo clean`, as
# another validator may be about to run one.
helper_source="$tools/build-lock.rs"

# The name of the helper compiled from the source on stdin.
helper_for() {
    sum=$(cksum) || die "couldn't checksum the lock helper's source, $helper_source"
    sum=$(printf '%s' "$sum" | tr -s ' \t' '--')
    [ -n "$sum" ] || die "couldn't checksum the lock helper's source, $helper_source"
    helper="$dir/build-lock-$sum"
}

compile_helper() {
    helper_for <"$helper_source"
    if [ -x "$helper" ]; then
        return
    fi
    scratch="$dir/build-lock-scratch.$$"
    rm -rf "$scratch"
    mkdir "$scratch"
    cp "$helper_source" "$scratch/build-lock.rs" || die "couldn't copy $helper_source"
    helper_for <"$scratch/build-lock.rs"
    if [ ! -x "$helper" ]; then
        if ! (cd "$root" && rustc --edition 2024 --crate-name build_lock -o "$scratch/build-lock" "$scratch/build-lock.rs") >"$scratch/log" 2>&1; then
            cat "$scratch/log" >&2
            rm -rf "$scratch"
            die "couldn't compile the lock helper, $helper_source, with rustc"
        fi
        mv -f "$scratch/build-lock" "$helper"
    fi
    rm -rf "$scratch"
}

# How long a validator waits for the lock, in seconds
# (PREBUILT_TESTS_PATIENCE, default 15 minutes): well beyond a build from
# scratch.
patience=${PREBUILT_TESTS_PATIENCE:-900}
waiting_since=

# Run the test once the build is fresh. Otherwise build it holding the
# lock on target/debug/prebuilt-tests/lock, so that only one validator
# builds at a time, or, while another holds it, wait for it and look
# again. The kernel releases the lock once the build and everything it
# started have exited, so a validator killed mid-build, as `slcr check`
# kills every validator on Ctrl-C, leaves no stale lock.
builds=0
while :; do
    reason=$(stale_reason) || die "couldn't tell whether the tests are up to date"
    if [ -z "$reason" ]; then
        if [ "$(sed -n 1p "$stamp")" = ok ]; then
            break
        fi
        tail -n 60 "$log" >&2
        die "building the tests failed (log: $log); they are rebuilt once a file changes, or $stamp is deleted"
    fi
    # Twice, in case a file changed while it built.
    [ "$builds" -lt 2 ] || die "the tests are still out of date after building them: $reason"
    compile_helper
    set +e
    "$helper" "$dir/lock" sh "$self" --locked-build
    status=$?
    set -e
    case $status in
    0) builds=$((builds + 1)) ;;
    75)
        now=$(date +%s)
        waiting_since=${waiting_since:-$now}
        [ $((now - waiting_since)) -le "$patience" ] ||
            die "waited more than $patience seconds for the lock on $dir/lock; if no build is running, find what holds it open"
        sleep 0.5
        ;;
    *) die "couldn't build the tests (exit $status)" ;;
    esac
done

# Clear every insta variable the caller set: some turn a mismatched
# snapshot green (INSTA_FORCE_PASS), write snapshots (INSTA_FORCE_UPDATE,
# INSTA_FORCE_UPDATE_SNAPSHOTS, INSTA_PENDING_DIR), or compare against
# other files (INSTA_WORKSPACE_ROOT, INSTA_GLOB_FILTER). cargo-insta sets
# what it needs itself.
for name in $(env | sed -n 's/^\(INSTA_[A-Za-z0-9_]*\)=.*/\1/p'); do
    unset "$name"
done
export PREBUILT_TESTS_DIR="$dir" PREBUILT_TESTS_FEATURES="$features"
case $1 in
insta)
    shift
    INSTA_CARGO_NEXTEST_BIN="$tools/prebuilt-nextest.sh"
    export INSTA_CARGO_NEXTEST_BIN
    exec cargo insta "$@"
    ;;
nextest)
    shift
    exec "$tools/prebuilt-nextest.sh" "$@"
    ;;
*) die "usage: prebuilt-test.sh insta|nextest ARGS..." ;;
esac
