#!/usr/bin/env bash
# Installs scanners on a Linux x64 runner. Each release is pinned by version and SHA-256, so a
# replaced download fails instead of running.
set -euo pipefail

folder="$RUNNER_TEMP/tools"
mkdir -p "$folder"

for tool in "$@"; do
  case "$tool" in
    actionlint)
      path=rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_amd64.tar.gz
      sum=8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8
      ;;
    cargo-deny)
      path=EmbarkStudios/cargo-deny/releases/download/0.22.3/cargo-deny-0.22.3-x86_64-unknown-linux-musl.tar.gz
      sum=f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c
      ;;
    gitleaks)
      path=gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_linux_x64.tar.gz
      sum=551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb
      ;;
    syft)
      path=anchore/syft/releases/download/v1.58.0/syft_1.58.0_linux_amd64.tar.gz
      sum=8bf6b1b9f1cd0b9eaca595f8f4b45f5d2815850a5b0f78d31fac0023772d24e8
      ;;
    zizmor)
      path=zizmorcore/zizmor/releases/download/v1.33.1/zizmor-x86_64-unknown-linux-gnu.tar.gz
      sum=3e6a301c7a820a2501915f5a9de8c0486da82bdec7965f068477538a98743d43
      ;;
    *)
      echo "unknown tool: $tool" >&2
      exit 1
      ;;
  esac

  unpacked="$(mktemp -d -p "$RUNNER_TEMP")"
  archive="$unpacked/archive.tar.gz"
  curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
    --retry 3 --output "$archive" "https://github.com/$path"
  echo "$sum  $archive" | sha256sum --check --quiet
  tar --extract --gzip --file "$archive" --directory "$unpacked"
  binary="$(find "$unpacked" -type f -name "$tool" -print -quit)"
  install -m 755 "$binary" "$folder/$tool"
  rm -rf "$unpacked"
  echo "installed $tool"
done

echo "$folder" >> "$GITHUB_PATH"
