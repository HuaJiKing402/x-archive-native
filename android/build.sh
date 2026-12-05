#!/usr/bin/env bash
# 构建 Android APK。前置：Android SDK 34、NDK 26+、cargo-ndk、Gradle（或 Android Studio）。
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"

: "${ANDROID_HOME:?需要设置 ANDROID_HOME 指向 Android SDK}"
if [[ -z "${ANDROID_NDK_HOME:-}" && -z "${NDK_HOME:-}" ]]; then
  # 常见布局：$ANDROID_HOME/ndk/<version>
  ndk_dir="$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort -V | tail -1 || true)"
  if [[ -n "$ndk_dir" ]]; then
    export ANDROID_NDK_HOME="$ndk_dir"
  else
    echo "找不到 NDK：请设置 ANDROID_NDK_HOME" >&2
    exit 1
  fi
fi

command -v cargo-ndk >/dev/null 2>&1 || {
  echo "缺少 cargo-ndk：cargo install cargo-ndk" >&2
  exit 1
}

cd "$root"
# 本机 cargo 配了 sccache，受限环境下会失败；这里显式清空
RUSTC_WRAPPER= cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --release

cd "$here"
if [[ -x ./gradlew ]]; then
  ./gradlew assembleRelease
else
  gradle assembleRelease
fi

echo
echo "APK: $here/app/build/outputs/apk/release/app-release.apk"
echo "安装：adb install -r $here/app/build/outputs/apk/release/app-release.apk"
