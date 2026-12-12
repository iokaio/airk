# Zig C compiler launcher for POSIX validation

Set `AIRK_CROSS_ZIG` to a verified Zig executable and `AIRK_CROSS_TARGET` to
its target triple. Set the Rust target's `CC_<target>` variable to the
absolute path of the executable `cc.sh`. This supports native validation
in environments with a pinned Zig toolchain and no system C compiler. Cargo build scripts that keep only the compiler
executable path can then call Zig's C compiler with the original arguments.
The launcher writes no files itself. Zig's configured cache and the build
script's compiler output should live under the assigned Cargo target.