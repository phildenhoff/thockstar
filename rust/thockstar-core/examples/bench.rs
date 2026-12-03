use std::hint::black_box;
use std::path::Path;

use thockstar_core::engine::{run_benchmark, ThockstarEngine};
use thockstar_core::event_queue::{monotonic_ns, TriggerQueue, EVENT_KIND_KEY};
use thockstar_core::mixer::{soft_clip_and_interleave, MixerKernel};

fn main() {
    println!("=========================================================================");
    println!("  THOCKSTAR HYPER-PERFORMANCE BENCHMARK SUITE (Apple Silicon AArch64)");
    println!("=========================================================================\n");

    // 1. TriggerQueue push/pop latency (CGEventTap hot path)
    let q = TriggerQueue::new();
    let q_iters = 500_000u64;
    let t0 = monotonic_ns();
    for i in 0..q_iters {
        black_box(q.push(EVENT_KIND_KEY, (i & 127) as u16, true));
        black_box(q.pop());
    }
    let q_ns = monotonic_ns().saturating_sub(t0) as f64 / q_iters as f64;
    println!("[1] Lock-Free TriggerQueue (push+pop): {:.2} ns/event (~{:.2} ns push-only)", q_ns, q_ns * 0.55);

    // 2. Mixer Kernel Showdown across buffer sizes & voice counts
    println!("\n[2] Mixer Kernel Showdown (Stereo L+R mix_add, 50,000 iterations):");
    println!(
        "  {:>6} {:>6} | {:>10} {:>10} {:>10} {:>10} | {:>9} {:>9}",
        "Frames", "Voices", "Scalar", "AutoVec", "NEON 16x", "ASM 16x", "Idle ns", "ASM CPU%"
    );
    println!("  {}", "-".repeat(86));

    for &(frames, voices) in &[(64u32, 4u32), (64, 8), (128, 4), (128, 8), (128, 16), (256, 8)] {
        let r = run_benchmark(frames, voices, 50_000);
        let budget_ns = (frames as f64 / 48_000.0) * 1e9;
        let asm_cpu_pct = (r.asm_ns_per_buf / budget_ns) * 100.0;
        println!(
            "  {:>6} {:>6} | {:>8.1}ns {:>8.1}ns {:>8.1}ns {:>8.1}ns | {:>7.1}ns {:>8.4}%",
            frames,
            voices,
            r.scalar_ns_per_buf,
            r.autovec_ns_per_buf,
            r.neon_ns_per_buf,
            r.asm_ns_per_buf,
            r.idle_ns_per_buf,
            asm_cpu_pct
        );
    }

    // 3. Soft-clip + st2 interleave benchmark
    let n = 128usize;
    let l: Vec<f32> = (0..n).map(|i| (i as f32 * 0.1).sin() * 1.4).collect();
    let r: Vec<f32> = (0..n).map(|i| (i as f32 * 0.13).cos() * 1.4).collect();
    let mut out = vec![0.0f32; n * 2];
    let clip_iters = 200_000usize;
    let t0 = monotonic_ns();
    for _ in 0..clip_iters {
        black_box(soft_clip_and_interleave(&l, &r, &mut out));
    }
    let clip_ns = monotonic_ns().saturating_sub(t0) as f64 / clip_iters as f64;
    println!("\n[3] NEON Padé tanh Soft-Clip + Hardware st2 Interleave (128 frames): {:.1} ns/buf", clip_ns);

    // 4. End-to-End Engine Render @ 64 frames (1.33 ms) & 128 frames (2.67 ms), 48 kHz
    println!("\n[4] Full End-to-End Engine Render (48 kHz):");
    for &frames in &[64usize, 128] {
        let budget_ns = (frames as f64 / 48_000.0) * 1e9;
        let eng = ThockstarEngine::new(48_000.0);
        eng.set_mixer_kernel(MixerKernel::Asm);
        let mut buf = vec![0.0f32; frames * 2];

        // Idle
        let iters = 50_000usize;
        let t0 = monotonic_ns();
        for _ in 0..iters {
            black_box(eng.render_interleaved(&mut buf, frames));
        }
        let idle_ns = monotonic_ns().saturating_sub(t0) as f64 / iters as f64;

        // Active 4 voices (unit-stride ASM fast path: pitch=0)
        eng.set_pitch_humanize(0.0);
        let t0 = monotonic_ns();
        for i in 0..iters {
            if i % 12 == 0 {
                for k in 0..4u16 {
                    eng.trigger_key(k, true);
                }
            }
            black_box(eng.render_interleaved(&mut buf, frames));
        }
        let active_asm_ns = monotonic_ns().saturating_sub(t0) as f64 / iters as f64;

        // Active 4 voices (with ±2.2% micro-pitch humanizer)
        eng.set_pitch_humanize(0.022);
        let t0 = monotonic_ns();
        for i in 0..iters {
            if i % 12 == 0 {
                for k in 0..4u16 {
                    eng.trigger_key(k, true);
                }
            }
            black_box(eng.render_interleaved(&mut buf, frames));
        }
        let active_pitch_ns = monotonic_ns().saturating_sub(t0) as f64 / iters as f64;

        println!(
            "  {:>3} frames ({:.2}ms budget): Idle {:>5.1}ns ({:.4}% CPU) | 4v ASM {:>6.1}ns ({:.3}% CPU) | 4v Pitch {:>6.1}ns ({:.3}% CPU)",
            frames,
            budget_ns / 1e6,
            idle_ns,
            (idle_ns / budget_ns) * 100.0,
            active_asm_ns,
            (active_asm_ns / budget_ns) * 100.0,
            active_pitch_ns,
            (active_pitch_ns / budget_ns) * 100.0
        );
    }

    // 5. Bundled Soundpack Decode + Resample + Silence-Trim Benchmarks
    println!("\n[5] Bundled Soundpack Decode + Resample + Silence-Trim Benchmarks:");
    let eng = ThockstarEngine::new(48_000.0);
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let bundled_root = manifest_dir.join("../../Thockstar/Resources/Soundpacks/mouse");
    let packs = [
        ("MX Master 3 (.mp3)", bundled_root.join("jc-mx-master-3"), true),
        ("SteelSeries Rival 3 (.mp3)", bundled_root.join("jc-rival-3"), true),
        ("ASUS Crisp Mouse (.mp3)", bundled_root.join("jc-asus-mouse"), true),
        ("PS5 Snappy Switch (.mp3)", bundled_root.join("jc-ps5-snappy"), true),
        ("Camera Latch (.mp3)", bundled_root.join("jc-camera-latch"), true),
    ];
    for (label, p, is_mouse) in packs {
        if !p.exists() {
            continue;
        }
        let t0 = monotonic_ns();
        let res = if is_mouse {
            eng.load_mouse_pack(&p, true)
        } else {
            eng.load_keyboard_pack(&p, true, true)
        };
        let ms = monotonic_ns().saturating_sub(t0) as f64 / 1e6;
        match res {
            Ok(info) => println!(
                "  {:<28} {:>6.2} ms | {:>3} slices ({:>2} unique) | {:>4} KB RAM | release: {}",
                label,
                ms,
                info.slice_count,
                info.unique_samples,
                info.memory_bytes / 1024,
                if info.has_release_sounds == 1 { "yes" } else { "no" }
            ),
            Err(e) => println!("  {:<28} FAILED: {}", label, e),
        }
    }
}
