import Foundation

enum RandomizationMode: Int, CaseIterable, Identifiable, Codable {
    case smart = 0
    case all = 1
    case exact = 2

    var id: Int { rawValue }

    var label: String {
        switch self {
        case .smart: return "Smart"
        case .all: return "Full Random"
        case .exact: return "Per-Key"
        }
    }

    var subtitle: String {
        switch self {
        case .smart: return "Randomizes typing keys; keeps Space, Enter & Backspace distinct"
        case .all: return "Every keypress picks a fresh randomized sample without repeats"
        case .exact: return "Plays the exact mapped key slice from the soundpack"
        }
    }

    var cValue: ThockstarRandomMode {
        switch self {
        case .smart: return THOCKSTAR_RANDOM_SMART
        case .all: return THOCKSTAR_RANDOM_ALL
        case .exact: return THOCKSTAR_RANDOM_EXACT
        }
    }
}

enum MixerKernelOption: Int, CaseIterable, Identifiable, Codable {
    case asm = 0
    case neon = 1
    case autovec = 2
    case scalar = 3

    var id: Int { rawValue }

    var label: String {
        switch self {
        case .asm: return "AArch64 ASM"
        case .neon: return "NEON SIMD"
        case .autovec: return "Auto-Vec"
        case .scalar: return "Scalar"
        }
    }

    var cValue: ThockstarMixerKernel {
        switch self {
        case .asm: return THOCKSTAR_KERNEL_ASM
        case .neon: return THOCKSTAR_KERNEL_NEON
        case .autovec: return THOCKSTAR_KERNEL_AUTOVEC
        case .scalar: return THOCKSTAR_KERNEL_SCALAR
        }
    }
}

/// Thin, zero-overhead Swift wrapper around the Rust `ThockstarEngine` pointer.
final class ThockstarBridge: @unchecked Sendable {
    let rawHandle: OpaquePointer

    init(sampleRate: Double = 48_000.0) {
        guard let ptr = thockstar_engine_create(sampleRate) else {
            fatalError("Failed to allocate ThockstarEngine")
        }
        self.rawHandle = ptr
    }

    deinit {
        thockstar_engine_destroy(rawHandle)
    }

    func setSampleRate(_ sr: Double) {
        thockstar_engine_set_sample_rate(rawHandle, sr)
    }

    @inline(__always)
    func triggerKey(_ cgKeyCode: UInt16, isDown: Bool) {
        thockstar_trigger_key(rawHandle, cgKeyCode, isDown)
    }

    @inline(__always)
    func triggerMouse(_ button: UInt8, isDown: Bool) {
        thockstar_trigger_mouse(rawHandle, button, isDown)
    }

    func loadKeyboardPack(directory: URL, trimSilence: Bool = true, autoSplitRelease: Bool = true) -> ThockstarPackInfo? {
        var info = ThockstarPackInfo()
        let ok = directory.path.withCString { cstr in
            thockstar_load_keyboard_pack(rawHandle, cstr, trimSilence, autoSplitRelease, &info)
        }
        return ok ? info : nil
    }

    func loadMousePack(directory: URL, trimSilence: Bool = true) -> ThockstarPackInfo? {
        var info = ThockstarPackInfo()
        let ok = directory.path.withCString { cstr in
            thockstar_load_mouse_pack(rawHandle, cstr, trimSilence, &info)
        }
        return ok ? info : nil
    }

    func loadBuiltinKeyboardPack() -> ThockstarPackInfo {
        var info = ThockstarPackInfo()
        thockstar_load_builtin_keyboard_pack(rawHandle, &info)
        return info
    }

    func loadBuiltinMousePack() -> ThockstarPackInfo {
        var info = ThockstarPackInfo()
        thockstar_load_builtin_mouse_pack(rawHandle, &info)
        return info
    }

    func setEnabled(_ v: Bool) { thockstar_set_enabled(rawHandle, v) }
    func setKeyboardEnabled(_ v: Bool) { thockstar_set_keyboard_enabled(rawHandle, v) }
    func setMouseEnabled(_ v: Bool) { thockstar_set_mouse_enabled(rawHandle, v) }
    func setKeyboardGain(_ v: Float) { thockstar_set_keyboard_gain(rawHandle, v) }
    func setMouseGain(_ v: Float) { thockstar_set_mouse_gain(rawHandle, v) }
    func setMasterGain(_ v: Float) { thockstar_set_master_gain(rawHandle, v) }
    func setKeyUpEnabled(_ v: Bool) { thockstar_set_key_up_enabled(rawHandle, v) }
    func setMouseUpEnabled(_ v: Bool) { thockstar_set_mouse_up_enabled(rawHandle, v) }
    func setRandomMode(_ m: RandomizationMode) { thockstar_set_random_mode(rawHandle, m.cValue) }
    func setPitchHumanize(_ v: Float) { thockstar_set_pitch_humanize(rawHandle, v) }
    func setGainHumanize(_ v: Float) { thockstar_set_gain_humanize(rawHandle, v) }
    func setSpatialPan(_ v: Float) { thockstar_set_spatial_pan(rawHandle, v) }
    func setBoardAcoustics(_ v: Float) { thockstar_set_board_acoustics(rawHandle, v) }
    func setMixerKernel(_ k: MixerKernelOption) { thockstar_set_mixer_kernel(rawHandle, k.cValue) }
    func setTelemetryActive(_ active: Bool) { thockstar_set_telemetry_active(rawHandle, active) }

    func telemetry() -> ThockstarTelemetry {
        var snap = ThockstarTelemetry()
        thockstar_get_telemetry(rawHandle, &snap)
        return snap
    }

    func resetTelemetry() {
        thockstar_reset_telemetry(rawHandle)
    }

    static func runBenchmark(framesPerBuf: UInt32 = 128, voices: UInt32 = 8, iterations: UInt32 = 10_000) -> ThockstarBenchResult {
        var res = ThockstarBenchResult()
        thockstar_run_benchmark(framesPerBuf, voices, iterations, &res)
        return res
    }
}
