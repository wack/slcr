#!/bin/sh
# `cargo nextest`, for prebuilt-test.sh: runs tests from the build it
# made, which PREBUILT_TESTS_DIR holds, and never builds. cargo-insta
# runs it in place of `cargo nextest` (INSTA_CARGO_NEXTEST_BIN), as
#
#   prebuilt-nextest.sh run [CARGO OPTIONS] -- [TEST ARGS]
#
# Nextest rejects cargo's build options when it reuses a build, so the
# ones a validator gives become what they mean against that build:
#
#   --test NAME      the filter `kind(test) & binary(=NAME)`, for a
#                    NAME of letters, digits, `_`, and `-` alone
#   --lib            the filter `kind(lib)`
#   --features LIST  nothing, once each feature is checked to be one
#                    the build has on (PREBUILT_TESTS_FEATURES)
#
# Every other option, and everything after `--`, is nextest's own.
set -eu
# No argument is ever a pattern.
set -f

die() {
    printf 'prebuilt-nextest: %s\n' "$*" >&2
    exit 1
}

: "${PREBUILT_TESTS_DIR:?is set by prebuilt-test.sh, which runs this}"
: "${PREBUILT_TESTS_FEATURES:?is set by prebuilt-test.sh, which runs this}"
[ "${1-}" = run ] || die "usage: prebuilt-nextest.sh run [OPTIONS] [-- TEST ARGS]"
shift

# The build has every feature of `$1`, a list separated by commas or
# spaces.
check_features() {
    for feature in $(printf '%s\n' "$1" | tr ',' ' '); do
        case " $PREBUILT_TESTS_FEATURES " in
        *" $feature "*) ;;
        *) die "the tests are built with \`--features $PREBUILT_TESTS_FEATURES\`, which lacks \`$feature\`; add it to prebuilt-test.sh's" ;;
        esac
    done
}

# Rewrite the arguments in place: each one is taken from the front and
# its translation appended at the back.
remaining=$#
while [ "$remaining" -gt 0 ]; do
    arg=$1
    shift
    remaining=$((remaining - 1))
    case $arg in
    --test | --features)
        [ "$remaining" -gt 0 ] || die "$arg takes a value"
        value=$1
        shift
        remaining=$((remaining - 1))
        ;;
    --test=* | --features=*)
        value=${arg#*=}
        arg=${arg%%=*}
        ;;
    esac
    case $arg in
    --test)
        # It goes into a filter expression, so nothing in it may be one.
        case $value in
        '' | *[!A-Za-z0-9_-]*) die "\`$value\` isn't a test target's name: letters, digits, \`_\`, and \`-\` alone" ;;
        esac
        set -- "$@" -E "kind(test) & binary(=$value)"
        ;;
    --lib) set -- "$@" -E "kind(lib)" ;;
    --features) check_features "$value" ;;
    --)
        set -- "$@" --
        while [ "$remaining" -gt 0 ]; do
            set -- "$@" "$1"
            shift
            remaining=$((remaining - 1))
        done
        ;;
    *) set -- "$@" "$arg" ;;
    esac
done

exec cargo nextest run \
    --binaries-metadata "$PREBUILT_TESTS_DIR/binaries.json" \
    --cargo-metadata "$PREBUILT_TESTS_DIR/cargo-metadata.json" \
    "$@"
