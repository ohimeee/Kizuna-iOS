#!/usr/bin/env bash
# Builds the Android APK on this Windows PC (Git Bash).
#   scripts/android-build.sh [debug|release|ship] [x86_64|aarch64] [--install]
# debug = unoptimised Rust (fast to build, slow to run); release = optimised Rust core. Both make
# Gradle's debug variant: debuggable (adb run-as works) and signed with the debug key.
# ship = what gets published: optimised Rust, Gradle's release variant (not debuggable, R8),
# signed with the release key (~/.android-keys/kizuna-release.properties, see build.gradle.kts) and copied to dist/.
# Release builds are app.kizuna (installs over the old Kotlin app); debug builds are app.kizuna.beta, a separate app.
#
# Works around `tauri android build` stopping at its symlink step (Windows needs Developer Mode
# for symlinks): the Rust library is copied into jniLibs and Gradle is run directly.
set -euo pipefail
PROFILE=${1:-release}
ARCH=${2:-x86_64}
INSTALL=${3:-}

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
NDK="C:/Android/Sdk/ndk/28.2.13676358"
TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/windows-x86_64"
export PATH="$HOME/.cargo/bin:$PATH"
export NDK_HOME="$NDK" ANDROID_HOME="C:/Android/Sdk" JAVA_HOME="C:/Program Files/Android/Android Studio/jbr"
# rquickjs has no prebuilt Android bindings: bindgen needs libclang (pip install --user libclang)
# and the NDK's headers.
export LIBCLANG_PATH="$(python -c 'import clang,os;print(os.path.join(os.path.dirname(clang.__file__),"native"))')"
export BINDGEN_EXTRA_CLANG_ARGS="--sysroot=$TOOLCHAIN/sysroot -isystem $(ls -d "$TOOLCHAIN"/lib/clang/*/include | head -1)"

case "$ARCH" in
  x86_64) RUST_TARGET=x86_64-linux-android; ABI=x86_64; FLAVOR=X86_64 ;;
  aarch64) RUST_TARGET=aarch64-linux-android; ABI=arm64-v8a; FLAVOR=Arm64 ;;
  *) echo "unknown arch $ARCH"; exit 1 ;;
esac

cd "$ROOT"
VARIANT=Debug
# VITE_SHIP hides the on-screen error log (test builds only) in published APKs.
if [ "$PROFILE" = ship ]; then PROFILE=release; VARIANT=Release; export VITE_SHIP=1; fi
FLAG=""; [ "$PROFILE" = debug ] && FLAG="--debug"
# Builds the frontend and the Rust library, then fails at the symlink; that's expected.
# The last build's library goes first, or a compile error would package the old one.
LIB="src-tauri/target/$RUST_TARGET/$PROFILE/libkizuna_desktop_lib.so"
rm -f "$LIB"
npx tauri android build $FLAG --apk --target "$ARCH" || true
[ -f "$LIB" ] || { echo "Rust build failed (no $LIB)"; exit 1; }

cd src-tauri/gen/android
mkdir -p "app/src/main/jniLibs/$ABI"
rm -f "app/src/main/jniLibs/$ABI/libkizuna_desktop_lib.so"
cp "$ROOT/$LIB" "app/src/main/jniLibs/$ABI/"
./gradlew.bat "assemble${FLAVOR}${VARIANT}" -x "rustBuild${FLAVOR}${VARIANT}"
V=$(echo "$VARIANT" | tr 'A-Z' 'a-z')
APK="app/build/outputs/apk/$(echo "$ARCH" | sed 's/aarch64/arm64/')/$V/app-$(echo "$ARCH" | sed 's/aarch64/arm64/')-$V.apk"
echo "APK: $ROOT/src-tauri/gen/android/$APK"
if [ "$VARIANT" = Release ]; then
  # The name the old Kotlin app's updater looks for ("-arm64-v8a") and the new one picks per CPU.
  mkdir -p "$ROOT/dist"
  OUT="$ROOT/dist/Kizuna-$ABI-release.apk"
  cp "$APK" "$OUT" && echo "Release APK: $OUT"
fi
if [ "$INSTALL" = --install ]; then
  /c/Android/Sdk/platform-tools/adb.exe install -r "$APK"
fi
