# SPDX-License-Identifier: Apache-2.0
# Source this file in bash to build the Linux CUDA pair in the WSL build root.
#   . scripts/workbench-scoring/linux_cuda_env.sh <toolchains> <static-core-output> <model-parent> <target-dir> [wrappers]
# <toolchains> holds rustup, cargo, compiler-wrappers and ubuntu-sysroot from the
# Linux gte toolchain preparation. [wrappers] overrides the cc/c++ directory with
# copies of linux_user_compiler.sh; the compiler then gets the sysroot loader path.
# <static-core-output> is a provision_linux.py
# output whose `core` stage finished. Nothing is installed system-wide.
# LD_LIBRARY_PATH is exported only for compilers through the wrapper prefix; run
# the built service from a clean environment because the CUDA loader refuses LD_*.
airk_toolchains=${1:?toolchains directory}
airk_core=${2:?static core output}
airk_models=${3:?bundled model parent}
airk_target=${4:?cargo target directory}
airk_wrappers=${5:-$airk_toolchains/compiler-wrappers}
export CARGO_HOME="$airk_toolchains/cargo"
export RUSTUP_HOME="$airk_toolchains/rustup"
export AIRK_LINUX_SYSROOT="$airk_toolchains/ubuntu-sysroot"
export PATH="$airk_toolchains/cargo/bin:$airk_wrappers:$AIRK_LINUX_SYSROOT/usr/bin:/usr/bin:/bin"
export CC="$airk_wrappers/cc"
export CXX="$airk_wrappers/c++"
export AIRK_LINUX_COMPILER_LOADER=1
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$CC"
export CARGO_TARGET_DIR="$airk_target"
export CARGO_INCREMENTAL=0
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-16}"
export LIBONNXRUNTIME_NO_PKG_CONFIG=1 ORT_SKIP_DOWNLOAD=1 ORT_PREFER_DYNAMIC_LINK=0 ORT_LIB_PROFILE=Release
export ORT_LIB_LOCATION="$airk_core/aggregate"
export AIRK_BUNDLED_MODEL_DIR="$airk_models"
unset airk_toolchains airk_core airk_models airk_target airk_wrappers
