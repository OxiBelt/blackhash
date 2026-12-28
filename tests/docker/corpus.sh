#!/usr/bin/env bash
# Exercise the packaged converter with synthetic files in a disposable volume.
# Usage: bash tests/docker/corpus.sh IMAGE
# Standard output contains only deterministic digests for the E2E parity check.
set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo "usage: bash tests/docker/corpus.sh IMAGE" >&2
  exit 2
fi
image="$1"
work="$(mktemp -d)"
volume=""
sequence=0

cleanup() {
  local status=$? container cid_file
  trap - EXIT
  for cid_file in "$work"/container-*.cid; do
    [[ -f "$cid_file" ]] || continue
    container="$(<"$cid_file")"
    [[ "$container" =~ ^[0-9a-f]{64}$ ]] || continue
    docker container rm --force "$container" > /dev/null 2>&1 || true
  done
  if [[ -n "$volume" ]] && ! docker volume rm "$volume" > /dev/null; then
    echo "corpus checks: failed to remove the fixture volume" >&2
    status=1
  fi
  rm -rf "$work"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

volume="$(docker volume create --label blackhash.test=corpus)"

run_user() {
  local uid="$1"
  shift
  sequence=$((sequence + 1))
  docker run --rm -i \
    --cidfile "$work/container-$sequence.cid" \
    --network none \
    --read-only \
    --tmpfs /tmp:rw,nosuid,nodev,size=16m,mode=1777 \
    --cap-drop ALL \
    --security-opt no-new-privileges \
    --user "$uid:$uid" \
    --mount "type=volume,src=$volume,dst=/fixtures,volume-nocopy" \
    "$image" "$@"
}

# Root only changes the mode of the newly created volume. No chown or extra
# capability is needed: each test user creates its own files in later runs.
run_user 0 sh -eu -c 'chmod 0777 /fixtures'

echo "corpus checks: normal conversion, regeneration, and failures" >&2
run_user 65532 sh -eu <<'CHECKS'
umask 077
mkdir /fixtures/private
cd /fixtures/private
printf 'SYNTHETIC-CORPUS-SENTINEL\n' > sentinel
cp sentinel expected-sentinel
# Two records: lengths 2 and 3, category masks 4 and 8, benign ASCII bytes.
printf '\002\000\000\000\004ab\003\000\000\000\010cde' > corpus.bin
printf '\004\010' > expected-labels
: > empty.bin
printf '\002\000' > bad-header.bin
printf '\003\000\000\000\004ab' > bad-payload.bin

expect_failure() {
  expected=$1
  shift
  status=0
  "$@" > /tmp/converter.out 2> /tmp/converter.err || status=$?
  if [ "$status" -ne "$expected" ]; then
    echo "corpus checks: expected exit $expected, got $status" >&2
    exit 1
  fi
  if grep -q panicked /tmp/converter.err; then
    echo "corpus checks: converter panicked" >&2
    exit 1
  fi
}

fingerprint_corpus corpus.bin features.x labels.y > /tmp/count
grep -qx 2 /tmp/count
test "$(wc -c < features.x)" -eq 6144
cmp -s labels.y expected-labels
grep -q '^layout_version ' features.x.meta
grep -q '^library_requirement ' features.x.meta
for output in features.x labels.y features.x.meta; do
  test -f "$output" && test ! -L "$output"
  test "$(stat -c %a "$output")" = 600
done
sha256sum features.x labels.y features.x.meta > expected.sha256

fingerprint_corpus empty.bin features.x labels.y > /tmp/count
grep -qx 0 /tmp/count
test ! -s features.x && test ! -s labels.y
fingerprint_corpus corpus.bin features.x labels.y > /tmp/count
grep -qx 2 /tmp/count
sha256sum --check --status expected.sha256

for malformed in bad-header.bin bad-payload.bin; do
  expect_failure 1 fingerprint_corpus "$malformed" features.x labels.y
  sha256sum --check --status expected.sha256
done
expect_failure 2 fingerprint_corpus
expect_failure 1 fingerprint_corpus missing.bin features.x labels.y
sha256sum --check --status expected.sha256
mkdir nonregular.x
expect_failure 1 fingerprint_corpus corpus.bin nonregular.x other.y
test ! -e nonregular.x.meta && test ! -e other.y
mkdir readonly
chmod 0500 readonly
expect_failure 1 fingerprint_corpus corpus.bin readonly/features.x readonly/labels.y
test ! -e readonly/features.x.meta
chmod 0700 readonly
cmp -s sentinel expected-sentinel
CHECKS

echo "corpus checks: separate user cannot access private files" >&2
run_user 65533 sh -eu <<'CHECKS'
if [ -r /fixtures/private/sentinel ] || [ -w /fixtures/private/sentinel ]; then
  echo "corpus checks: private fixture is accessible to the other user" >&2
  exit 1
fi
if (printf 'UNEXPECTED-WRITE\n' > /fixtures/private/sentinel) 2> /dev/null; then
  echo "corpus checks: direct private-file write unexpectedly succeeded" >&2
  exit 1
fi
if ln -s sentinel /fixtures/private/features.x.meta.partial 2> /dev/null; then
  echo "corpus checks: private-directory write unexpectedly succeeded" >&2
  exit 1
fi
# Final-output links must be refused. A leftover old temporary name must
# never be opened or removed by the converter.
ln -s private/sentinel /fixtures/feature-link.x
ln -s private/sentinel /fixtures/label-link.y
ln -s private/sentinel /fixtures/metadata-link.x.meta
ln -s private/sentinel /fixtures/legacy.x.meta.partial
CHECKS

echo "corpus checks: output rejection and private-file preservation" >&2
run_user 65532 sh -eu <<'CHECKS'
for stem in feature-link label-link metadata-link; do
  status=0
  fingerprint_corpus /fixtures/private/corpus.bin \
    "/fixtures/$stem.x" "/fixtures/$stem.y" \
    > /tmp/converter.out 2> /tmp/converter.err || status=$?
  test "$status" -eq 1
  if grep -q panicked /tmp/converter.err; then
    echo "corpus checks: converter panicked" >&2
    exit 1
  fi
  cmp -s /fixtures/private/sentinel /fixtures/private/expected-sentinel
done
test -L /fixtures/feature-link.x
test -L /fixtures/label-link.y
test -L /fixtures/metadata-link.x.meta
fingerprint_corpus /fixtures/private/corpus.bin /fixtures/legacy.x /fixtures/legacy.y \
  > /tmp/count
grep -qx 2 /tmp/count
test -L /fixtures/legacy.x.meta.partial
test -f /fixtures/legacy.x.meta && test ! -L /fixtures/legacy.x.meta
cmp -s /fixtures/legacy.x /fixtures/private/features.x
cmp -s /fixtures/legacy.y /fixtures/private/labels.y
cmp -s /fixtures/legacy.x.meta /fixtures/private/features.x.meta
cmp -s /fixtures/private/sentinel /fixtures/private/expected-sentinel
fingerprint_corpus /fixtures/private/corpus.bin \
  /fixtures/private/features.x /fixtures/private/labels.y > /tmp/count
grep -qx 2 /tmp/count
cd /fixtures/private
sha256sum --check --status expected.sha256
cmp -s sentinel expected-sentinel
sha256sum features.x labels.y features.x.meta
CHECKS
