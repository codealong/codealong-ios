#!/bin/bash
# Checks on this Mac that what a Mac seals for a notification opens as the phone opens it
# (Shared/PushNotice.swift): the same key and text as the main repo's phonepush.rs test
# `a_notice_is_sealed_as_the_phone_opens_it`.
set -euo pipefail
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
swiftc -swift-version 6 -parse-as-library -o "$out/check" Shared/PushNotice.swift scripts/check-push.swift
"$out/check"
