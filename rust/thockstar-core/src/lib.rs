pub mod engine;
pub mod event_queue;
pub mod keymap;
pub mod mixer;
pub mod soundpack;

use std::ffi::CStr;
use std::os::raw::c_char;
use std::path::Path;
use std::slice;

use engine::{BenchResult, PackInfo, RandomMode, TelemetrySnapshot, ThockstarEngine};
use mixer::MixerKernel;

#[no_mangle]
pub extern "C" fn thockstar_engine_create(sample_rate: f64) -> *mut ThockstarEngine {
    Box::into_raw(Box::new(ThockstarEngine::new(sample_rate)))
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_engine_destroy(engine: *mut ThockstarEngine) {
    if !engine.is_null() {
        drop(Box::from_raw(engine));
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_engine_set_sample_rate(
    engine: *mut ThockstarEngine,
    sample_rate: f64,
) {
    if let Some(eng) = engine.as_ref() {
        eng.set_sample_rate(sample_rate);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_trigger_key(
    engine: *mut ThockstarEngine,
    cg_keycode: u16,
    is_down: bool,
) {
    if let Some(eng) = engine.as_ref() {
        eng.trigger_key(cg_keycode, is_down);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_trigger_mouse(
    engine: *mut ThockstarEngine,
    button: u8,
    is_down: bool,
) {
    if let Some(eng) = engine.as_ref() {
        eng.trigger_mouse(button, is_down);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_render_interleaved(
    engine: *mut ThockstarEngine,
    out_interleaved: *mut f32,
    frame_count: u32,
) -> u32 {
    if engine.is_null() || out_interleaved.is_null() || frame_count == 0 {
        return 0;
    }
    let eng = &*engine;
    let buf = slice::from_raw_parts_mut(out_interleaved, frame_count as usize * 2);
    eng.render_interleaved(buf, frame_count as usize)
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_render_planar(
    engine: *mut ThockstarEngine,
    out_left: *mut f32,
    out_right: *mut f32,
    frame_count: u32,
) -> u32 {
    if engine.is_null() || out_left.is_null() || out_right.is_null() || frame_count == 0 {
        return 0;
    }
    let eng = &*engine;
    let n = frame_count as usize;
    let l = slice::from_raw_parts_mut(out_left, n);
    let r = slice::from_raw_parts_mut(out_right, n);
    eng.render_planar(l, r, n)
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_load_keyboard_pack(
    engine: *mut ThockstarEngine,
    pack_dir_utf8: *const c_char,
    trim_silence: bool,
    auto_split_release: bool,
    out_info: *mut PackInfo,
) -> bool {
    let Some(eng) = engine.as_ref() else {
        return false;
    };
    if pack_dir_utf8.is_null() {
        return false;
    }
    let Ok(path_str) = CStr::from_ptr(pack_dir_utf8).to_str() else {
        return false;
    };
    match eng.load_keyboard_pack(Path::new(path_str), trim_silence, auto_split_release) {
        Ok(info) => {
            if !out_info.is_null() {
                *out_info = info;
            }
            true
        }
        Err(_) => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_load_mouse_pack(
    engine: *mut ThockstarEngine,
    pack_dir_utf8: *const c_char,
    trim_silence: bool,
    out_info: *mut PackInfo,
) -> bool {
    let Some(eng) = engine.as_ref() else {
        return false;
    };
    if pack_dir_utf8.is_null() {
        return false;
    }
    let Ok(path_str) = CStr::from_ptr(pack_dir_utf8).to_str() else {
        return false;
    };
    match eng.load_mouse_pack(Path::new(path_str), trim_silence) {
        Ok(info) => {
            if !out_info.is_null() {
                *out_info = info;
            }
            true
        }
        Err(_) => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_load_builtin_keyboard_pack(
    engine: *mut ThockstarEngine,
    out_info: *mut PackInfo,
) {
    if let Some(eng) = engine.as_ref() {
        let info = eng.load_builtin_keyboard_pack();
        if !out_info.is_null() {
            *out_info = info;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_load_builtin_mouse_pack(
    engine: *mut ThockstarEngine,
    out_info: *mut PackInfo,
) {
    if let Some(eng) = engine.as_ref() {
        let info = eng.load_builtin_mouse_pack();
        if !out_info.is_null() {
            *out_info = info;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_set_enabled(engine: *mut ThockstarEngine, enabled: bool) {
    if let Some(eng) = engine.as_ref() {
        eng.set_enabled(enabled);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_set_keyboard_enabled(
    engine: *mut ThockstarEngine,
    enabled: bool,
) {
    if let Some(eng) = engine.as_ref() {
        eng.set_keyboard_enabled(enabled);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_set_mouse_enabled(engine: *mut ThockstarEngine, enabled: bool) {
    if let Some(eng) = engine.as_ref() {
        eng.set_mouse_enabled(enabled);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_set_keyboard_gain(engine: *mut ThockstarEngine, gain: f32) {
    if let Some(eng) = engine.as_ref() {
        eng.set_keyboard_gain(gain);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_set_mouse_gain(engine: *mut ThockstarEngine, gain: f32) {
    if let Some(eng) = engine.as_ref() {
        eng.set_mouse_gain(gain);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_set_master_gain(engine: *mut ThockstarEngine, gain: f32) {
    if let Some(eng) = engine.as_ref() {
        eng.set_master_gain(gain);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_set_key_up_enabled(
    engine: *mut ThockstarEngine,
    enabled: bool,
) {
    if let Some(eng) = engine.as_ref() {
        eng.set_key_up_enabled(enabled);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_set_mouse_up_enabled(
    engine: *mut ThockstarEngine,
    enabled: bool,
) {
    if let Some(eng) = engine.as_ref() {
        eng.set_mouse_up_enabled(enabled);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_set_random_mode(
    engine: *mut ThockstarEngine,
    mode: RandomMode,
) {
    if let Some(eng) = engine.as_ref() {
        eng.set_random_mode(mode);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_set_pitch_humanize(engine: *mut ThockstarEngine, amount: f32) {
    if let Some(eng) = engine.as_ref() {
        eng.set_pitch_humanize(amount);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_set_gain_humanize(engine: *mut ThockstarEngine, amount: f32) {
    if let Some(eng) = engine.as_ref() {
        eng.set_gain_humanize(amount);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_set_spatial_pan(engine: *mut ThockstarEngine, width: f32) {
    if let Some(eng) = engine.as_ref() {
        eng.set_spatial_pan(width);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_set_board_acoustics(engine: *mut ThockstarEngine, amount: f32) {
    if let Some(eng) = engine.as_ref() {
        eng.set_board_acoustics(amount);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_set_mixer_kernel(
    engine: *mut ThockstarEngine,
    kernel: MixerKernel,
) {
    if let Some(eng) = engine.as_ref() {
        eng.set_mixer_kernel(kernel);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_set_telemetry_active(
    engine: *mut ThockstarEngine,
    active: bool,
) {
    if let Some(eng) = engine.as_ref() {
        eng.set_telemetry_active(active);
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_get_telemetry(
    engine: *const ThockstarEngine,
    out_telemetry: *mut TelemetrySnapshot,
) {
    if let Some(eng) = engine.as_ref() {
        if !out_telemetry.is_null() {
            *out_telemetry = eng.telemetry();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_reset_telemetry(engine: *mut ThockstarEngine) {
    if let Some(eng) = engine.as_ref() {
        eng.reset_telemetry();
    }
}

#[no_mangle]
pub unsafe extern "C" fn thockstar_run_benchmark(
    frames_per_buf: u32,
    voice_count: u32,
    iterations: u32,
    out_result: *mut BenchResult,
) {
    if !out_result.is_null() {
        *out_result = engine::run_benchmark(frames_per_buf, voice_count, iterations);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::{mix_add_asm, mix_add_autovec, mix_add_neon, mix_add_scalar};

    #[test]
    fn mixer_kernels_match_bit_accurately() {
        let n = 133; // non-multiple of 16 to test both SIMD body and scalar tail
        let src: Vec<f32> = (0..n).map(|i| (i as f32 * 0.13).sin()).collect();
        let init: Vec<f32> = (0..n).map(|i| (i as f32 * 0.05).cos() * 0.3).collect();
        let gain = 0.73f32;

        let mut d_scalar = init.clone();
        let mut d_autovec = init.clone();
        let mut d_neon = init.clone();
        let mut d_asm = init.clone();

        mix_add_scalar(&mut d_scalar, &src, gain);
        mix_add_autovec(&mut d_autovec, &src, gain);
        mix_add_neon(&mut d_neon, &src, gain);
        mix_add_asm(&mut d_asm, &src, gain);

        for i in 0..n {
            assert!((d_scalar[i] - d_autovec[i]).abs() < 1e-6, "autovec mismatch at {i}");
            assert!((d_scalar[i] - d_neon[i]).abs() < 1e-6, "neon mismatch at {i}");
            assert!((d_scalar[i] - d_asm[i]).abs() < 1e-6, "asm mismatch at {i}");
        }
    }

    #[test]
    fn engine_renders_and_goes_idle() {
        let eng = ThockstarEngine::new(48_000.0);
        let mut buf = vec![0.0f32; 128 * 2];

        // Starts idle
        assert_eq!(eng.render_interleaved(&mut buf, 128), 0);

        // Trigger key + mouse
        eng.trigger_key(0x00, true); // KeyA
        eng.trigger_mouse(0, true);  // Left click
        let active = eng.render_interleaved(&mut buf, 128);
        assert_eq!(active, 2);
        let peak = buf.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(peak > 0.01, "expected audible output, got peak {peak}");

        // Render until voices finish
        for _ in 0..100 {
            eng.render_interleaved(&mut buf, 128);
        }
        assert_eq!(eng.render_interleaved(&mut buf, 128), 0);
    }

    #[test]
    fn loads_bundled_soundpacks() {
        let eng = ThockstarEngine::new(48_000.0);
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mouse_path = manifest_dir.join("../../Thockstar/Resources/Soundpacks/mouse/jc-mx-master-3");
        if mouse_path.exists() {
            let info = eng.load_mouse_pack(&mouse_path, true).expect("load bundled mouse pack");
            assert!(info.slice_count >= 4);
            assert_eq!(info.has_release_sounds, 1);
        }
    }

    #[test]
    fn auto_split_detects_double_transient_and_skips_single() {
        use crate::soundpack::detect_release_split_frame;
        let sr = 48_000.0;
        let n = (sr * 0.180) as usize; // 180 ms
        let mut double_sig = vec![0.0f32; n];
        let mut single_sig = vec![0.0f32; n];
        for i in 0..n {
            let t = i as f64 / sr;
            // Press transient at 4 ms
            let d1 = (-((t - 0.004).max(0.0)) * 180.0).exp() * if t >= 0.004 { 1.0 } else { 0.0 };
            // Release transient at 85 ms
            let d2 = (-((t - 0.085).max(0.0)) * 220.0).exp() * if t >= 0.085 { 0.45 } else { 0.0 };
            let carrier = (2.0 * std::f64::consts::PI * 900.0 * t).sin();
            single_sig[i] = (carrier * d1) as f32;
            double_sig[i] = (carrier * (d1 + d2)) as f32;
        }
        assert!(detect_release_split_frame(&single_sig, &single_sig, sr).is_none());
        let split = detect_release_split_frame(&double_sig, &double_sig, sr)
            .expect("expected valley split on double-transient slice");
        let split_ms = (split as f64 / sr) * 1000.0;
        assert!(split_ms > 35.0 && split_ms < 85.0, "unexpected split at {split_ms:.1} ms");
    }
}
