# Run with `source dev/android-env.sh` before `uxide run android` or `uxide build android`.
# Some dependencies of matrix-sdk compile C code (TLS, SQLite). This tells their build
# scripts where the Android compilers are: the newest NDK, the same one Uxide links with.
sdk="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
ndk="$(ls -d "$sdk"/ndk/* | sort | tail -1)"
bin="$(ls -d "$ndk"/toolchains/llvm/prebuilt/*/bin | head -1)"
api=26 # the oldest Android the app runs on: `min_sdk` under [android] in uxide.toml

export AR_aarch64_linux_android="$bin/llvm-ar"
export AR_armv7_linux_androideabi="$bin/llvm-ar"
export AR_x86_64_linux_android="$bin/llvm-ar"
export CC_aarch64_linux_android="$bin/aarch64-linux-android$api-clang"
export CC_armv7_linux_androideabi="$bin/armv7a-linux-androideabi$api-clang"
export CC_x86_64_linux_android="$bin/x86_64-linux-android$api-clang"
