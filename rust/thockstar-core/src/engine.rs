use std::cell::UnsafeCell;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::event_queue::{monotonic_ns, TriggerEvent, TriggerQueue, EVENT_KIND_KEY, EVENT_KIND_MOUSE};
use crate::keymap::{key_acoustic_profile, key_category, key_spatial_x, KeyCategory};
use crate::mixer::{
    mix_add, mix_add_mono_to_stereo, mix_add_pitched, mix_add_pitched_mono,
    soft_clip_and_interleave, soft_clip_planar, MixerKernel,
};
use crate::soundpack::SampleBank;

pub const MAX_VOICES: usize = 32;
pub const MAX_SCRATCH_FRAMES: usize = 512;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RandomMode {
    Smart = 0,
    All = 1,
    Exact = 2,
}

impl RandomMode {
    #[inline(always)]
    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Smart,
            1 => Self::All,
            _ => Self::Exact,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct TelemetrySnapshot {
    pub total_key_triggers: u64,
    pub total_mouse_triggers: u64,
    pub render_calls: u64,
    pub active_render_calls: u64,
    pub idle_render_calls: u64,
    pub active_voices: u32,
    pub peak_voices: u32,
    pub last_render_ns: u64,
    pub avg_active_render_ns: u64,
    pub max_active_render_ns: u64,
    pub avg_idle_render_ns: u64,
    pub last_trigger_latency_us: u64,
    pub avg_trigger_latency_us: u64,
    pub peak_level: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct PackInfo {
    pub slice_count: u32,
    pub unique_samples: u32,
    pub has_release_sounds: u32,
    pub total_frames: u32,
    pub memory_bytes: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct BenchResult {
    pub scalar_ns_per_buf: f64,
    pub autovec_ns_per_buf: f64,
    pub neon_ns_per_buf: f64,
    pub asm_ns_per_buf: f64,
    pub idle_ns_per_buf: f64,
    pub full_render_ns_per_buf: f64,
    pub frames_per_buf: u32,
    pub voice_count: u32,
}

#[derive(Clone, Copy)]
struct Voice {
    active: bool,
    is_mouse: bool,
    slice_idx: u16,
    frame_pos: usize,
    phase: f64,
    rate: f64,
    gain_l: f32,
    gain_r: f32,
    age: u64,
}

impl Voice {
    const INACTIVE: Self = Self {
        active: false,
        is_mouse: false,
        slice_idx: 0,
        frame_pos: 0,
        phase: 0.0,
        rate: 1.0,
        gain_l: 0.0,
        gain_r: 0.0,
        age: 0,
    };
}

struct AudioThreadState {
    voices: [Voice; MAX_VOICES],
    active_count: u32,
    voice_seq: u64,
    rng_state: u64,
    last_key_slice: u16,
    last_mouse_slice: u16,
    kb_bank: Arc<SampleBank>,
    mouse_bank: Arc<SampleBank>,
    kb_gen: u64,
    mouse_gen: u64,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
}

impl AudioThreadState {
    fn new(kb_bank: Arc<SampleBank>, mouse_bank: Arc<SampleBank>) -> Self {
        Self {
            voices: [Voice::INACTIVE; MAX_VOICES],
            active_count: 0,
            voice_seq: 0,
            rng_state: 0x9E37_79B9_7F4A_7C15 ^ monotonic_ns().max(1),
            last_key_slice: u16::MAX,
            last_mouse_slice: u16::MAX,
            kb_bank,
            mouse_bank,
            kb_gen: 1,
            mouse_gen: 1,
            scratch_l: vec![0.0; MAX_SCRATCH_FRAMES],
            scratch_r: vec![0.0; MAX_SCRATCH_FRAMES],
        }
    }

    #[inline(always)]
    fn next_u64_rng(rng_state: &mut u64) -> u64 {
        // xorshift64* (3 instructions, zero branches)
        let mut x = *rng_state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        *rng_state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    #[inline(always)]
    fn next_u64(&mut self) -> u64 {
        Self::next_u64_rng(&mut self.rng_state)
    }

    /// Returns a uniform float in [-1.0, +1.0].
    #[inline(always)]
    fn next_bipolar(&mut self) -> f32 {
        let u = (self.next_u64() >> 40) as f32 / ((1u32 << 24) as f32);
        u * 2.0 - 1.0
    }

    #[inline(always)]
    fn pick_from_pool_rng(rng_state: &mut u64, pool: &[u16], avoid: u16) -> u16 {
        let len = pool.len();
        if len == 0 {
            return u16::MAX;
        }
        if len == 1 {
            return pool[0];
        }
        let idx = (Self::next_u64_rng(rng_state) as usize) % len;
        let chosen = pool[idx];
        if chosen == avoid {
            pool[(idx + 1) % len]
        } else {
            chosen
        }
    }

    #[inline(always)]
    fn alloc_voice_slot(&mut self) -> usize {
        let mut oldest_idx = 0usize;
        let mut oldest_age = u64::MAX;
        for i in 0..MAX_VOICES {
            if !self.voices[i].active {
                return i;
            }
            if self.voices[i].age < oldest_age {
                oldest_age = self.voices[i].age;
                oldest_idx = i;
            }
        }
        oldest_idx
    }
}

pub struct ThockstarEngine {
    queue: TriggerQueue,
    // Atomic parameters (zero locks on audio thread!)
    enabled: AtomicBool,
    kb_enabled: AtomicBool,
    mouse_enabled: AtomicBool,
    key_up_enabled: AtomicBool,
    mouse_up_enabled: AtomicBool,
    kb_gain_bits: AtomicU32,
    mouse_gain_bits: AtomicU32,
    master_gain_bits: AtomicU32,
    random_mode: AtomicU32,
    pitch_humanize_bits: AtomicU32,
    gain_humanize_bits: AtomicU32,
    spatial_pan_bits: AtomicU32,
    board_acoustics_bits: AtomicU32,
    mixer_kernel: AtomicU32,
    sample_rate_bits: AtomicU64,

    // Lock-free-checked bank staging (audio thread only acquires try_lock when generation changes)
    kb_staging_gen: AtomicU64,
    mouse_staging_gen: AtomicU64,
    kb_staging: Mutex<Arc<SampleBank>>,
    mouse_staging: Mutex<Arc<SampleBank>>,

    // Telemetry atomics (only timestamped on idle when UI is actively observing!)
    telemetry_active: AtomicBool,
    total_key_triggers: AtomicU64,
    total_mouse_triggers: AtomicU64,
    render_calls: AtomicU64,
    active_render_calls: AtomicU64,
    idle_render_calls: AtomicU64,
    active_voices: AtomicU32,
    peak_voices: AtomicU32,
    last_render_ns: AtomicU64,
    sum_active_render_ns: AtomicU64,
    max_active_render_ns: AtomicU64,
    sum_idle_render_ns: AtomicU64,
    last_trigger_latency_us: AtomicU64,
    sum_trigger_latency_us: AtomicU64,
    trigger_latency_samples: AtomicU64,
    peak_level_bits: AtomicU32,

    // Exclusively owned by CoreAudio's single real-time render thread
    audio: UnsafeCell<AudioThreadState>,
}

unsafe impl Sync for ThockstarEngine {}
unsafe impl Send for ThockstarEngine {}

impl ThockstarEngine {
    pub fn new(sample_rate: f64) -> Self {
        let sr = sample_rate.max(8_000.0);
        let kb = Arc::new(SampleBank::builtin_keyboard(sr));
        let mouse = Arc::new(SampleBank::builtin_mouse(sr));
        let audio = AudioThreadState::new(Arc::clone(&kb), Arc::clone(&mouse));

        Self {
            queue: TriggerQueue::new(),
            enabled: AtomicBool::new(true),
            kb_enabled: AtomicBool::new(true),
            mouse_enabled: AtomicBool::new(true),
            key_up_enabled: AtomicBool::new(true),
            mouse_up_enabled: AtomicBool::new(true),
            kb_gain_bits: AtomicU32::new(0.85f32.to_bits()),
            mouse_gain_bits: AtomicU32::new(0.75f32.to_bits()),
            master_gain_bits: AtomicU32::new(0.90f32.to_bits()),
            random_mode: AtomicU32::new(RandomMode::Smart as u32),
            pitch_humanize_bits: AtomicU32::new(0.022f32.to_bits()), // subtle ±2.2% pitch feel
            gain_humanize_bits: AtomicU32::new(0.08f32.to_bits()),   // subtle ±8% velocity feel
            spatial_pan_bits: AtomicU32::new(0.28f32.to_bits()),     // subtle stereo width
            board_acoustics_bits: AtomicU32::new(0.70f32.to_bits()), // physical edge/center/stabilizer resonance
            mixer_kernel: AtomicU32::new(MixerKernel::Asm as u32),
            sample_rate_bits: AtomicU64::new(sr.to_bits()),

            kb_staging_gen: AtomicU64::new(1),
            mouse_staging_gen: AtomicU64::new(1),
            kb_staging: Mutex::new(kb),
            mouse_staging: Mutex::new(mouse),

            telemetry_active: AtomicBool::new(false),
            total_key_triggers: AtomicU64::new(0),
            total_mouse_triggers: AtomicU64::new(0),
            render_calls: AtomicU64::new(0),
            active_render_calls: AtomicU64::new(0),
            idle_render_calls: AtomicU64::new(0),
            active_voices: AtomicU32::new(0),
            peak_voices: AtomicU32::new(0),
            last_render_ns: AtomicU64::new(0),
            sum_active_render_ns: AtomicU64::new(0),
            max_active_render_ns: AtomicU64::new(0),
            sum_idle_render_ns: AtomicU64::new(0),
            last_trigger_latency_us: AtomicU64::new(0),
            sum_trigger_latency_us: AtomicU64::new(0),
            trigger_latency_samples: AtomicU64::new(0),
            peak_level_bits: AtomicU32::new(0),

            audio: UnsafeCell::new(audio),
        }
    }

    pub fn sample_rate(&self) -> f64 {
        f64::from_bits(self.sample_rate_bits.load(Ordering::Relaxed))
    }

    pub fn set_sample_rate(&self, sample_rate: f64) {
        self.sample_rate_bits
            .store(sample_rate.max(8_000.0).to_bits(), Ordering::Relaxed);
    }

    #[inline(always)]
    pub fn trigger_key(&self, cg_keycode: u16, is_down: bool) {
        if !self.enabled.load(Ordering::Relaxed) || !self.kb_enabled.load(Ordering::Relaxed) {
            return;
        }
        if !is_down && !self.key_up_enabled.load(Ordering::Relaxed) {
            return;
        }
        if self.queue.push(EVENT_KIND_KEY, cg_keycode, is_down) && is_down {
            self.total_key_triggers.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[inline(always)]
    pub fn trigger_mouse(&self, button: u8, is_down: bool) {
        if !self.enabled.load(Ordering::Relaxed) || !self.mouse_enabled.load(Ordering::Relaxed) {
            return;
        }
        if !is_down && !self.mouse_up_enabled.load(Ordering::Relaxed) {
            return;
        }
        if self.queue.push(EVENT_KIND_MOUSE, button as u16, is_down) && is_down {
            self.total_mouse_triggers.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn load_keyboard_pack(
        &self,
        dir: &Path,
        trim_silence: bool,
        auto_split_release: bool,
    ) -> Result<PackInfo, String> {
        let bank = Arc::new(SampleBank::load_from_dir(
            dir,
            self.sample_rate(),
            trim_silence,
            auto_split_release,
            false,
        )?);
        let info = bank_to_info(&bank);
        if let Ok(mut guard) = self.kb_staging.lock() {
            *guard = bank;
            self.kb_staging_gen.fetch_add(1, Ordering::Release);
        }
        Ok(info)
    }

    pub fn load_mouse_pack(&self, dir: &Path, trim_silence: bool) -> Result<PackInfo, String> {
        let bank = Arc::new(SampleBank::load_from_dir(
            dir,
            self.sample_rate(),
            trim_silence,
            false,
            true,
        )?);
        let info = bank_to_info(&bank);
        if let Ok(mut guard) = self.mouse_staging.lock() {
            *guard = bank;
            self.mouse_staging_gen.fetch_add(1, Ordering::Release);
        }
        Ok(info)
    }

    pub fn load_builtin_keyboard_pack(&self) -> PackInfo {
        let bank = Arc::new(SampleBank::builtin_keyboard(self.sample_rate()));
        let info = bank_to_info(&bank);
        if let Ok(mut guard) = self.kb_staging.lock() {
            *guard = bank;
            self.kb_staging_gen.fetch_add(1, Ordering::Release);
        }
        info
    }

    pub fn load_builtin_mouse_pack(&self) -> PackInfo {
        let bank = Arc::new(SampleBank::builtin_mouse(self.sample_rate()));
        let info = bank_to_info(&bank);
        if let Ok(mut guard) = self.mouse_staging.lock() {
            *guard = bank;
            self.mouse_staging_gen.fetch_add(1, Ordering::Release);
        }
        info
    }

    // Parameter setters
    pub fn set_enabled(&self, v: bool) { self.enabled.store(v, Ordering::Relaxed); }
    pub fn set_keyboard_enabled(&self, v: bool) { self.kb_enabled.store(v, Ordering::Relaxed); }
    pub fn set_mouse_enabled(&self, v: bool) { self.mouse_enabled.store(v, Ordering::Relaxed); }
    pub fn set_key_up_enabled(&self, v: bool) { self.key_up_enabled.store(v, Ordering::Relaxed); }
    pub fn set_mouse_up_enabled(&self, v: bool) { self.mouse_up_enabled.store(v, Ordering::Relaxed); }
    pub fn set_keyboard_gain(&self, v: f32) { self.kb_gain_bits.store(v.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed); }
    pub fn set_mouse_gain(&self, v: f32) { self.mouse_gain_bits.store(v.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed); }
    pub fn set_master_gain(&self, v: f32) { self.master_gain_bits.store(v.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed); }
    pub fn set_random_mode(&self, m: RandomMode) { self.random_mode.store(m as u32, Ordering::Relaxed); }
    pub fn set_pitch_humanize(&self, v: f32) { self.pitch_humanize_bits.store(v.clamp(0.0, 0.15).to_bits(), Ordering::Relaxed); }
    pub fn set_gain_humanize(&self, v: f32) { self.gain_humanize_bits.store(v.clamp(0.0, 0.35).to_bits(), Ordering::Relaxed); }
    pub fn set_spatial_pan(&self, v: f32) { self.spatial_pan_bits.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed); }
    pub fn set_board_acoustics(&self, v: f32) { self.board_acoustics_bits.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed); }
    pub fn set_mixer_kernel(&self, k: MixerKernel) { self.mixer_kernel.store(k as u32, Ordering::Relaxed); }
    pub fn set_telemetry_active(&self, active: bool) { self.telemetry_active.store(active, Ordering::Relaxed); }

    /// Real-time render into stereo interleaved CoreAudio output buffer.
    /// ULTRA-FAST IDLE PATH: When no voices are active and queue is empty, zeroes buffer
    /// via `write_bytes` and exits in ~8–12 ns (skipping clock reads when UI is closed!).
    #[inline(always)]
    pub fn render_interleaved(&self, out_interleaved: &mut [f32], frame_count: usize) -> u32 {
        let n = frame_count.min(out_interleaved.len() / 2);
        let state = unsafe { &mut *self.audio.get() };

        // Check if a new soundpack was staged (single atomic load in steady state!)
        self.sync_staged_banks(state);

        // ULTRA-FAST IDLE PATH: 0 voices & empty queue -> zero buffer and bail immediately!
        if state.active_count == 0 && self.queue.is_empty() {
            let observe = self.telemetry_active.load(Ordering::Relaxed);
            if !observe {
                unsafe {
                    std::ptr::write_bytes(out_interleaved.as_mut_ptr(), 0, n * 2);
                }
                return 0;
            }
            let t0 = monotonic_ns();
            unsafe {
                std::ptr::write_bytes(out_interleaved.as_mut_ptr(), 0, n * 2);
            }
            let elapsed = monotonic_ns().saturating_sub(t0);
            self.render_calls.fetch_add(1, Ordering::Relaxed);
            self.idle_render_calls.fetch_add(1, Ordering::Relaxed);
            self.sum_idle_render_ns.fetch_add(elapsed, Ordering::Relaxed);
            self.last_render_ns.store(elapsed, Ordering::Relaxed);
            self.active_voices.store(0, Ordering::Relaxed);
            self.peak_level_bits.store(0, Ordering::Relaxed);
            return 0;
        }

        let t0 = monotonic_ns();

        // Drain pending trigger events and spawn voices
        self.drain_events(state, t0);

        if state.active_count == 0 {
            out_interleaved[..n * 2].fill(0.0);
            self.render_calls.fetch_add(1, Ordering::Relaxed);
            self.idle_render_calls.fetch_add(1, Ordering::Relaxed);
            return 0;
        }

        // Render in chunks up to MAX_SCRATCH_FRAMES
        let mut offset = 0usize;
        let mut peak = 0.0f32;
        while offset < n {
            let chunk = (n - offset).min(MAX_SCRATCH_FRAMES);
            self.mix_voices_into_scratch(state, chunk);
            let p = soft_clip_and_interleave(
                &state.scratch_l[..chunk],
                &state.scratch_r[..chunk],
                &mut out_interleaved[offset * 2..(offset + chunk) * 2],
            );
            peak = peak.max(p);
            offset += chunk;
        }

        let elapsed = monotonic_ns().saturating_sub(t0);
        self.record_active_telemetry(state.active_count, elapsed, peak);
        state.active_count
    }

    /// Real-time render into stereo planar CoreAudio buffers.
    #[inline(always)]
    pub fn render_planar(&self, out_left: &mut [f32], out_right: &mut [f32], frame_count: usize) -> u32 {
        let t0 = monotonic_ns();
        let n = frame_count.min(out_left.len()).min(out_right.len());
        let state = unsafe { &mut *self.audio.get() };

        self.sync_staged_banks(state);

        if state.active_count == 0 && self.queue.is_empty() {
            out_left[..n].fill(0.0);
            out_right[..n].fill(0.0);
            let elapsed = monotonic_ns().saturating_sub(t0);
            self.render_calls.fetch_add(1, Ordering::Relaxed);
            self.idle_render_calls.fetch_add(1, Ordering::Relaxed);
            self.sum_idle_render_ns.fetch_add(elapsed, Ordering::Relaxed);
            self.last_render_ns.store(elapsed, Ordering::Relaxed);
            self.active_voices.store(0, Ordering::Relaxed);
            self.peak_level_bits.store(0, Ordering::Relaxed);
            return 0;
        }

        self.drain_events(state, t0);

        if state.active_count == 0 {
            out_left[..n].fill(0.0);
            out_right[..n].fill(0.0);
            self.render_calls.fetch_add(1, Ordering::Relaxed);
            self.idle_render_calls.fetch_add(1, Ordering::Relaxed);
            return 0;
        }

        out_left[..n].fill(0.0);
        out_right[..n].fill(0.0);
        self.mix_voices_into_buffers(state, &mut out_left[..n], &mut out_right[..n]);
        let peak = soft_clip_planar(&mut out_left[..n], &mut out_right[..n]);

        let elapsed = monotonic_ns().saturating_sub(t0);
        self.record_active_telemetry(state.active_count, elapsed, peak);
        state.active_count
    }

    #[inline(always)]
    fn sync_staged_banks(&self, state: &mut AudioThreadState) {
        let kb_gen = self.kb_staging_gen.load(Ordering::Acquire);
        if kb_gen != state.kb_gen {
            if let Ok(guard) = self.kb_staging.try_lock() {
                // Stop active keyboard voices before swapping bank
                for v in state.voices.iter_mut() {
                    if v.active && !v.is_mouse {
                        v.active = false;
                        state.active_count = state.active_count.saturating_sub(1);
                    }
                }
                state.kb_bank = Arc::clone(&guard);
                state.kb_gen = kb_gen;
                state.last_key_slice = u16::MAX;
            }
        }
        let m_gen = self.mouse_staging_gen.load(Ordering::Acquire);
        if m_gen != state.mouse_gen {
            if let Ok(guard) = self.mouse_staging.try_lock() {
                for v in state.voices.iter_mut() {
                    if v.active && v.is_mouse {
                        v.active = false;
                        state.active_count = state.active_count.saturating_sub(1);
                    }
                }
                state.mouse_bank = Arc::clone(&guard);
                state.mouse_gen = m_gen;
                state.last_mouse_slice = u16::MAX;
            }
        }
    }

    #[inline(always)]
    fn drain_events(&self, state: &mut AudioThreadState, now_ns: u64) {
        let master = f32::from_bits(self.master_gain_bits.load(Ordering::Relaxed));
        let kb_gain = f32::from_bits(self.kb_gain_bits.load(Ordering::Relaxed)) * master;
        let mouse_gain = f32::from_bits(self.mouse_gain_bits.load(Ordering::Relaxed)) * master;
        let rand_mode = RandomMode::from_u32(self.random_mode.load(Ordering::Relaxed));
        let pitch_amt = f32::from_bits(self.pitch_humanize_bits.load(Ordering::Relaxed));
        let gain_amt = f32::from_bits(self.gain_humanize_bits.load(Ordering::Relaxed));
        let pan_width = f32::from_bits(self.spatial_pan_bits.load(Ordering::Relaxed));
        let board_acoustics = f32::from_bits(self.board_acoustics_bits.load(Ordering::Relaxed));

        while let Some(ev) = self.queue.pop() {
            // Measure trigger-to-audio-callback latency in microseconds
            let lat_us = now_ns.saturating_sub(ev.timestamp_ns) / 1_000;
            self.last_trigger_latency_us.store(lat_us, Ordering::Relaxed);
            self.sum_trigger_latency_us.fetch_add(lat_us, Ordering::Relaxed);
            self.trigger_latency_samples.fetch_add(1, Ordering::Relaxed);

            self.spawn_voice(
                state,
                ev,
                kb_gain,
                mouse_gain,
                rand_mode,
                pitch_amt,
                gain_amt,
                pan_width,
                board_acoustics,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn spawn_voice(
        &self,
        state: &mut AudioThreadState,
        ev: TriggerEvent,
        kb_gain: f32,
        mouse_gain: f32,
        rand_mode: RandomMode,
        pitch_amt: f32,
        gain_amt: f32,
        pan_width: f32,
        board_acoustics: f32,
    ) {
        let is_mouse = ev.kind == EVENT_KIND_MOUSE;
        let (slice_idx, base_gain, pan_x, has_dedicated) = if is_mouse {
            let bank = &state.mouse_bank;
            let btn = (ev.code as usize).min(7);
            let slot = bank.mouse_slots[btn];
            let idx = if ev.is_down {
                if bank.all_down_pool.len() > 1 && rand_mode != RandomMode::Exact {
                    let chosen = AudioThreadState::pick_from_pool_rng(
                        &mut state.rng_state,
                        &bank.all_down_pool,
                        state.last_mouse_slice,
                    );
                    state.last_mouse_slice = chosen;
                    chosen
                } else if slot.down_idx != u16::MAX {
                    slot.down_idx
                } else {
                    AudioThreadState::pick_from_pool_rng(
                        &mut state.rng_state,
                        &bank.all_down_pool,
                        state.last_mouse_slice,
                    )
                }
            } else if slot.up_idx != u16::MAX {
                slot.up_idx
            } else {
                u16::MAX
            };
            (idx, mouse_gain, 0.15f32, true)
        } else {
            let bank = &state.kb_bank;
            let code = ev.code;
            let slot = if (code as usize) < 128 {
                bank.key_slots[code as usize]
            } else {
                crate::soundpack::KeySlot::EMPTY
            };
            let dedicated = slot.down_idx != u16::MAX;
            let idx = if ev.is_down {
                let chosen = match rand_mode {
                    RandomMode::All => AudioThreadState::pick_from_pool_rng(
                        &mut state.rng_state,
                        &bank.all_down_pool,
                        state.last_key_slice,
                    ),
                    RandomMode::Smart => match key_category(code) {
                        KeyCategory::Space if !bank.space_down_pool.is_empty() => {
                            AudioThreadState::pick_from_pool_rng(
                                &mut state.rng_state,
                                &bank.space_down_pool,
                                u16::MAX,
                            )
                        }
                        KeyCategory::Enter if !bank.enter_down_pool.is_empty() => {
                            AudioThreadState::pick_from_pool_rng(
                                &mut state.rng_state,
                                &bank.enter_down_pool,
                                u16::MAX,
                            )
                        }
                        KeyCategory::Backspace if !bank.backspace_down_pool.is_empty() => {
                            AudioThreadState::pick_from_pool_rng(
                                &mut state.rng_state,
                                &bank.backspace_down_pool,
                                u16::MAX,
                            )
                        }
                        KeyCategory::Modifier if !bank.modifier_down_pool.is_empty() => {
                            AudioThreadState::pick_from_pool_rng(
                                &mut state.rng_state,
                                &bank.modifier_down_pool,
                                state.last_key_slice,
                            )
                        }
                        _ => {
                            // Consistent per-key base sample from the typing pool so A always feels
                            // like A while differing consistently from S, D, F, G!
                            if !bank.alpha_down_pool.is_empty() {
                                let key_hash = (code as usize).wrapping_mul(2654435761) >> 16;
                                bank.alpha_down_pool[key_hash % bank.alpha_down_pool.len()]
                            } else {
                                AudioThreadState::pick_from_pool_rng(
                                    &mut state.rng_state,
                                    &bank.all_down_pool,
                                    state.last_key_slice,
                                )
                            }
                        }
                    },
                    RandomMode::Exact => {
                        if slot.down_idx != u16::MAX {
                            slot.down_idx
                        } else {
                            AudioThreadState::pick_from_pool_rng(
                                &mut state.rng_state,
                                &bank.alpha_down_pool,
                                state.last_key_slice,
                            )
                        }
                    }
                };
                state.last_key_slice = chosen;
                chosen
            } else if slot.up_idx != u16::MAX {
                slot.up_idx
            } else if !bank.alpha_up_pool.is_empty() {
                AudioThreadState::pick_from_pool_rng(
                    &mut state.rng_state,
                    &bank.alpha_up_pool,
                    u16::MAX,
                )
            } else {
                u16::MAX
            };
            (idx, kb_gain, key_spatial_x(code), dedicated)
        };

        if slice_idx == u16::MAX {
            return;
        }

        // Physical board acoustic signature (keycap mass, stabilizer, edge vs center plate resonance)
        let (acoustic_pitch, acoustic_gain) = if !is_mouse && board_acoustics > 0.001 {
            let (p, g) = key_acoustic_profile(ev.code, has_dedicated);
            (p * board_acoustics, g * board_acoustics)
        } else {
            (0.0, 0.0)
        };

        // Humanize gain & pitch
        let gain_jitter = 1.0 + state.next_bipolar() * gain_amt + acoustic_gain;
        let final_gain = (base_gain * gain_jitter).max(0.0);

        // Equal-power-ish linear stereo pan based on physical key column
        let pan = (pan_x * pan_width).clamp(-0.85, 0.85);
        let gain_l = final_gain * (1.0 - pan * 0.5);
        let gain_r = final_gain * (1.0 + pan * 0.5);

        let random_pitch = if pitch_amt > 0.0005 {
            state.next_bipolar() * pitch_amt
        } else {
            0.0
        };
        let rate = (1.0 + (acoustic_pitch + random_pitch) as f64).clamp(0.75, 1.28);

        let slot_i = state.alloc_voice_slot();
        let was_active = state.voices[slot_i].active;
        state.voice_seq = state.voice_seq.wrapping_add(1);
        state.voices[slot_i] = Voice {
            active: true,
            is_mouse,
            slice_idx,
            frame_pos: 0,
            phase: 0.0,
            rate,
            gain_l,
            gain_r,
            age: state.voice_seq,
        };
        if !was_active {
            state.active_count += 1;
        }
    }

    #[inline(always)]
    fn mix_voices_into_scratch(&self, state: &mut AudioThreadState, n: usize) {
        state.scratch_l[..n].fill(0.0);
        state.scratch_r[..n].fill(0.0);
        let kernel = MixerKernel::from_u32(self.mixer_kernel.load(Ordering::Relaxed));

        for v in state.voices.iter_mut() {
            if !v.active {
                continue;
            }
            let bank = if v.is_mouse {
                &state.mouse_bank
            } else {
                &state.kb_bank
            };
            let idx = v.slice_idx as usize;
            if idx >= bank.slices.len() {
                v.active = false;
                state.active_count = state.active_count.saturating_sub(1);
                continue;
            }
            let slice = &bank.slices[idx];

            if (v.rate - 1.0).abs() < 1e-4 {
                // FAST PATH: Unit-stride NEON / AArch64 ASM FMA!
                let remaining = slice.valid_frames.saturating_sub(v.frame_pos);
                let to_mix = remaining.min(n);
                if to_mix > 0 {
                    if slice.is_mono {
                        mix_add_mono_to_stereo(
                            kernel,
                            &mut state.scratch_l[..to_mix],
                            &mut state.scratch_r[..to_mix],
                            &slice.left[v.frame_pos..v.frame_pos + to_mix],
                            v.gain_l,
                            v.gain_r,
                        );
                    } else {
                        mix_add(
                            kernel,
                            &mut state.scratch_l[..to_mix],
                            &slice.left[v.frame_pos..v.frame_pos + to_mix],
                            v.gain_l,
                        );
                        mix_add(
                            kernel,
                            &mut state.scratch_r[..to_mix],
                            &slice.right[v.frame_pos..v.frame_pos + to_mix],
                            v.gain_r,
                        );
                    }
                    v.frame_pos += to_mix;
                }
                if v.frame_pos >= slice.valid_frames {
                    v.active = false;
                    state.active_count = state.active_count.saturating_sub(1);
                }
            } else {
                // Pitched path (32.32 fixed-point NEON micro-pitch humanizer)
                let (new_phase, finished) = if slice.is_mono {
                    mix_add_pitched_mono(
                        &mut state.scratch_l[..n],
                        &mut state.scratch_r[..n],
                        &slice.left[..slice.valid_frames],
                        v.phase,
                        v.rate,
                        v.gain_l,
                        v.gain_r,
                    )
                } else {
                    mix_add_pitched(
                        &mut state.scratch_l[..n],
                        &mut state.scratch_r[..n],
                        &slice.left[..slice.valid_frames],
                        &slice.right[..slice.valid_frames],
                        v.phase,
                        v.rate,
                        v.gain_l,
                        v.gain_r,
                    )
                };
                v.phase = new_phase;
                if finished {
                    v.active = false;
                    state.active_count = state.active_count.saturating_sub(1);
                }
            }
        }
    }

    #[inline(always)]
    fn mix_voices_into_buffers(
        &self,
        state: &mut AudioThreadState,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        let n = out_l.len().min(out_r.len());
        let kernel = MixerKernel::from_u32(self.mixer_kernel.load(Ordering::Relaxed));

        for v in state.voices.iter_mut() {
            if !v.active {
                continue;
            }
            let bank = if v.is_mouse {
                &state.mouse_bank
            } else {
                &state.kb_bank
            };
            let idx = v.slice_idx as usize;
            if idx >= bank.slices.len() {
                v.active = false;
                state.active_count = state.active_count.saturating_sub(1);
                continue;
            }
            let slice = &bank.slices[idx];

            if (v.rate - 1.0).abs() < 1e-4 {
                let remaining = slice.valid_frames.saturating_sub(v.frame_pos);
                let to_mix = remaining.min(n);
                if to_mix > 0 {
                    if slice.is_mono {
                        mix_add_mono_to_stereo(
                            kernel,
                            &mut out_l[..to_mix],
                            &mut out_r[..to_mix],
                            &slice.left[v.frame_pos..v.frame_pos + to_mix],
                            v.gain_l,
                            v.gain_r,
                        );
                    } else {
                        mix_add(
                            kernel,
                            &mut out_l[..to_mix],
                            &slice.left[v.frame_pos..v.frame_pos + to_mix],
                            v.gain_l,
                        );
                        mix_add(
                            kernel,
                            &mut out_r[..to_mix],
                            &slice.right[v.frame_pos..v.frame_pos + to_mix],
                            v.gain_r,
                        );
                    }
                    v.frame_pos += to_mix;
                }
                if v.frame_pos >= slice.valid_frames {
                    v.active = false;
                    state.active_count = state.active_count.saturating_sub(1);
                }
            } else {
                let (new_phase, finished) = if slice.is_mono {
                    mix_add_pitched_mono(
                        &mut out_l[..n],
                        &mut out_r[..n],
                        &slice.left[..slice.valid_frames],
                        v.phase,
                        v.rate,
                        v.gain_l,
                        v.gain_r,
                    )
                } else {
                    mix_add_pitched(
                        &mut out_l[..n],
                        &mut out_r[..n],
                        &slice.left[..slice.valid_frames],
                        &slice.right[..slice.valid_frames],
                        v.phase,
                        v.rate,
                        v.gain_l,
                        v.gain_r,
                    )
                };
                v.phase = new_phase;
                if finished {
                    v.active = false;
                    state.active_count = state.active_count.saturating_sub(1);
                }
            }
        }
    }

    #[inline(always)]
    fn record_active_telemetry(&self, active_voices: u32, elapsed_ns: u64, peak: f32) {
        self.render_calls.fetch_add(1, Ordering::Relaxed);
        self.active_render_calls.fetch_add(1, Ordering::Relaxed);
        self.active_voices.store(active_voices, Ordering::Relaxed);
        self.peak_voices.fetch_max(active_voices, Ordering::Relaxed);
        self.last_render_ns.store(elapsed_ns, Ordering::Relaxed);
        self.sum_active_render_ns
            .fetch_add(elapsed_ns, Ordering::Relaxed);
        self.max_active_render_ns
            .fetch_max(elapsed_ns, Ordering::Relaxed);
        self.peak_level_bits
            .store(peak.to_bits(), Ordering::Relaxed);
    }

    pub fn telemetry(&self) -> TelemetrySnapshot {
        let active_calls = self.active_render_calls.load(Ordering::Relaxed);
        let idle_calls = self.idle_render_calls.load(Ordering::Relaxed);
        let lat_samples = self.trigger_latency_samples.load(Ordering::Relaxed);
        TelemetrySnapshot {
            total_key_triggers: self.total_key_triggers.load(Ordering::Relaxed),
            total_mouse_triggers: self.total_mouse_triggers.load(Ordering::Relaxed),
            render_calls: self.render_calls.load(Ordering::Relaxed),
            active_render_calls: active_calls,
            idle_render_calls: idle_calls,
            active_voices: self.active_voices.load(Ordering::Relaxed),
            peak_voices: self.peak_voices.load(Ordering::Relaxed),
            last_render_ns: self.last_render_ns.load(Ordering::Relaxed),
            avg_active_render_ns: if active_calls > 0 {
                self.sum_active_render_ns.load(Ordering::Relaxed) / active_calls
            } else {
                0
            },
            max_active_render_ns: self.max_active_render_ns.load(Ordering::Relaxed),
            avg_idle_render_ns: if idle_calls > 0 {
                self.sum_idle_render_ns.load(Ordering::Relaxed) / idle_calls
            } else {
                0
            },
            last_trigger_latency_us: self.last_trigger_latency_us.load(Ordering::Relaxed),
            avg_trigger_latency_us: if lat_samples > 0 {
                self.sum_trigger_latency_us.load(Ordering::Relaxed) / lat_samples
            } else {
                0
            },
            peak_level: f32::from_bits(self.peak_level_bits.load(Ordering::Relaxed)),
        }
    }

    pub fn reset_telemetry(&self) {
        self.render_calls.store(0, Ordering::Relaxed);
        self.active_render_calls.store(0, Ordering::Relaxed);
        self.idle_render_calls.store(0, Ordering::Relaxed);
        self.peak_voices.store(0, Ordering::Relaxed);
        self.sum_active_render_ns.store(0, Ordering::Relaxed);
        self.max_active_render_ns.store(0, Ordering::Relaxed);
        self.sum_idle_render_ns.store(0, Ordering::Relaxed);
        self.sum_trigger_latency_us.store(0, Ordering::Relaxed);
        self.trigger_latency_samples.store(0, Ordering::Relaxed);
    }
}

fn bank_to_info(bank: &SampleBank) -> PackInfo {
    PackInfo {
        slice_count: bank.slices.len() as u32,
        unique_samples: bank.all_down_pool.len() as u32,
        has_release_sounds: if bank.has_release_sounds { 1 } else { 0 },
        total_frames: bank.total_frames,
        memory_bytes: bank.memory_bytes,
    }
}

/// Runs a head-to-head microbenchmark of Scalar vs AutoVec vs NEON vs Inline ASM
/// plus idle render and full end-to-end polyphonic render.
pub fn run_benchmark(frames_per_buf: u32, voice_count: u32, iterations: u32) -> BenchResult {
    use std::hint::black_box;

    let n = (frames_per_buf as usize).clamp(32, 2048);
    let voices = (voice_count as usize).clamp(1, MAX_VOICES);
    let iters = iterations.max(100) as usize;

    let sources: Vec<Vec<f32>> = (0..voices)
        .map(|v| {
            (0..n)
                .map(|i| ((i as f32 * 0.07 + v as f32).sin()) * 0.25)
                .collect()
        })
        .collect();
    let mut dst_l = vec![0.0f32; n];
    let mut dst_r = vec![0.0f32; n];

    let mut bench_kernel = |kernel: MixerKernel| -> f64 {
        // Warmup
        for _ in 0..200 {
            dst_l.fill(0.0);
            dst_r.fill(0.0);
            for s in &sources {
                mix_add(kernel, &mut dst_l, s, 0.75);
                mix_add(kernel, &mut dst_r, s, 0.72);
            }
            black_box(&dst_l);
        }
        let t0 = monotonic_ns();
        for _ in 0..iters {
            dst_l.fill(0.0);
            dst_r.fill(0.0);
            for s in &sources {
                mix_add(kernel, &mut dst_l, s, 0.75);
                mix_add(kernel, &mut dst_r, s, 0.72);
            }
            black_box(&dst_l);
            black_box(&dst_r);
        }
        let elapsed = monotonic_ns().saturating_sub(t0);
        elapsed as f64 / iters as f64
    };

    let scalar_ns = bench_kernel(MixerKernel::Scalar);
    let autovec_ns = bench_kernel(MixerKernel::AutoVec);
    let neon_ns = bench_kernel(MixerKernel::Neon);
    let asm_ns = bench_kernel(MixerKernel::Asm);

    // Idle render benchmark
    let engine = ThockstarEngine::new(48_000.0);
    engine.set_pitch_humanize(0.0);
    let mut out = vec![0.0f32; n * 2];
    for _ in 0..200 {
        black_box(engine.render_interleaved(&mut out, n));
    }
    let t0 = monotonic_ns();
    for _ in 0..iters {
        black_box(engine.render_interleaved(&mut out, n));
    }
    let idle_ns = monotonic_ns().saturating_sub(t0) as f64 / iters as f64;

    // Full end-to-end polyphonic render (with `voices` active + soft-clip + st2 interleave)
    let t0 = monotonic_ns();
    for i in 0..iters {
        if i % 8 == 0 {
            for v in 0..voices {
                engine.trigger_key((v % 26) as u16, true);
            }
        }
        black_box(engine.render_interleaved(&mut out, n));
    }
    let full_ns = monotonic_ns().saturating_sub(t0) as f64 / iters as f64;

    BenchResult {
        scalar_ns_per_buf: scalar_ns,
        autovec_ns_per_buf: autovec_ns,
        neon_ns_per_buf: neon_ns,
        asm_ns_per_buf: asm_ns,
        idle_ns_per_buf: idle_ns,
        full_render_ns_per_buf: full_ns,
        frames_per_buf: n as u32,
        voice_count: voices as u32,
    }
}
