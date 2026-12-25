#!/usr/bin/env bash
# Runs the keychain tests against a real, temporary keychain on a macOS runner. It changes the
# default keychain while the tests run, so it refuses to run anywhere else.
set -euo pipefail

if [ "${GITHUB_ACTIONS:-}" != true ]; then
  echo "this script only runs on a GitHub Actions runner" >&2
  exit 1
fi

cargo test --locked --package rawbyte-keychain --test keychains --no-run

folder="$(mktemp -d "$RUNNER_TEMP/keychain.XXXXXX")"
keychain="$folder/rawbyte-test.keychain-db"
password="$(uuidgen)"
previous_default="$(security default-keychain -d user)"
previous_list="$(security list-keychains -d user)"

restore() {
  # Both commands print quoted paths, and xargs removes the quotes.
  xargs security default-keychain -d user -s <<< "$previous_default"
  xargs security list-keychains -d user -s <<< "$previous_list"
  if [ -e "$keychain" ]; then security delete-keychain "$keychain"; fi
  rm -rf "$folder"
}
trap restore EXIT

security create-keychain -p "$password" "$keychain"
# Without options this turns off locking after a time and on sleep.
security set-keychain-settings "$keychain"
security unlock-keychain -p "$password" "$keychain"
security list-keychains -d user -s "$keychain"
security default-keychain -d user -s "$keychain"

cargo test --locked --package rawbyte-keychain --test keychains -- --ignored the_system \
  | tee "$folder/tests.txt"
# A filter that matches nothing also succeeds, so a renamed test would go unnoticed.
grep -q '^test result: ok\. [1-9]' "$folder/tests.txt"
