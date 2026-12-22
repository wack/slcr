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
# fails a validator that asks for one this build lacks). It is out of
# date when it never ran, when any file git lists (tracked, or untracked
# and not ignored) is newer than it, or when `target/debug/slcr`, which
# the CLI tests spawn, isn't the build's own: any cargo command that
# builds the binary, such as `cargo run`, replaces it. A build that
# failed fails every validator, without building again, until a file
# changes. Its state lives in the target directory, so `cargo clean`
# resets it.
set -eu

# The features the shared build turns on.
features=schemars

tools=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
root=$(dirname -- "$tools")
self="$tools/prebuilt-test.sh"

die() {
    echo "prebuilt-test: $*" >&2
    exit 1
}

target=$(cargo metadata --no-deps --format-version 1 --offline --manifest-path "$root/Cargo.toml" |
    sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
[ -n "$target" ] || die "couldn't find the target directory with \`cargo metadata\`"
dir="$target/debug/prebuilt-tests"
# The last build's outcome, `ok` or `failed`, with the modification time
# of when it started, so that a file changed while it ran is newer.
stamp="$dir/stamp"
log="$dir/build.log"
# The binary the CLI tests spawn (`CARGO_BIN_EXE_slcr`), and a file with
# the modification time it had when the build finished. Cargo keeps a
# binary's modification time when it copies or links it there.
bin="$target/debug/slcr"
bin_ref="$dir/slcr.mtime"

# Prints why the build is out of date, or nothing when it is fresh: when
# it succeeded and `target/debug/slcr` is its own, or when it failed, as
# it will again until a file changes.
stale_reason() {
    if [ ! -f "$stamp" ]; then
        echo "the tests haven't been built"
        return
    fi
    # A tracked file that was deleted is listed too, and `find`, failing,
    # names it. The inner shell expands its own `$0` and `$@`.
    # shellcheck disable=SC2016
    newer=$(cd "$root" && git ls-files -z --cached --others --exclude-standard |
        xargs -0 -r sh -c 'exec find "$@" -prune -newer "$0" -print 2>&1' "$stamp" 2>/dev/null)
    if [ -n "$newer" ]; then
        echo "$newer" | sed -n '1s/^/a file changed since the last build: /p'
        return
    fi
    [ "$(cat "$stamp")" = ok ] || return 0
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
    reason=$(stale_reason)
    [ -n "$reason" ] || return 0
    echo "prebuilt-test: building the tests with \`--features $features\`, because $reason (log: $log)" >&2
    : >"$dir/started"
    if (
        cd "$root" &&
            cargo nextest list --locked --features "$features" \
                --list-type binaries-only --message-format json >"$dir/binaries.json.new" &&
            cargo metadata --locked --format-version 1 >"$dir/cargo-metadata.json.new"
    ) >"$log" 2>&1 && [ -f "$bin" ]; then
        mv "$dir/binaries.json.new" "$dir/binaries.json"
        mv "$dir/cargo-metadata.json.new" "$dir/cargo-metadata.json"
        touch -r "$bin" "$bin_ref"
        status=ok
    else
        status=failed
    fi
    # Published last, so a validator that sees the stamp sees the rest.
    echo "$status" >"$dir/stamp.new"
    touch -r "$dir/started" "$dir/stamp.new"
    mv "$dir/stamp.new" "$stamp"
}

if [ "${1-}" = --locked-build ]; then
    build
    exit
fi

[ -n "${1-}" ] || die "usage: prebuilt-test.sh insta|nextest ARGS..."
git -C "$root" rev-parse --is-inside-work-tree >/dev/null 2>&1 ||
    die "$root isn't a git work tree, which this needs to tell whether the tests are up to date"
mkdir -p "$dir"

# Run the test once the build is fresh. Otherwise build it, holding a
# lock so that only one validator builds at a time, or, while another
# holds the lock, wait for it. The lock is flock(2)'s, through perl,
# which macOS and Linux both have (macOS has no flock(1)): the kernel
# releases it when its holder dies, so a validator killed mid-build, as
# `slcr check` kills every validator on Ctrl-C, leaves no stale lock.
builds=0
while :; do
    reason=$(stale_reason)
    if [ -z "$reason" ]; then
        if [ "$(cat "$stamp")" = ok ]; then
            break
        fi
        tail -n 60 "$log" >&2
        die "building the tests failed (log: $log); they are rebuilt once a file changes, or $stamp is deleted"
    fi
    # Twice, in case a file changed while it built.
    [ "$builds" -lt 2 ] || die "the tests are still out of date after building them: $reason"
    set +e
    perl -MFcntl=:flock -e '
        my $lock = shift;
        open(my $fh, ">>", $lock) or die "prebuilt-test: can'\''t open $lock: $!\n";
        flock($fh, LOCK_EX | LOCK_NB) or exit 75;
        system(@ARGV) == -1 and die "prebuilt-test: can'\''t run sh: $!\n";
        exit($? & 127 ? 128 + ($? & 127) : $? >> 8);
    ' "$dir/lock" sh "$self" --locked-build
    status=$?
    set -e
    case $status in
    0) builds=$((builds + 1)) ;;
    75) sleep 0.5 ;;
    *) die "building the tests failed (exit $status)" ;;
    esac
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
