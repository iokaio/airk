# SPDX-License-Identifier: Apache-2.0
# Add the probe after ORT has declared all static targets in its root directory.
if(PROJECT_NAME STREQUAL "onnxruntime")
    enable_language(OBJCXX)
    function(add_gte_mac_probe)
        if(GTE_MAC_PROBE_EP STREQUAL "coreml")
            if(NOT TARGET onnxruntime_providers_coreml OR onnxruntime_USE_WEBGPU)
                message(FATAL_ERROR "The Core ML probe requires the static Core ML build")
            endif()
            set(provider onnxruntime_providers_coreml)
            # The pinned Core ML model uses macOS 15 APIs without availability guards.
            # This executable is a Neo diagnostic. Other ORT objects keep the 13.3 target.
            target_compile_options(${provider} PRIVATE "$<$<COMPILE_LANGUAGE:OBJCXX>:-mmacosx-version-min=15.0>")
        else()
            if(NOT TARGET onnxruntime_providers_webgpu OR NOT DAWN_ENABLE_METAL OR
               DAWN_ENABLE_NULL OR DAWN_ENABLE_VULKAN OR DAWN_ENABLE_D3D11 OR
               DAWN_ENABLE_D3D12 OR DAWN_ENABLE_DESKTOP_GL OR DAWN_ENABLE_OPENGLES)
                message(FATAL_ERROR "The probe requires the static Metal-only WebGPU build")
            endif()
            set(provider onnxruntime_providers_webgpu)
        endif()
        find_library(GTE_FOUNDATION Foundation REQUIRED)
        find_library(GTE_METAL Metal REQUIRED)
        add_executable(gte-mac-probe "${GTE_MAC_PROBE_SOURCE}")
        set_target_properties(gte-mac-probe PROPERTIES OBJCXX_STANDARD 20 OBJCXX_STANDARD_REQUIRED ON)
        target_compile_options(gte-mac-probe PRIVATE -fobjc-arc -Wall -Wextra -Werror)
        if(GTE_MAC_PROBE_EP STREQUAL "coreml")
            target_compile_options(gte-mac-probe PRIVATE -mmacosx-version-min=15.0)
            target_link_options(gte-mac-probe PRIVATE -mmacosx-version-min=15.0)
        endif()
        target_include_directories(gte-mac-probe PRIVATE "${REPO_ROOT}/include/onnxruntime/core/session")
        target_link_libraries(gte-mac-probe PRIVATE
            onnxruntime_session ${provider} onnxruntime_optimizer
            ${onnxruntime_providers_target} onnxruntime_util onnxruntime_lora onnxruntime_framework
            onnxruntime_graph ${ONNXRUNTIME_MLAS_LIBS} onnxruntime_common onnxruntime_flatbuffers
            ${onnxruntime_EXTERNAL_LIBRARIES} nlohmann_json::nlohmann_json
            "${GTE_FOUNDATION}" "${GTE_METAL}")
    endfunction()
    cmake_language(DEFER CALL add_gte_mac_probe)
endif()
