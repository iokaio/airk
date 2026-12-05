// SPDX-License-Identifier: Apache-2.0
#import <Metal/Metal.h>
#include <mach/mach.h>
#include <sys/resource.h>

#include <algorithm>
#include <array>
#include <chrono>
#include <cmath>
#include <fstream>
#include <iostream>
#include <map>
#include <stdexcept>
#include <string_view>
#include <vector>

#include <nlohmann/json.hpp>
#include <onnxruntime_cxx_api.h>

namespace {
using Json = nlohmann::json;
using Clock = std::chrono::steady_clock;

struct Batch {
    std::vector<std::int64_t> indices;
    std::vector<std::int64_t> ids;
    std::vector<std::int64_t> masks;
    std::int64_t width;
};

std::vector<Batch> load_plan(const char* path) {
    std::ifstream input(path);
    const auto plan = Json::parse(input);
    if (!plan.is_array() || plan.empty()) {
        throw std::runtime_error("Expected a nonempty array of frozen batches");
    }
    std::vector<Batch> batches;
    for (const auto& row : plan) {
        Batch batch{
            row.at("indices").get<std::vector<std::int64_t>>(),
            row.at("input_ids").get<std::vector<std::int64_t>>(),
            row.at("attention_mask").get<std::vector<std::int64_t>>(),
            row.at("width").get<std::int64_t>(),
        };
        if (batch.indices.empty() || batch.indices.size() > 8 || batch.width < 1 ||
            batch.width > 512 || batch.ids.size() != batch.indices.size() * batch.width ||
            batch.masks.size() != batch.ids.size()) {
            throw std::runtime_error("Invalid frozen batch shape");
        }
        batches.push_back(std::move(batch));
    }
    return batches;
}

double elapsed(Clock::time_point start) {
    return std::chrono::duration<double, std::milli>(Clock::now() - start).count();
}

Json memory(id<MTLDevice> device) {
    task_vm_info_data_t info{};
    mach_msg_type_number_t count = TASK_VM_INFO_COUNT;
    rusage usage{};
    if (task_info(mach_task_self(), TASK_VM_INFO, reinterpret_cast<task_info_t>(&info),
                  &count) != KERN_SUCCESS || getrusage(RUSAGE_SELF, &usage) != 0) {
        throw std::runtime_error("Unable to read process memory");
    }
    return Json{
        {"physical_footprint_bytes", info.phys_footprint},
        {"peak_resident_bytes", usage.ru_maxrss},
        {"metal_current_allocated_bytes", device.currentAllocatedSize},
        {"metal_recommended_working_set_bytes", device.recommendedMaxWorkingSetSize},
    };
}

Json placement(const Ort::Session& session) {
    std::map<std::string, std::size_t> counts;
    auto cpu_nodes = Json::array();
    for (const auto& subgraph : session.GetEpGraphAssignmentInfo()) {
        const std::string provider = subgraph.GetEpName();
        for (const auto& node : subgraph.GetNodes()) {
            ++counts[provider];
            if (provider == "CPUExecutionProvider") {
                cpu_nodes.push_back({{"name", node.GetName()},
                                     {"operator", node.GetOperatorType()},
                                     {"domain", node.GetDomain()}});
            }
        }
    }
    return {{"providers", counts}, {"cpu_nodes", cpu_nodes}};
}

std::string_view refusal(const Json& report) {
    constexpr std::array<std::string_view, 5> allowed{
        "Concat", "Equal", "Gather", "Unsqueeze", "Where",
    };
    const auto& providers = report.at("providers");
    if (!providers.contains("WebGpuExecutionProvider") &&
        !providers.contains("WebGPUExecutionProvider")) {
        return "webgpu_unassigned";
    }
    const auto& nodes = report.at("cpu_nodes");
    for (const auto& node : nodes) {
        const auto op = node.at("operator").get<std::string>();
        const auto domain = node.at("domain").get<std::string>();
        if ((!domain.empty() && domain != "ai.onnx") ||
            std::find(allowed.begin(), allowed.end(), op) == allowed.end()) {
            return "cpu_operator_outside_allowed_set";
        }
    }
    if (nodes.size() > 9) {
        return "cpu_node_limit_exceeded";
    }
    return {};
}

std::vector<float> score(Ort::Session& session, Batch& batch) {
    const auto cpu = Ort::MemoryInfo::CreateCpu(OrtArenaAllocator, OrtMemTypeDefault);
    const std::array<std::int64_t, 2> shape{
        static_cast<std::int64_t>(batch.indices.size()), batch.width,
    };
    const std::array<Ort::Value, 2> inputs{
        Ort::Value::CreateTensor(cpu, batch.ids.data(), batch.ids.size(), shape.data(), shape.size()),
        Ort::Value::CreateTensor(cpu, batch.masks.data(), batch.masks.size(), shape.data(), shape.size()),
    };
    const std::array<const char*, 2> input_names{"input_ids", "attention_mask"};
    const std::array<const char*, 1> output_names{"logits"};
    const auto outputs = session.Run(Ort::RunOptions{nullptr}, input_names.data(), inputs.data(),
                                     inputs.size(), output_names.data(), output_names.size());
    const auto info = outputs.front().GetTensorTypeAndShapeInfo();
    if (info.GetShape() != std::vector<std::int64_t>{shape[0], 1}) {
        throw std::runtime_error("Unexpected logits shape");
    }
    std::vector<float> logits(batch.indices.size());
    switch (info.GetElementType()) {
    case ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT:
        std::copy_n(outputs.front().GetTensorData<float>(), logits.size(), logits.begin());
        break;
    case ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT16:
        std::transform(outputs.front().GetTensorData<Ort::Float16_t>(),
                       outputs.front().GetTensorData<Ort::Float16_t>() + logits.size(),
                       logits.begin(), [](const Ort::Float16_t value) { return value.ToFloat(); });
        break;
    default:
        throw std::runtime_error("Unexpected logits element type");
    }
    if (!std::all_of(logits.begin(), logits.end(), [](float logit) { return std::isfinite(logit); })) {
        throw std::runtime_error("Nonfinite logit");
    }
    return logits;
}

int probe(const char* route, const char* model, const char* plan_path) {
    const std::string_view provider(route);
    const bool gpu = provider == "webgpu";
    if (!gpu && provider != "cpu") {
        throw std::runtime_error("Expected cpu or webgpu");
    }
    auto batches = load_plan(plan_path);
    id<MTLDevice> device = gpu ? MTLCreateSystemDefaultDevice() : nil;
    if (gpu && (device == nil || !device.hasUnifiedMemory)) {
        throw std::runtime_error("Unified-memory Metal device unavailable");
    }

    Ort::Env env(ORT_LOGGING_LEVEL_WARNING, "gte-mac-probe");
    Ort::SessionOptions options;
    options.SetIntraOpNumThreads(4);
    options.SetInterOpNumThreads(1);
    options.SetExecutionMode(ORT_SEQUENTIAL);
    options.SetGraphOptimizationLevel(ORT_ENABLE_ALL);
    options.AddConfigEntry("session.intra_op.allow_spinning", "0");
    options.AddConfigEntry("session.record_ep_graph_assignment_info", "1");
    if (gpu) {
        options.AppendExecutionProvider("WebGPU", {});
    }

    const auto before = memory(device);
    const auto start = Clock::now();
    Ort::Session session(env, model, options);
    Json result{
        {"route", provider}, {"ort_version", Ort::GetVersionString()},
        {"metal_device", device == nil ? "" : device.name.UTF8String},
        {"before_load", before}, {"load_ms", elapsed(start)}, {"after_load", memory(device)},
        {"placement", placement(session)},
    };
    if (gpu) {
        const auto reason = refusal(result.at("placement"));
        if (!reason.empty()) {
            result["refused"] = reason;
            std::cout << result.dump(2) << '\n';
            return 2;
        }
    } else {
        auto& report = result.at("placement");
        report.erase("cpu_nodes");
    }

    auto samples = Json::array();
    std::vector<double> warm;
    for (auto& batch : batches) {
        const auto started = Clock::now();
        const auto logits = score(session, batch);
        const auto latency = elapsed(started);
        if (!samples.empty()) {
            warm.push_back(latency);
        }
        samples.push_back({{"indices", batch.indices}, {"width", batch.width}, {"logits", logits},
                           {"ms", latency}, {"memory", memory(device)}});
    }
    if (!warm.empty()) {
        std::sort(warm.begin(), warm.end());
        result["p50_ms"] = warm[(warm.size() - 1) / 2];
        result["p95_ms"] = warm[(warm.size() * 95 + 99) / 100 - 1];
        result["warm_samples"] = warm.size();
    }
    result["samples"] = std::move(samples);
    std::cout << result.dump(2) << '\n';
    return 0;
}
}  // namespace

int main(int argc, char** argv) {
    @autoreleasepool {
        try {
            if (argc != 4) {
                throw std::runtime_error("Usage: gte-mac-probe cpu|webgpu MODEL PLAN");
            }
            return probe(argv[1], argv[2], argv[3]);
        } catch (const std::exception& error) {
            std::cerr << error.what() << '\n';
            return 1;
        }
    }
}
