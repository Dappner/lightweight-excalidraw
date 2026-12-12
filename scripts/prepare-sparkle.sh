#!/bin/bash
# Fetch once per release, before introducing signing credentials.
set -euo pipefail
mkdir -p "$1"
cd "$1"
curl -fsSL --retry 3 https://github.com/sparkle-project/Sparkle/releases/download/2.10.1/Sparkle-2.10.1.tar.xz -o sparkle.tar.xz
echo '1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27  sparkle.tar.xz' | shasum -a 256 -c -
tar -xf sparkle.tar.xz Sparkle.framework LICENSE bin
