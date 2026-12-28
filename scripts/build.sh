#!/bin/bash
# Builds the app for the simulator: the Rust core when core/ changed since it was last built (or
# CORE=1), the Xcode project (scripts/xcodeproj.sh), then the app. The .app lands in
# DerivedData/Build/Products. STACK=1 builds it as a phone gets it, optimized and with a phone's 1 MB
# of stack on the main thread, where the simulator otherwise has the Mac's 8 MB: a page that takes
# more to draw ends the app on a phone alone. STACK=1 scripts/run.sh runs that one,
# without what only a debug build has (OPEN=talk:shown and talk:aside).
set -euo pipefail
cd "$(dirname "$0")/.."
if [ "${CORE:-}" != 1 ]; then export IF_CHANGED=1; fi
SIM_ONLY=${SIM_ONLY:-1} scripts/build-core.sh
scripts/xcodeproj.sh
config=Debug
flags=()
if [ "${STACK:-}" = 1 ]; then
  config=Release
  flags=(OTHER_LDFLAGS='$(inherited) -Wl,-stack_size,0x100000')
fi
xcodebuild -project Codealong.xcodeproj -scheme Codealong -configuration "$config" \
  -destination 'generic/platform=iOS Simulator' -derivedDataPath DerivedData \
  ${flags[@]+"${flags[@]}"} build -quiet
echo "Built DerivedData/Build/Products/$config-iphonesimulator/Codealong.app"
