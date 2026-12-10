// SPDX-License-Identifier: Apache-2.0
#include <array>
#include <cmath>
#include <cstdint>
#include <exception>
#include <iostream>
#include <stdexcept>
#include <string_view>
#include <utility>
#include <vector>

#include "onnxruntime_cxx_api.h"

namespace {

void require(bool condition, const char* message) {
    if (!condition) {
        throw std::runtime_error(message);
    }
}

void check_devices(const Ort::Env& environment) {
    const auto providers = Ort::GetAvailableProviders();
    require(providers.size() == 1 && providers.front() == "CPUExecutionProvider",
            "expected CPUExecutionProvider alone");
    const auto& api = Ort::GetApi();
    size_t count = 0;
    Ort::ThrowOnError(api.GetNumHardwareDevices(environment, &count));
    require(count == 1, "expected exactly one discovered hardware device");
    const OrtHardwareDevice* hardware = nullptr;
    Ort::ThrowOnError(api.GetHardwareDevices(environment, &hardware, count));
    require(hardware && api.HardwareDevice_Type(hardware) == OrtHardwareDeviceType_CPU,
            "the discovered hardware device must be a CPU");
    std::cout << "provider " << providers.front() << ", hardware CPU, vendor "
              << api.HardwareDevice_VendorId(hardware) << '\n';
}

Ort::Value run(Ort::Session& session, std::vector<int64_t>& ids, std::vector<int64_t>& mask, bool minilm) {
    auto memory = Ort::MemoryInfo::CreateCpu(OrtArenaAllocator, OrtMemTypeDefault);
    const std::array<int64_t, 2> shape{1, static_cast<int64_t>(ids.size())};
    std::vector<Ort::Value> inputs;
    inputs.push_back(Ort::Value::CreateTensor<int64_t>(memory, ids.data(), ids.size(), shape.data(), shape.size()));
    inputs.push_back(Ort::Value::CreateTensor<int64_t>(memory, mask.data(), mask.size(), shape.data(), shape.size()));
    std::vector<int64_t> types(ids.size(), 0);
    if (minilm) {
        inputs.push_back(Ort::Value::CreateTensor<int64_t>(memory, types.data(), types.size(), shape.data(), shape.size()));
    }
    const char* input_names[] = {"input_ids", "attention_mask", "token_type_ids"};
    const char* output_name = minilm ? "last_hidden_state" : "logits";
    auto output = session.Run(Ort::RunOptions{nullptr}, input_names, inputs.data(), inputs.size(), &output_name, 1);
    return std::move(output.front());
}

void check_minilm(const Ort::Env& environment, const Ort::SessionOptions& options, const ORTCHAR_T* model) {
    // MiniLM WordPiece: [CLS] hello world [SEP].
    std::vector<int64_t> ids{101, 7592, 2088, 102};
    std::vector<int64_t> mask(ids.size(), 1);
    Ort::Session session(environment, model, options);
    auto output = run(session, ids, mask, true);
    auto info = output.GetTensorTypeAndShapeInfo();
    require(info.GetElementType() == ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT &&
                info.GetShape() == std::vector<int64_t>{1, 4, 384},
            "MiniLM last_hidden_state dtype or shape differs");

    const float* values = output.GetTensorData<float>();
    std::array<double, 384> sums{};
    for (size_t i = 0; i < info.GetElementCount(); ++i) {
        require(std::isfinite(values[i]), "MiniLM returned a non-finite value");
        sums[i % sums.size()] += values[i];
    }
    double squared_norm = 0;
    for (double sum : sums) {
        squared_norm += sum * sum;
    }
    const double pooled_norm = std::sqrt(squared_norm) / ids.size();
    require(std::isfinite(pooled_norm) && pooled_norm > 0, "MiniLM pooled vector is empty");
    std::cout << "MiniLM [1,4,384], mean pooled norm " << pooled_norm << '\n';
}

void check_gte(const Ort::Env& environment, const Ort::SessionOptions& options, const ORTCHAR_T* model) {
    size_t width = 0;
    double expected = 0;
    require(static_cast<bool>(std::cin >> width >> expected) && width > 0 && width <= 512 && std::isfinite(expected),
            "expected a bounded gte width and reference logit");
    std::vector<int64_t> ids(width);
    std::vector<int64_t> mask(width);
    for (auto& id : ids) {
        require(static_cast<bool>(std::cin >> id) && id >= 0, "invalid gte token");
    }
    for (auto& value : mask) {
        require(static_cast<bool>(std::cin >> value) && (value == 0 || value == 1), "invalid gte attention mask");
    }
    Ort::Session session(environment, model, options);
    auto output = run(session, ids, mask, false);
    auto info = output.GetTensorTypeAndShapeInfo();
    require(info.GetElementType() == ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT &&
                info.GetShape() == std::vector<int64_t>{1, 1}, "gte logits dtype or shape differs");
    const double actual = output.GetTensorData<float>()[0];
    require(std::isfinite(actual) && std::abs(actual - expected) <= 0.0001, "gte logit outside reference tolerance");
    std::cout.precision(12);
    std::cout << "gte [1,1], logit " << actual << ", reference " << expected << '\n';
}

}  // namespace

#ifdef _WIN32
int wmain(int argc, wchar_t** argv) {
#else
int main(int argc, char** argv) {
#endif
    try {
        require(argc == 3, "usage: cpu-discovery-probe MINILM_ONNX GTE_ONNX");
        require(std::string_view(OrtGetApiBase()->GetVersionString()) == "1.30.0", "ORT version differs");
        Ort::Env environment(ORT_LOGGING_LEVEL_WARNING, "airk-cpu-discovery-probe");
        check_devices(environment);
        Ort::SessionOptions options;
        options.SetIntraOpNumThreads(2);
        options.SetInterOpNumThreads(1);
        options.SetGraphOptimizationLevel(GraphOptimizationLevel::ORT_ENABLE_ALL);
        check_minilm(environment, options, argv[1]);
        check_gte(environment, options, argv[2]);
        return 0;
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
        return 1;
    }
}
