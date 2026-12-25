#!/usr/bin/env bash
# Decides which jobs a change needs and writes the answer as step outputs. Every path that is not
# listed starts all jobs, so a new folder is tested until someone decides otherwise.
set -euo pipefail

rust=false interface=false dependencies=false workflows=false
one_per_family='["ubuntu-24.04","macos-15","windows-2025"]'
every_system='["ubuntu-22.04","ubuntu-24.04","ubuntu-24.04-arm","ubuntu-26.04","macos-15","macos-15-intel","windows-2025","windows-11-arm"]'
systems="$one_per_family"

everything() {
  rust=true interface=true dependencies=true workflows=true
}

classify() {
  case "$1" in
    # The style and secret checks always run and cover these.
    README.md | CONTRIBUTING.md | SECURITY.md | CODE_OF_CONDUCT.md | LICENSE) ;;
    .editorconfig | .gitignore | .prettierrc.json | .prettierignore | rustfmt.toml) ;;
    .githooks/* | .github/ISSUE_TEMPLATE/* | .github/pull_request_template.md) ;;
    .github/CODEOWNERS | .github/labels.yml | .github/gitleaks.toml) ;;
    # The website has its own workflow.
    apps/site/package.json) dependencies=true ;;
    apps/site/*) ;;
    .github/workflows/site.yml) workflows=true ;;

    Cargo.lock | Cargo.toml | */Cargo.toml) rust=true dependencies=true ;;
    pnpm-lock.yaml | pnpm-workspace.yaml) interface=true dependencies=true ;;
    package.json | apps/desktop/package.json | packages/*/package.json)
      interface=true dependencies=true ;;
    deny.toml | THIRD_PARTY_NOTICES.md) dependencies=true ;;

    # Both sides read the protocol, and the scripts of the scans are written in both languages.
    packages/protocol/*) rust=true interface=true ;;
    packages/config/*) interface=true dependencies=true ;;
    apps/desktop/src-tauri/* | apps/engine/* | crates/* | labs/*) rust=true ;;
    apps/desktop/* | packages/ui/* | tsconfig.base.json) interface=true ;;
    *) everything ;;
  esac
}

case "$EVENT" in
  pull_request)
    # The checked-out commit is the merge, and its first parent is the target branch.
    range="HEAD^1..HEAD"
    ;;
  push)
    # Missing for a new branch, and unreachable after a forced push.
    git cat-file -e "$BEFORE^{commit}" 2> /dev/null && range="$BEFORE..HEAD" || range=""
    ;;
  schedule)
    systems="$every_system"
    # New advisories appear for code that has not changed. Everything else can wait for a change.
    range="HEAD..HEAD"
    dependencies=true
    if [ -n "$(git log -1 --since='25 hours ago' --format=%H)" ]; then
      everything
    fi
    ;;
  *)
    systems="$every_system"
    range=""
    ;;
esac

if [ -z "$range" ]; then
  everything
else
  # Without rename detection, a moved file counts in the folder it left as well.
  changed="$(git -c core.quotePath=false diff --name-only --no-renames "$range")"
  while IFS= read -r path; do
    if [ -n "$path" ]; then classify "$path"; fi
  done <<< "$changed"
fi

{
  echo "rust=$rust"
  echo "interface=$interface"
  echo "dependencies=$dependencies"
  echo "workflows=$workflows"
  echo "systems=$systems"
} | tee -a "$GITHUB_OUTPUT"
