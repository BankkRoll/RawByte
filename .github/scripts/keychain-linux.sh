#!/usr/bin/env bash
# Runs the keychain tests against a real Secret Service on a Linux runner. The bus and the keyring
# exist only for this script, and it refuses to run anywhere else, so it never meets a person's
# own passwords.
set -euo pipefail

if [ "${GITHUB_ACTIONS:-}" != true ]; then
  echo "this script only runs on a GitHub Actions runner" >&2
  exit 1
fi

run_tests() {
  cargo test --locked --package rawbyte-keychain --test keychains -- --ignored "$1" \
    | tee "$RUNNER_TEMP/keychain-tests.txt"
  # A filter that matches nothing also succeeds, so a renamed test would go unnoticed.
  grep --quiet '^test result: ok\. [1-9]' "$RUNNER_TEMP/keychain-tests.txt"
}

# The script calls itself with this argument, inside a bus of its own.
if [ "${1:-}" = with-keyring ]; then
  # An empty input means "no password" to the daemon and leaves the keyring locked. The password
  # here is a single line break.
  gnome-keyring-daemon --foreground --unlock --components=secrets <<< "" &
  daemon=$!
  trap 'kill "$daemon"' EXIT
  for _ in {1..50}; do
    if dbus-send --session --print-reply --dest=org.freedesktop.DBus /org/freedesktop/DBus \
      org.freedesktop.DBus.GetNameOwner string:org.freedesktop.secrets > /dev/null 2>&1; then
      run_tests the_system
      exit
    fi
    sleep 0.2
  done
  echo "the keyring did not start" >&2
  exit 1
fi

if ! command -v gnome-keyring-daemon > /dev/null; then
  sudo apt-get update --quiet
  sudo apt-get install --yes --quiet --no-install-recommends dbus gnome-keyring
fi
cargo test --locked --package rawbyte-keychain --test keychains --no-run

folder="$(mktemp -d -p "$RUNNER_TEMP")"
trap 'rm -rf "$folder"' EXIT
mkdir -m 700 "$folder/data" "$folder/runtime"
# Without service folders the bus starts nothing by itself, so the first run has no keyring.
cat > "$folder/bus.conf" <<'CONFIG'
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
  "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <policy context="default">
    <allow send_destination="*"/>
    <allow receive_sender="*"/>
    <allow own="*"/>
  </policy>
</busconfig>
CONFIG

DBUS_SESSION_BUS_ADDRESS="unix:path=$folder/missing" run_tests a_missing_service

export XDG_DATA_HOME="$folder/data" XDG_RUNTIME_DIR="$folder/runtime"
export -f run_tests
dbus-run-session --config-file="$folder/bus.conf" -- \
  bash -euo pipefail -c 'run_tests a_missing_service'
dbus-run-session --config-file="$folder/bus.conf" -- bash "$0" with-keyring
