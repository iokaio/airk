# SPDX-License-Identifier: Apache-2.0
# DXC treats an empty setting as permission to inject /Zi and /DEBUG in Release.
# This supported expression is defined during configure and empty for Release.
set(CMAKE_MSVC_DEBUG_INFORMATION_FORMAT "$<$<CONFIG:Debug,RelWithDebInfo>:Embedded>"
    CACHE STRING "Private WebGPU smoke build MSVC debug information" FORCE)
