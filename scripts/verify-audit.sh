#!/usr/bin/env bash
set -euo pipefail

cargo audit

if cargo audit --file audit/known-bad.lock; then
    echo "expected audit/known-bad.lock to fail" >&2
    exit 1
fi
