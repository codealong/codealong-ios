#!/bin/bash
# Generates Codealong.xcodeproj from project.yml, with notifications (push.yml), which PUSH=0 leaves
# out, and with the Watch app (watch.yml) where this Xcode has the watchOS platform: WATCH=0 leaves it
# out, and WATCH=1 has it whatever's here. A settings file named first goes over them
# (install-device.sh's team and ID).
set -euo pipefail
cd "$(dirname "$0")/.."
if [ -z "${WATCH:-}" ]; then
  if xcrun simctl list runtimes 2>/dev/null | grep -q '^watchOS'; then WATCH=1; else WATCH=0; fi
fi
mkdir -p build
{
  echo "include:"
  for spec in project.yml $([ "${PUSH:-1}" = 1 ] && echo push.yml) $([ "$WATCH" = 1 ] && echo watch.yml) ${1:-}; do
    printf '  - path: %s\n    relativePaths: false\n' "$PWD/$spec"
  done
} > build/project.yml
xcodegen generate --quiet --spec build/project.yml --project . --project-root .
