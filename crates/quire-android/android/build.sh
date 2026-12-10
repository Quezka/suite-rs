#!/usr/bin/env bash
# Builds QuirePreview.apk (arm64): the Rust library, then the Gradle shell around it (GameActivity).
# Signed with the throwaway kit-demo key (made on first run; never committed) or $PREVIEW_KEYSTORE (CI).
set -euo pipefail
SDK="${ANDROID_HOME:-$HOME/Android/Sdk}"
NDK_VERSION="${NDK_VERSION:-$(ls "$SDK/ndk" | sort -V | tail -1)}"
export NDK_VERSION
NDK="$SDK/ndk/$NDK_VERSION"
MIN_SDK=26
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
CLANG="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CLANG/aarch64-linux-android$MIN_SDK-clang"
export CC_aarch64_linux_android="$CLANG/aarch64-linux-android$MIN_SDK-clang"
export CXX_aarch64_linux_android="$CLANG/aarch64-linux-android$MIN_SDK-clang++"
export AR_aarch64_linux_android="$CLANG/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$CLANG/x86_64-linux-android$MIN_SDK-clang"
export CC_x86_64_linux_android="$CLANG/x86_64-linux-android$MIN_SDK-clang"
export CXX_x86_64_linux_android="$CLANG/x86_64-linux-android$MIN_SDK-clang++"
export AR_x86_64_linux_android="$CLANG/llvm-ar"
# QUIRE_X86=1 adds x86_64 (emulator test in ci)
TARGETS="aarch64-linux-android:arm64-v8a"
[ "${QUIRE_X86:-0}" = 1 ] && TARGETS="$TARGETS x86_64-linux-android:x86_64"
for pair in $TARGETS; do
    target="${pair%%:*}"; abi="${pair##*:}"
    (cd "$ROOT" && cargo build --release -p quire-android --lib --target "$target")
    LIBS="$HERE/gradle-shell/app/src/main/jniLibs/$abi"
    mkdir -p "$LIBS"
    cp "$ROOT/target/$target/release/libquire_android.so" "$LIBS/"
    cp "$NDK/toolchains/llvm/prebuilt/linux-x86_64/sysroot/usr/lib/$target/libc++_shared.so" "$LIBS/"
done
KEY="${PREVIEW_KEYSTORE:-$HOME/.local/share/quezka-kitdemo/debug.jks}"
if [ ! -f "$KEY" ]; then
    mkdir -p "$(dirname "$KEY")"
    keytool -genkeypair -keystore "$KEY" -storepass kitdemo -keypass kitdemo -alias kitdemo -keyalg RSA -keysize 2048 \
        -validity 10000 -dname "CN=Kit demo" >/dev/null 2>&1
fi
export PREVIEW_KEYSTORE="$KEY"
(cd "$HERE/gradle-shell" && ANDROID_HOME="$SDK" ./gradlew -q assembleRelease)
cp "$HERE/gradle-shell/app/build/outputs/apk/release/app-release.apk" "$HERE/QuirePreview.apk"
echo "$HERE/QuirePreview.apk"
