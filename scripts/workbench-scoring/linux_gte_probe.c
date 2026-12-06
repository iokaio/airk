// SPDX-License-Identifier: Apache-2.0
#define _POSIX_C_SOURCE 200809L

#include <inttypes.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "onnxruntime_c_api.h"

enum { MAX_BATCHES = 30, MAX_WIDTH = 512, MAX_PAIRS = 8 };

typedef struct {
    int64_t shape[2];
    int64_t ids[MAX_WIDTH * MAX_PAIRS];
    int64_t mask[MAX_WIDTH * MAX_PAIRS];
} Batch;

static Batch batches[MAX_BATCHES];
static const OrtApi *ort;

static void require(int ok, const char *message) {
    if (!ok) {
        fprintf(stderr, "%s\n", message);
        exit(EXIT_FAILURE);
    }
}

static void check(OrtStatus *error) {
    if (error) {
        fprintf(stderr, "%s\n", ort->GetErrorMessage(error));
        ort->ReleaseStatus(error);
        exit(EXIT_FAILURE);
    }
}

static double milliseconds(void) {
    struct timespec now;
    require(clock_gettime(CLOCK_MONOTONIC, &now) == 0, "monotonic clock unavailable");
    return now.tv_sec * 1000.0 + now.tv_nsec / 1e6;
}

static void load_batch(Batch *batch, int max_pairs) {
    require(scanf("%" SCNd64 " %" SCNd64, &batch->shape[0], &batch->shape[1]) == 2,
            "invalid batch shape");
    require(batch->shape[0] > 0 && batch->shape[0] <= max_pairs &&
                batch->shape[1] > 0 && batch->shape[1] <= MAX_WIDTH,
            "batch exceeds route bounds");
    int64_t elements = batch->shape[0] * batch->shape[1];
    for (int64_t i = 0; i < elements; ++i) {
        require(scanf("%" SCNd64, &batch->ids[i]) == 1 && batch->ids[i] >= 0,
                "invalid token id");
    }
    for (int64_t i = 0; i < elements; ++i) {
        require(scanf("%" SCNd64, &batch->mask[i]) == 1 &&
                    (batch->mask[i] == 0 || batch->mask[i] == 1),
                "invalid attention mask");
    }
}

static void attach_cuda(OrtSessionOptions *options) {
    OrtCUDAProviderOptionsV2 *cuda;
    const char *keys[] = {"device_id", "use_tf32"};
    const char *values[] = {"0", "0"};
    check(ort->CreateCUDAProviderOptions(&cuda));
    check(ort->UpdateCUDAProviderOptions(cuda, keys, values, 2));
    check(ort->SessionOptionsAppendExecutionProvider_CUDA_V2(options, cuda));
    ort->ReleaseCUDAProviderOptions(cuda);
}

static void read_scores(OrtValue *output, int64_t pairs, int print) {
    OrtTensorTypeAndShapeInfo *info;
    ONNXTensorElementDataType type;
    size_t rank;
    int64_t shape[2];
    void *values;
    check(ort->GetTensorTypeAndShape(output, &info));
    check(ort->GetDimensionsCount(info, &rank));
    require(rank == 2, "logits rank differs");
    check(ort->GetDimensions(info, shape, 2));
    require(shape[0] == pairs && shape[1] == 1, "logits shape differs");
    check(ort->GetTensorElementType(info, &type));
    check(ort->GetTensorMutableData(output, &values));
    require(type == ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT ||
                type == ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT16,
            "logits dtype differs");
    for (int64_t i = 0; i < pairs; ++i) {
        float score = type == ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT
                          ? ((const float *)values)[i]
                          : (float)((const _Float16 *)values)[i];
        require(isfinite(score), "non-finite logit");
        if (print) {
            printf(" %.9g", score);
        }
    }
    ort->ReleaseTensorTypeAndShapeInfo(info);
}

static void measure(OrtSession *session, OrtMemoryInfo *memory, Batch *batch,
                    int repetition, int index) {
    const char *input_names[] = {"input_ids", "attention_mask"};
    const char *output_names[] = {"logits"};
    OrtValue *inputs[2];
    OrtValue *output = NULL;
    size_t bytes = (size_t)(batch->shape[0] * batch->shape[1]) * sizeof(int64_t);
    check(ort->CreateTensorWithDataAsOrtValue(memory, batch->ids, bytes, batch->shape,
                                             2, ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64, &inputs[0]));
    check(ort->CreateTensorWithDataAsOrtValue(memory, batch->mask, bytes, batch->shape,
                                             2, ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64, &inputs[1]));
    double start = milliseconds();
    check(ort->Run(session, NULL, input_names, (const OrtValue *const *)inputs,
                   2, output_names, 1, &output));
    double elapsed = milliseconds() - start;
    printf("batch %d %d %.6f", repetition, index, elapsed);
    read_scores(output, batch->shape[0], repetition == 0);
    puts("");
    ort->ReleaseValue(output);
    ort->ReleaseValue(inputs[1]);
    ort->ReleaseValue(inputs[0]);
}

int main(int argc, char **argv) {
    require(argc == 4, "usage: linux-gte-probe MODEL ROUTE PROFILE_PREFIX_OR_DASH");
    int cuda = strcmp(argv[2], "cuda") == 0;
    require(cuda || strcmp(argv[2], "cpu") == 0, "unknown route");
    int trace = strcmp(argv[3], "-") != 0;
    int count;
    int repetitions;
    require(scanf("%d %d", &count, &repetitions) == 2 && count > 0 &&
                count <= MAX_BATCHES && repetitions > 0 && repetitions <= 25,
            "invalid number of batches or repetitions");
    for (int i = 0; i < count; ++i) {
        load_batch(&batches[i], cuda ? MAX_PAIRS : 4);
    }
    const OrtApiBase *base = OrtGetApiBase();
    require(strcmp(base->GetVersionString(), "1.30.0") == 0, "ORT version differs");
    ort = base->GetApi(ORT_API_VERSION);
    require(ort != NULL, "ORT API unavailable");

    OrtEnv *env;
    OrtSessionOptions *options;
    OrtSession *session;
    OrtMemoryInfo *memory;
    check(ort->CreateEnv(ORT_LOGGING_LEVEL_WARNING, "gte-linux-probe", &env));
    check(ort->DisableTelemetryEvents(env));
    check(ort->CreateSessionOptions(&options));
    check(ort->SetSessionGraphOptimizationLevel(options, ORT_ENABLE_ALL));
    check(ort->SetIntraOpNumThreads(options, 4));
    check(ort->SetInterOpNumThreads(options, 1));
    check(ort->SetSessionExecutionMode(options, ORT_SEQUENTIAL));
    check(ort->AddSessionConfigEntry(options, "session.intra_op.allow_spinning", "0"));
    if (trace) {
        check(ort->EnableProfiling(options, argv[3]));
    }
    if (cuda) {
        attach_cuda(options);
    }

    double start = milliseconds();
    check(ort->CreateSession(env, argv[1], options, &session));
    printf("init %.6f\n", milliseconds() - start);
    check(ort->CreateCpuMemoryInfo(OrtArenaAllocator, OrtMemTypeDefault, &memory));
    for (int pass = 0; pass < repetitions; ++pass) {
        for (int index = 0; index < count; ++index) {
            measure(session, memory, &batches[index], pass, index);
        }
    }
    if (trace) {
        OrtAllocator *allocator;
        char *profile;
        check(ort->GetAllocatorWithDefaultOptions(&allocator));
        check(ort->SessionEndProfiling(session, allocator, &profile));
        printf("profile %s\n", profile);
        check(ort->AllocatorFree(allocator, profile));
    }

    ort->ReleaseMemoryInfo(memory);
    ort->ReleaseSession(session);
    ort->ReleaseSessionOptions(options);
    ort->ReleaseEnv(env);
    return EXIT_SUCCESS;
}
