#!/bin/bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
mkdir -p .build/tmp .build/xcode .build/xcode-cache .build/xcode-packages
export TMPDIR="$ROOT/.build/tmp"
export CLANG_MODULE_CACHE_PATH="$ROOT/.build/xcode-cache"
xcodebuild -project mobile/ios/UniversalModelsAdapter.xcodeproj -scheme UniversalModelsAdapter -sdk iphonesimulator -configuration Debug -derivedDataPath "$ROOT/.build/xcode" -clonedSourcePackagesDirPath "$ROOT/.build/xcode-packages" CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO COMPILER_INDEX_STORE_ENABLE=NO build > "$ROOT/.build/ios-build.log" 2>&1
