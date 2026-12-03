#ifndef THOCKSTAR_CORE_H
#define THOCKSTAR_CORE_H

#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ThockstarEngine ThockstarEngine;

typedef enum ThockstarRandomMode {
    THOCKSTAR_RANDOM_SMART = 0,     // Randomizes alphanumeric keys across pool; keeps Space/Enter/Backspace/Shift distinct
    THOCKSTAR_RANDOM_ALL = 1,       // Every keypress picks a fresh randomized sample from the pack
    THOCKSTAR_RANDOM_EXACT = 2,     // Exact per-key mapping from pack (still anti-repeats if multi-sampled)
} ThockstarRandomMode;

typedef enum ThockstarMixerKernel {
    THOCKSTAR_KERNEL_ASM = 0,       // Hand-tuned AArch64 NEON assembly (ldp/fmla/stp + st2 interleave)
    THOCKSTAR_KERNEL_NEON = 1,      // Explicit AArch64 NEON intrinsics
    THOCKSTAR_KERNEL_AUTOVEC = 2,   // Rust auto-vectorized chunked loop
    THOCKSTAR_KERNEL_SCALAR = 3,    // Plain scalar reference loop
} ThockstarMixerKernel;

typedef struct ThockstarTelemetry {
    uint64_t total_key_triggers;
    uint64_t total_mouse_triggers;
    uint64_t render_calls;
    uint64_t active_render_calls;
    uint64_t idle_render_calls;
    uint32_t active_voices;
    uint32_t peak_voices;
    uint64_t last_render_ns;
    uint64_t avg_active_render_ns;
    uint64_t max_active_render_ns;
    uint64_t avg_idle_render_ns;
    uint64_t last_trigger_latency_us;
    uint64_t avg_trigger_latency_us;
    float peak_level;
} ThockstarTelemetry;

typedef struct ThockstarPackInfo {
    uint32_t slice_count;
    uint32_t unique_samples;
    uint32_t has_release_sounds;
    uint32_t total_frames;
    uint32_t memory_bytes;
} ThockstarPackInfo;

typedef struct ThockstarBenchResult {
    double scalar_ns_per_buf;
    double autovec_ns_per_buf;
    double neon_ns_per_buf;
    double asm_ns_per_buf;
    double idle_ns_per_buf;
    double full_render_ns_per_buf;
    uint32_t frames_per_buf;
    uint32_t voice_count;
} ThockstarBenchResult;

// Lifecycle
ThockstarEngine* thockstar_engine_create(double sample_rate);
void thockstar_engine_destroy(ThockstarEngine* engine);
void thockstar_engine_set_sample_rate(ThockstarEngine* engine, double sample_rate);

// Real-time triggers (lock-free, wait-free, ~5ns, safe from CGEventTap thread)
void thockstar_trigger_key(ThockstarEngine* engine, uint16_t cg_keycode, bool is_down);
void thockstar_trigger_mouse(ThockstarEngine* engine, uint8_t button, bool is_down);

// Real-time CoreAudio render callback (zero-alloc, zero-lock, SIMD/ASM)
// Renders `frame_count` stereo interleaved float32 samples into `out_interleaved`.
// Returns number of active voices rendered (0 if completely silent/idle).
uint32_t thockstar_render_interleaved(
    ThockstarEngine* engine,
    float* out_interleaved,
    uint32_t frame_count
);

// Planar variant for non-interleaved CoreAudio devices
uint32_t thockstar_render_planar(
    ThockstarEngine* engine,
    float* out_left,
    float* out_right,
    uint32_t frame_count
);

// Pack loading (call from background/control thread; swaps atomically without glitching audio)
bool thockstar_load_keyboard_pack(
    ThockstarEngine* engine,
    const char* pack_dir_utf8,
    bool trim_silence,
    bool auto_split_release,
    ThockstarPackInfo* out_info
);

bool thockstar_load_mouse_pack(
    ThockstarEngine* engine,
    const char* pack_dir_utf8,
    bool trim_silence,
    ThockstarPackInfo* out_info
);

void thockstar_load_builtin_keyboard_pack(ThockstarEngine* engine, ThockstarPackInfo* out_info);
void thockstar_load_builtin_mouse_pack(ThockstarEngine* engine, ThockstarPackInfo* out_info);

// Parameters (atomic, real-time safe)
void thockstar_set_enabled(ThockstarEngine* engine, bool enabled);
void thockstar_set_keyboard_enabled(ThockstarEngine* engine, bool enabled);
void thockstar_set_mouse_enabled(ThockstarEngine* engine, bool enabled);
void thockstar_set_keyboard_gain(ThockstarEngine* engine, float gain);
void thockstar_set_mouse_gain(ThockstarEngine* engine, float gain);
void thockstar_set_master_gain(ThockstarEngine* engine, float gain);
void thockstar_set_key_up_enabled(ThockstarEngine* engine, bool enabled);
void thockstar_set_mouse_up_enabled(ThockstarEngine* engine, bool enabled);
void thockstar_set_random_mode(ThockstarEngine* engine, ThockstarRandomMode mode);
void thockstar_set_pitch_humanize(ThockstarEngine* engine, float amount); // 0.0 .. 0.08 (e.g. 0.025 = ±2.5%)
void thockstar_set_gain_humanize(ThockstarEngine* engine, float amount);  // 0.0 .. 0.25 (e.g. 0.08 = ±8%)
void thockstar_set_spatial_pan(ThockstarEngine* engine, float width);     // 0.0 .. 1.0
void thockstar_set_board_acoustics(ThockstarEngine* engine, float amount); // 0.0 .. 1.0
void thockstar_set_mixer_kernel(ThockstarEngine* engine, ThockstarMixerKernel kernel);
void thockstar_set_telemetry_active(ThockstarEngine* engine, bool active);

// Telemetry & built-in benchmark
void thockstar_get_telemetry(const ThockstarEngine* engine, ThockstarTelemetry* out_telemetry);
void thockstar_reset_telemetry(ThockstarEngine* engine);
void thockstar_run_benchmark(
    uint32_t frames_per_buf,
    uint32_t voice_count,
    uint32_t iterations,
    ThockstarBenchResult* out_result
);

#ifdef __cplusplus
}
#endif

#endif /* THOCKSTAR_CORE_H */
