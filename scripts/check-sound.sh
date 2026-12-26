#!/bin/bash
# Checks what a call's sound goes through (Codealong/CallPipes.swift) on this Mac: the codec, the
# microphone's side at the rates headphones have, muting, and how the voice is played. No sound is made
# or heard. A call's real microphone and speaker need a phone.
set -euo pipefail
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
swiftc -swift-version 6 -parse-as-library -O -target arm64-apple-macos15 -o "$out/check" Codealong/CallPipes.swift scripts/check-sound.swift
"$out/check"
