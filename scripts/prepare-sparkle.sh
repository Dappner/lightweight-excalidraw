#!/bin/bash
# Downloads Sparkle once, checks the pinned archive and extracts it afresh: prepare-sparkle.sh <dir>
set -euo pipefail
mkdir -p "$1"
cd "$1"
sum='1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27  sparkle.tar.xz'
if ! echo "$sum" | shasum -a 256 -c - >/dev/null 2>&1; then
    curl -fsSL --retry 3 https://github.com/sparkle-project/Sparkle/releases/download/2.10.1/Sparkle-2.10.1.tar.xz -o sparkle.tar.xz
    echo "$sum" | shasum -a 256 -c -
fi
rm -rf Sparkle.framework LICENSE bin
tar -xf sparkle.tar.xz Sparkle.framework LICENSE bin
