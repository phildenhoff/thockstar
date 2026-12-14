# Thockstar

A native, hyper-performant macOS mechanical keyboard & mouse sound engine built with **SwiftUI + CoreAudio HAL + Rust (AArch64 NEON/ASM)**.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/thockstar-hero-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/thockstar-hero-light.png">
  <img alt="Thockstar Studio and Menu Bar Popover" src="docs/assets/thockstar-hero-light.png">
</picture>

## Download

Grab the latest signed & notarized Apple Silicon (`arm64`) `.dmg` from [**GitHub Releases**](https://github.com/phildenhoff/thockstar/releases/latest):

1. Open `Thockstar-*-arm64.dmg` and drag **Thockstar** to **Applications**.
2. Launch Thockstar from Applications—it lives quietly in your menu bar.
3. Grant **Accessibility** permission when prompted so Thockstar can hear global keystrokes and mouse clicks.

> Requires **macOS 14.2+** on **Apple Silicon (M1 or newer)**.

## Why Thockstar?

- **Organic, Non-Repetitive Acoustics:** Multi-sample anti-repeat randomization (`Smart`, `Full Random`, or `Per-Key`), subtle micro-pitch & velocity humanization, key-column stereo panning, and **Board Acoustics** modeling that gives Spacebar, Enter, Backspace, edge modifiers (`Tab`/`Caps`/`Shift`/`Ctrl`/`Opt`/`Cmd`), and individual letter keys their own repeatable physical resonance—even on 1–3 sample packs.
- **Keyboard & Mouse Clicks:** Plays both press and release sounds for your keyboard and mouse. Ships out of the box with **11 curated MIT-licensed mechanical keyboard switches** (Everglide Oreo, Crystal Purple, Gateron Ink Black/Red, Turquoise Tealios, NovelKeys Cream, Kailh Box Navy, Alps SKCM Blue, Cherry MX Brown/Blue PBT) plus **5 multi-sampled mouse/switch packs** from [Josh W. Comeau's `button-sounds`](https://buttons.joshwcomeau.com).
- **Drop-In Mechvibes Compatibility:** Auto-discovers installed Mechvibes soundpacks, supports drag-and-drop `.zip` / folder import, and lets you paste any `mechvibes.com/sound-packs/...` URL directly into **Import URL…**. Supports V1 & V2 packs across `.wav`, `.ogg`, `.mp3`, `.flac`, and `.m4a`, with automatic leading/trailing silence trimming for instant transient attack.
- **Latency-Free & Virtually Zero CPU:** Runs at **`0.0%` idle CPU** (auto-sleeps CoreAudio HAL after `1.5s` of silence), **`32 MB` physical memory**, and **`143 ns`** for 8-voice stereo mixing on Apple M2 Max. See full measurements in [**`docs/BENCHMARKS.md`**](docs/BENCHMARKS.md).
- **Tactile Studio Playground:** Audition packs on an interactive 4-row 65% sculpted 3D keyboard & mouse deck, tune acoustics in real time, and run the built-in Scalar vs. Auto-Vec vs. NEON vs. AArch64 Inline ASM benchmark right inside the app.

---

<details>
<summary><strong>Technical Details &amp; Building Locally</strong></summary>

### Architecture
- **Rust Audio Core (`rust/thockstar-core`):** Static library (`libthockstar_core.a`) exposing a C FFI ([`thockstar_core.h`](rust/thockstar-core/include/thockstar_core.h)):
  - Lock-free cache-line-padded MPSC trigger queue (`~12.5 ns` push from `CGEventTap`).
  - 32-voice polyphonic engine with selectable mixing kernels (`AArch64 Inline ASM 16×`, `NEON 16×`, `Auto-Vec 8×`, `Scalar`), fused mono-to-stereo ASM mixing, 32.32 fixed-point NEON pitch interpolation, and NEON Padé `tanh` soft-clipping fused with hardware `st2` stereo interleave.
  - Pure-Rust `symphonia` decoder with automatic mono detection, slice deduplication, and leading/trailing silence trimming.
- **CoreAudio HAL Output (`Thockstar/Audio/CoreAudioOutputEngine.swift`):**
  - Pure-C `AudioDeviceIOProc` (zero Objective-C/Swift allocations on the audio thread) with automatic Bluetooth transport detection (`kAudioDevicePropertyTransportType`), device/sample-rate hot-switching via pure-C `AudioObjectAddPropertyListener` callbacks with 120 ms debouncing, and 1.5s idle auto-sleep.
- **Native macOS UI (`Thockstar/Views/`):**
  - Lightweight `MenuBarExtra` popover + on-demand AppKit `StudioWindowController` that releases its `NSHostingController` and Metal backing textures when closed.

### Prerequisites
- macOS 14.2+ (Apple Silicon)
- Xcode 16+
- Rust toolchain (`rustup` / `cargo`)
- [XcodeGen](https://github.com/yonaskolb/XcodeGen) (`brew install xcodegen`)

### Build & Run Locally
```bash
xcodegen generate
xcodebuild -project Thockstar.xcodeproj -scheme Thockstar -configuration Release -derivedDataPath build build
open build/Build/Products/Release/Thockstar.app
```

### Run Rust Unit Tests & Benchmarks
```bash
cargo test --release --manifest-path rust/thockstar-core/Cargo.toml
RUSTFLAGS="-C target-cpu=native" cargo run --release --example bench --manifest-path rust/thockstar-core/Cargo.toml
```

</details>

## Credits & License

MIT — see [LICENSE](LICENSE). Bundled soundpacks are MIT-licensed recordings from [`hainguyents13/mechvibes`](https://github.com/hainguyents13/mechvibes) (Hải Nguyễn), [`tplai/kbsim`](https://github.com/tplai/kbsim) (Thomas Lai), and [`joshwcomeau/button-sounds`](https://github.com/joshwcomeau/button-sounds) (Josh W. Comeau) — see [NOTICE.md](NOTICE.md) for full credits and licenses.
