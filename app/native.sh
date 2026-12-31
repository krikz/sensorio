#!/usr/bin/env bash
# Ядро для Андроида: core/phone → src/main/jniLibs. Нужны Rust и NDK (ANDROID_NDK_HOME или ANDROID_NDK_LATEST_HOME).
#
#   bash app/native.sh [aarch64-linux-android armv7-linux-androideabi x86_64-linux-android]
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
ndk=${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:?где NDK}}
tools=$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin
api=26
[ $# -gt 0 ] || set -- aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
for target in "$@"; do
  case $target in
    aarch64-*) abi=arm64-v8a clang=aarch64-linux-android ;;
    armv7-*) abi=armeabi-v7a clang=armv7a-linux-androideabi ;;
    x86_64-*) abi=x86_64 clang=x86_64-linux-android ;;
    *) echo "не знаю $target" >&2; exit 1 ;;
  esac
  rustup target add "$target"
  linker=CARGO_TARGET_$(tr 'a-z-' 'A-Z_' <<< "$target")_LINKER
  # страницы по 16 КБ: без этого Андроид 15 на новых телефонах библиотеку не загрузит
  env "$linker=$tools/$clang$api-clang" RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384" \
    cargo build --release --manifest-path ../core/Cargo.toml -p sensorio-phone --target "$target"
  mkdir -p "src/main/jniLibs/$abi"
  "$tools/llvm-strip" -o "src/main/jniLibs/$abi/libsensorio.so" "${CARGO_TARGET_DIR:-../core/target}/$target/release/libsensorio.so"
  ls -l "src/main/jniLibs/$abi/libsensorio.so"
done
