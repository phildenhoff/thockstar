# Thockstar Performance Benchmarks

- **Date:** 2026-12-02
- **Commit:** [`b15843f`](https://github.com/phildenhoff/thockstar/commit/b15843f) (`v0.1.0`)
- **Hardware:** Apple M2 Max (64 GB unified memory, `arm64`)
- **OS:** macOS 27.2.1 (Build `26B131`)
- **Build:** Release (`opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `RUSTFLAGS="-C target-cpu=native"`)

## Summary

| Metric | Measured Value | Real-Time Budget / Context |
|---|---|---|
| **Live Soak CPU (5+ days uptime)** | **`0.0%` CPU** | `3m 27s` total CPU across 5+ days of daily typing |
| **Idle CoreAudio Wakeups** | **`0 / sec`** | Auto-sleeps CoreAudio HAL (`AudioDeviceStop`) after `1.5s` of silence |
| **Physical Memory (`phys_footprint`)** | **`32 MB`** | Active soundpack bank `< 500 KB` RAM |
| **Background GPU / Metal Memory** | **`480 KB`** | `416 KB` CoreAnimation + `64 KB` IOAccelerator (Studio `NSHostingController` freed on close) |
| **Lock-Free Trigger Push (`CGEventTap`)** | **`12.5 ns / event`** | Wait-free cache-line-padded MPSC ring buffer |
| **Idle Audio Render (64f / 128f @ 48 kHz)** | **`7.6 ns` / `12.2 ns`** | **`0.0006%`** / **`0.0005%`** of 1 CPU core |
| **8-Voice Stereo Mix (128f, AArch64 ASM 16×)** | **`143.0 ns / buf`** | **`18,648×` real-time** (`0.0054%` of 2.67 ms budget) |
| **NEON Padé `tanh` Soft-Clip + `st2` Interleave (128f)** | **`53.2 ns / buf`** | Single-pass hardware `vst2q_f32` stereo interleave |
| **Full 4-Voice Polyphonic Render (128f @ 48 kHz)** | **`1.13 µs / buf`** | **`2,354×` real-time** (`0.042%` of 2.67 ms budget) |

---

## 1. Live Multi-Day Process Soak (`ps` & `footprint`)

Captured from a live signed `/Applications/Thockstar.app` instance (`PID 80532`) running continuously across 5 days of daily typing and Bluetooth/Speaker output switches:

```text
  PID  %CPU      TIME    RSS
80532   0.0   3:27.77  89600

======================================================================
Thockstar [80532]: 64-bit    Footprint: 32 MB (16384 bytes per page)
======================================================================
  Dirty      Clean  Reclaimable    Regions    Category
  20 MB        0 B          0 B         18    Malloc Small
3070 KB        0 B          0 B       1011    __DATA
2437 KB        0 B          0 B        996    __DATA_DIRTY
1520 KB        0 B          0 B         28    Untagged
 416 KB        0 B          0 B         26    CoreAnimation
  64 KB        0 B          0 B          2    IOAccelerator
```

---

## 2. Release Rust DSP Microbenchmarks

Run via:
```bash
RUSTFLAGS="-C target-cpu=native" cargo run --release --example bench --manifest-path rust/thockstar-core/Cargo.toml
```

### Mixer Kernel Showdown (Stereo L+R `mix_add`, 50,000 iterations)

| Buffer (48 kHz) | Voices | Scalar | Auto-Vec 8× | NEON 16× | AArch64 ASM 16× | ASM % of Audio Budget |
|---:|---:|---:|---:|---:|---:|---:|
| `64f` (1.33 ms) | 4 | `56.9 ns` | `148.1 ns` | `56.2 ns` | **`53.0 ns`** | `0.0040%` |
| `64f` (1.33 ms) | 8 | `82.6 ns` | `215.7 ns` | `81.5 ns` | **`79.2 ns`** | `0.0059%` |
| `128f` (2.67 ms) | 4 | `82.2 ns` | `211.3 ns` | `75.0 ns` | **`74.2 ns`** | `0.0028%` |
| `128f` (2.67 ms) | 8 | `145.4 ns` | `415.0 ns` | `143.6 ns` | **`143.0 ns`** | `0.0054%` |
| `128f` (2.67 ms) | 16 | `283.3 ns` | `819.9 ns` | `280.3 ns` | **`279.9 ns`** | `0.0105%` |
| `256f` (5.33 ms) | 8 | `273.3 ns` | `820.7 ns` | **`265.1 ns`** | `265.9 ns` | `0.0050%` |

### Bundled Soundpack Load & Memory Footprint (Decode + Resample + Silence-Trim + Mono Dedup)

| Pack | Load Time | Slices (Unique) | Decoded RAM | Press + Release |
|---|---:|---:|---:|:---:|
| MX Master 3 (`.mp3`) | `3.34 ms` | `8 (4)` | `68 KB` | Yes |
| SteelSeries Rival 3 (`.mp3`) | `4.66 ms` | `14 (7)` | `123 KB` | Yes |
| ASUS Crisp Mouse (`.mp3`) | `4.33 ms` | `14 (7)` | `126 KB` | Yes |
| PS5 Snappy Switch (`.mp3`) | `5.11 ms` | `16 (8)` | `261 KB` | Yes |
| Camera Latch (`.mp3`) | `3.55 ms` | `10 (5)` | `252 KB` | Yes |

---

## Architectural Choices Behind These Numbers

- **Zero-lock, zero-alloc audio hot path:** `CGEventTap` writes a single packed event to a cache-line-padded lock-free MPSC queue (`~12.5 ns`), and a pure-C `AudioDeviceIOProc` invokes Rust directly without Objective-C block or Swift ARC overhead.
- **Hand-tuned AArch64 NEON + Inline ASM:** Planar `f32` sample slices with automatic mono detection (`50%` RAM savings + fused single-load mono-to-stereo `ldp`/`fmla.4s`/`stp` assembly), 32.32 fixed-point NEON pitch interpolation, and fused NEON Padé `tanh` soft-clipping with hardware `st2` stereo interleave.
- **Idle Auto-Sleep (`AudioDeviceStop`):** After `1.5s` of silence, CoreAudio HAL stops waking the audio thread completely (`0 wakeups/sec`) and resumes immediately on the next keystroke or click.
- **On-demand Studio Window & Isolated SwiftUI State:** `StudioWindowController` tears down its `NSHostingController` on close (dropping GPU memory to `480 KB`), and high-frequency UI observables are isolated from root `AppState` so typing never triggers background SwiftUI layout passes.
- **Pure-C CoreAudio Property Listeners:** Uses `AudioObjectAddPropertyListener` / `AudioObjectRemovePropertyListener` with top-level `@convention(c)` functions + 120 ms debounced rebuilds to prevent Swift-to-ObjC block re-bridging leaks across Bluetooth switches.
