use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};

use serde_json::Value;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::keymap::{key_category, v1_keycode_to_cg_keycode, w3c_to_cg_keycode, KeyCategory};

/// Contiguous planar sample slice, padded to a multiple of 16 floats for
/// optimal cache-line alignment and zero-tail NEON/ASM mixing.
/// If `is_mono` is true, `right` is empty (50% RAM savings + single-load stereo ASM mixing!).
#[derive(Clone)]
pub struct SampleSlice {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub valid_frames: usize,
    pub is_mono: bool,
}

impl SampleSlice {
    pub fn from_planar(mut left: Vec<f32>, mut right: Vec<f32>) -> Self {
        let valid_frames = left.len().min(right.len());
        left.truncate(valid_frames);
        right.truncate(valid_frames);
        // Apply 0.4ms fade-in (if > 32 frames) and 1.2ms fade-out to guarantee zero clicks
        let fade_in = 16.min(valid_frames / 4);
        for i in 0..fade_in {
            let w = 0.5 * (1.0 - (std::f32::consts::PI * i as f32 / fade_in as f32).cos());
            left[i] *= w;
            right[i] *= w;
        }
        let fade_out = 48.min(valid_frames / 3);
        for i in 0..fade_out {
            let idx = valid_frames - 1 - i;
            let w = 0.5 * (1.0 - (std::f32::consts::PI * i as f32 / fade_out as f32).cos());
            left[idx] *= w;
            right[idx] *= w;
        }

        // Detect effectively mono slices (saves 50% RAM and enables fused single-load ASM!)
        let mut is_mono = true;
        for i in 0..valid_frames {
            if (left[i] - right[i]).abs() > 1e-4 {
                is_mono = false;
                break;
            }
        }

        // Pad to multiple of 16 floats with zeros so SIMD/ASM can read full 16-float blocks safely
        let padded = (valid_frames + 15) & !15;
        left.resize(padded, 0.0);
        left.shrink_to_fit();
        if is_mono {
            right = Vec::new();
        } else {
            right.resize(padded, 0.0);
            right.shrink_to_fit();
        }
        Self {
            left,
            right,
            valid_frames,
            is_mono,
        }
    }

    pub fn memory_bytes(&self) -> usize {
        (self.left.capacity() + self.right.capacity()) * std::mem::size_of::<f32>()
    }
}

#[derive(Clone, Copy, Default)]
pub struct KeySlot {
    /// Index into `SampleBank::slices` for key/button press (`u16::MAX` = none)
    pub down_idx: u16,
    /// Index into `SampleBank::slices` for key/button release (`u16::MAX` = none)
    pub up_idx: u16,
}

impl KeySlot {
    pub const EMPTY: Self = Self {
        down_idx: u16::MAX,
        up_idx: u16::MAX,
    };
}

/// Immutable, cache-friendly sample bank swapped atomically onto the audio thread.
pub struct SampleBank {
    pub slices: Vec<SampleSlice>,
    /// Direct O(1) lookup by macOS CGKeyCode (0..128) for keyboard packs
    pub key_slots: [KeySlot; 128],
    /// Direct O(1) lookup by mouse button (0=Left, 1=Right, 2=Middle, 3..7=Other)
    pub mouse_slots: [KeySlot; 8],
    /// Deduplicated pools of press/release slice indices for organic randomization
    pub alpha_down_pool: Vec<u16>,
    pub alpha_up_pool: Vec<u16>,
    pub all_down_pool: Vec<u16>,
    pub all_up_pool: Vec<u16>,
    pub space_down_pool: Vec<u16>,
    pub enter_down_pool: Vec<u16>,
    pub backspace_down_pool: Vec<u16>,
    pub modifier_down_pool: Vec<u16>,
    pub has_release_sounds: bool,
    pub total_frames: u32,
    pub memory_bytes: u32,
}

impl SampleBank {
    fn compute_stats(&mut self) {
        self.total_frames = self.slices.iter().map(|s| s.valid_frames as u32).sum();
        self.memory_bytes = self.slices.iter().map(|s| s.memory_bytes() as u32).sum();
        self.has_release_sounds = !self.all_up_pool.is_empty();
    }

    /// Load any Mechvibes V2 (`config_version: "2"`) or V1 (`key_define_type`) soundpack directory.
    pub fn load_from_dir(
        dir: &Path,
        target_sample_rate: f64,
        trim_silence: bool,
        auto_split_release: bool,
        is_mouse: bool,
    ) -> Result<Self, String> {
        let config_path = dir.join("config.json");
        let file = File::open(&config_path)
            .map_err(|e| format!("Failed to open {}: {}", config_path.display(), e))?;
        let root: Value = serde_json::from_reader(file)
            .map_err(|e| format!("Failed to parse {}: {}", config_path.display(), e))?;

        let is_v2 = root.get("config_version").and_then(|v| v.as_str()) == Some("2")
            || root.get("definitions").is_some();

        let mut bank = if is_v2 {
            Self::load_v2(dir, &root, target_sample_rate, trim_silence, is_mouse)?
        } else {
            Self::load_v1(dir, &root, target_sample_rate, trim_silence, is_mouse)?
        };

        if !is_mouse {
            // Scrub bogus `up_idx` entries that merely point to another key's full `down` slice
            // (e.g. Numpad keys in community packs reusing key-down slices as timing[1]).
            bank.scrub_duplicate_down_releases();

            if auto_split_release && !bank.has_release_sounds {
                bank.auto_split_combined_slices(target_sample_rate);
            }
        }

        Ok(bank)
    }

    /// Removes bogus `up_idx` mappings where `timing[1]` just points to an existing `down` slice
    /// (common in broken Numpad definitions), or where fewer than 25% of letter keys have releases.
    fn scrub_duplicate_down_releases(&mut self) {
        // 1. Strip any `up_idx` that is identical to a slice in `all_down_pool`
        for slot in &mut self.key_slots {
            if slot.up_idx != u16::MAX && self.all_down_pool.contains(&slot.up_idx) {
                slot.up_idx = u16::MAX;
            }
        }
        self.all_up_pool.retain(|idx| !self.all_down_pool.contains(idx));
        self.alpha_up_pool.retain(|idx| !self.all_down_pool.contains(idx));

        // 2. Check if actual letter keys (A..Z) have genuine release slices
        const ALPHA_CODES: [usize; 10] = [0x00, 0x01, 0x02, 0x03, 0x0C, 0x0D, 0x0E, 0x0F, 0x1F, 0x23];
        let alpha_with_up = ALPHA_CODES
            .iter()
            .filter(|&&c| self.key_slots[c].up_idx != u16::MAX)
            .count();

        if alpha_with_up < 3 {
            // Pack does not have genuine per-letter release sounds; clear stray non-letter ups
            // so `auto_split_combined_slices` can run cleanly (and never double-trigger on keyUp!).
            for slot in &mut self.key_slots {
                slot.up_idx = u16::MAX;
            }
            self.all_up_pool.clear();
            self.alpha_up_pool.clear();
        }
        self.compute_stats();
    }

    /// Detects combined press+release recordings (common in single-slice Mechvibes packs)
    /// using a 4 ms RMS energy envelope valley detector and splits them into separate
    /// `keyDown` and `keyUp` slices with zero runtime CPU cost.
    pub fn auto_split_combined_slices(&mut self, sr: f64) {
        let orig_len = self.slices.len();
        let mut split_up_map = vec![u16::MAX; orig_len];

        for i in 0..orig_len {
            let slice = &self.slices[i];
            let l = &slice.left[..slice.valid_frames];
            let r = if slice.is_mono {
                l
            } else {
                &slice.right[..slice.valid_frames]
            };

            if let Some(split_frame) = detect_release_split_frame(l, r, sr) {
                let down_l = l[..split_frame].to_vec();
                let down_r = r[..split_frame].to_vec();
                let (mut up_l, mut up_r) = extract_and_trim(&l[split_frame..], &r[split_frame..], sr, true);

                if up_l.len() >= 32 {
                    // Ensure auto-split key-up sounds like a subtle, realistic top-out return
                    // (capped at ~38% of down peak) rather than a double-tap!
                    let down_peak = down_l
                        .iter()
                        .chain(down_r.iter())
                        .fold(0.0f32, |m, &x| m.max(x.abs()));
                    let up_peak = up_l
                        .iter()
                        .chain(up_r.iter())
                        .fold(0.0f32, |m, &x| m.max(x.abs()));
                    let max_up_peak = down_peak * 0.38;
                    if up_peak > max_up_peak && up_peak > 1e-5 {
                        let scale = max_up_peak / up_peak;
                        for s in &mut up_l {
                            *s *= scale;
                        }
                        for s in &mut up_r {
                            *s *= scale;
                        }
                    }

                    self.slices[i] = SampleSlice::from_planar(down_l, down_r);
                    let up_idx = self.slices.len() as u16;
                    self.slices.push(SampleSlice::from_planar(up_l, up_r));
                    split_up_map[i] = up_idx;
                }
            }
        }

        let mut any_split = false;
        for code in 0..128usize {
            let d = self.key_slots[code].down_idx as usize;
            if d < orig_len && split_up_map[d] != u16::MAX {
                let up_idx = split_up_map[d];
                self.key_slots[code].up_idx = up_idx;
                push_unique(&mut self.all_up_pool, up_idx);
                if code != 0x31 {
                    // Keep Spacebar's release exclusive to Spacebar
                    push_unique(&mut self.alpha_up_pool, up_idx);
                }
                any_split = true;
            }
        }

        if any_split {
            if self.alpha_up_pool.is_empty() {
                self.alpha_up_pool = self.all_up_pool.clone();
            }
            self.compute_stats();
        }
    }

    fn load_v2(
        dir: &Path,
        root: &Value,
        target_sr: f64,
        trim_silence: bool,
        is_mouse: bool,
    ) -> Result<Self, String> {
        let method = root
            .get("definition_method")
            .and_then(|v| v.as_str())
            .unwrap_or("single");
        let defs = root
            .get("definitions")
            .and_then(|v| v.as_object())
            .ok_or_else(|| "Missing 'definitions' object in V2 config.json".to_string())?;

        // Cache decoded audio files (single-file packs decode once!)
        let mut decoded_cache: HashMap<PathBuf, (Vec<f32>, Vec<f32>, f64)> = HashMap::new();
        let default_audio = root
            .get("audio_file")
            .and_then(|v| v.as_str())
            .map(|s| dir.join(s));

        if let Some(ref path) = default_audio {
            if path.exists() {
                let decoded = decode_audio_file(path, target_sr)?;
                decoded_cache.insert(path.clone(), decoded);
            }
        }

        let mut slices: Vec<SampleSlice> = Vec::new();
        // Deduplicate identical (file, start_ms_tenths, end_ms_tenths) slices to keep L1/L2 cache tiny!
        let mut slice_dedup: HashMap<(PathBuf, i64, i64), u16> = HashMap::new();

        let mut key_slots = [KeySlot::EMPTY; 128];
        let mut mouse_slots = [KeySlot::EMPTY; 8];
        let mut alpha_down_pool = Vec::new();
        let mut alpha_up_pool = Vec::new();
        let mut all_down_pool = Vec::new();
        let mut all_up_pool = Vec::new();
        let mut space_down_pool = Vec::new();
        let mut enter_down_pool = Vec::new();
        let mut backspace_down_pool = Vec::new();
        let mut modifier_down_pool = Vec::new();

        let mut get_or_add_slice = |audio_path: &PathBuf,
                                    start_ms: f64,
                                    end_ms: f64|
         -> Result<u16, String> {
            let key = (
                audio_path.clone(),
                (start_ms * 10.0).round() as i64,
                (end_ms * 10.0).round() as i64,
            );
            if let Some(&idx) = slice_dedup.get(&key) {
                return Ok(idx);
            }
            if !decoded_cache.contains_key(audio_path) {
                let decoded = decode_audio_file(audio_path, target_sr)?;
                decoded_cache.insert(audio_path.clone(), decoded);
            }
            let (ref l, ref r, sr) = decoded_cache[audio_path];
            let s_idx = ((start_ms * 0.001 * sr).round().max(0.0) as usize).min(l.len());
            let e_idx = if end_ms > start_ms {
                ((end_ms * 0.001 * sr).round().max(0.0) as usize).min(l.len())
            } else {
                l.len()
            };
            if e_idx <= s_idx + 8 {
                return Err("Empty audio slice".to_string());
            }
            let (sl, sr_vec) = extract_and_trim(&l[s_idx..e_idx], &r[s_idx..e_idx], sr, trim_silence);
            let idx = slices.len() as u16;
            slices.push(SampleSlice::from_planar(sl, sr_vec));
            slice_dedup.insert(key, idx);
            Ok(idx)
        };

        for (name, def_val) in defs {
            let mut down_idx = u16::MAX;
            let mut up_idx = u16::MAX;

            if let Some(timings) = def_val.get("timing").and_then(|v| v.as_array()) {
                let audio_path = def_val
                    .get("audio_file")
                    .and_then(|v| v.as_str())
                    .map(|s| dir.join(s))
                    .or_else(|| default_audio.clone());

                if let Some(ref p) = audio_path {
                    if let Some(t0) = timings.first().and_then(|v| v.as_array()) {
                        if t0.len() >= 2 {
                            let s = t0[0].as_f64().unwrap_or(0.0);
                            let e = t0[1].as_f64().unwrap_or(0.0);
                            if let Ok(idx) = get_or_add_slice(p, s, e) {
                                down_idx = idx;
                            }
                        }
                    }
                    if let Some(t1) = timings.get(1).and_then(|v| v.as_array()) {
                        if t1.len() >= 2 {
                            let s = t1[0].as_f64().unwrap_or(0.0);
                            let e = t1[1].as_f64().unwrap_or(0.0);
                            if let Ok(idx) = get_or_add_slice(p, s, e) {
                                up_idx = idx;
                            }
                        }
                    }
                    // Optional multi-sample `variations`: [[[down_s, down_e], [up_s, up_e]], ...]
                    if let Some(vars) = def_val.get("variations").and_then(|v| v.as_array()) {
                        for pair in vars {
                            if let Some(pair_arr) = pair.as_array() {
                                if let Some(vd) = pair_arr.first().and_then(|v| v.as_array()) {
                                    if vd.len() >= 2 {
                                        let s = vd[0].as_f64().unwrap_or(0.0);
                                        let e = vd[1].as_f64().unwrap_or(0.0);
                                        if let Ok(idx) = get_or_add_slice(p, s, e) {
                                            push_unique(&mut all_down_pool, idx);
                                        }
                                    }
                                }
                                if let Some(vu) = pair_arr.get(1).and_then(|v| v.as_array()) {
                                    if vu.len() >= 2 {
                                        let s = vu[0].as_f64().unwrap_or(0.0);
                                        let e = vu[1].as_f64().unwrap_or(0.0);
                                        if let Ok(idx) = get_or_add_slice(p, s, e) {
                                            push_unique(&mut all_up_pool, idx);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            } else if method == "multi" || def_val.get("files").is_some() || def_val.is_string() {
                // Multi-file V2 variant without explicit timing array
                if let Some(fname) = def_val.as_str() {
                    let p = dir.join(fname);
                    if let Ok(idx) = get_or_add_slice(&p, 0.0, 0.0) {
                        down_idx = idx;
                    }
                } else if let Some(fname) = def_val.get("audio_file").and_then(|v| v.as_str()) {
                    let p = dir.join(fname);
                    if let Ok(idx) = get_or_add_slice(&p, 0.0, 0.0) {
                        down_idx = idx;
                    }
                } else if let Some(files) = def_val.get("files").and_then(|v| v.as_array()) {
                    if let Some(f0) = files.first().and_then(|v| v.as_str()) {
                        let p = dir.join(f0);
                        if let Ok(idx) = get_or_add_slice(&p, 0.0, 0.0) {
                            down_idx = idx;
                        }
                    }
                    if let Some(f1) = files.get(1).and_then(|v| v.as_str()) {
                        let p = dir.join(f1);
                        if let Ok(idx) = get_or_add_slice(&p, 0.0, 0.0) {
                            up_idx = idx;
                        }
                    }
                }
            }

            if down_idx != u16::MAX && !all_down_pool.contains(&down_idx) {
                all_down_pool.push(down_idx);
            }
            if up_idx != u16::MAX && !all_up_pool.contains(&up_idx) {
                all_up_pool.push(up_idx);
            }

            if is_mouse {
                let btn = match name.as_str() {
                    "MouseLeft" | "Left" | "1" => Some(0usize),
                    "MouseRight" | "Right" | "2" => Some(1usize),
                    "MouseMiddle" | "Middle" | "3" => Some(2usize),
                    "MouseBack" | "Mouse4" | "4" => Some(3usize),
                    "MouseForward" | "Mouse5" | "5" => Some(4usize),
                    _ => None,
                };
                if let Some(b) = btn {
                    mouse_slots[b] = KeySlot { down_idx, up_idx };
                }
            } else if let Some(cg) = w3c_to_cg_keycode(name) {
                let cgu = cg as usize;
                if cgu < 128 {
                    key_slots[cgu] = KeySlot { down_idx, up_idx };
                    if down_idx != u16::MAX {
                        match key_category(cg) {
                            KeyCategory::AlphaNum => push_unique(&mut alpha_down_pool, down_idx),
                            KeyCategory::Space => push_unique(&mut space_down_pool, down_idx),
                            KeyCategory::Enter => push_unique(&mut enter_down_pool, down_idx),
                            KeyCategory::Backspace => {
                                push_unique(&mut backspace_down_pool, down_idx)
                            }
                            KeyCategory::Modifier => {
                                push_unique(&mut modifier_down_pool, down_idx)
                            }
                            KeyCategory::Navigation => {
                                push_unique(&mut alpha_down_pool, down_idx)
                            }
                        }
                    }
                    if up_idx != u16::MAX {
                        push_unique(&mut alpha_up_pool, up_idx);
                    }
                }
            }
        }

        if slices.is_empty() {
            return Err("No valid audio slices decoded from V2 soundpack".to_string());
        }

        // Ensure mouse middle/extra buttons fall back to left click if undefined
        if is_mouse {
            if mouse_slots[0].down_idx == u16::MAX && !all_down_pool.is_empty() {
                mouse_slots[0].down_idx = all_down_pool[0];
            }
            for b in 1..8 {
                if mouse_slots[b].down_idx == u16::MAX {
                    mouse_slots[b] = mouse_slots[0];
                }
            }
        }

        // Keep Spacebar sound strictly exclusive to Space (never leak into regular letter/typing pool!)
        if !space_down_pool.is_empty() {
            let filtered: Vec<u16> = alpha_down_pool
                .iter()
                .copied()
                .filter(|idx| !space_down_pool.contains(idx))
                .collect();
            if !filtered.is_empty() {
                alpha_down_pool = filtered;
            }
            let filtered_mod: Vec<u16> = modifier_down_pool
                .iter()
                .copied()
                .filter(|idx| !space_down_pool.contains(idx))
                .collect();
            if !filtered_mod.is_empty() {
                modifier_down_pool = filtered_mod;
            }
        }

        if alpha_down_pool.is_empty() {
            alpha_down_pool = all_down_pool.clone();
        }

        let mut bank = Self {
            slices,
            key_slots,
            mouse_slots,
            alpha_down_pool,
            alpha_up_pool,
            all_down_pool,
            all_up_pool,
            space_down_pool,
            enter_down_pool,
            backspace_down_pool,
            modifier_down_pool,
            has_release_sounds: false,
            total_frames: 0,
            memory_bytes: 0,
        };
        bank.compute_stats();
        Ok(bank)
    }

    fn load_v1(
        dir: &Path,
        root: &Value,
        target_sr: f64,
        trim_silence: bool,
        is_mouse: bool,
    ) -> Result<Self, String> {
        let define_type = root
            .get("key_define_type")
            .and_then(|v| v.as_str())
            .unwrap_or("single");
        let defines = root
            .get("defines")
            .and_then(|v| v.as_object())
            .ok_or_else(|| "Missing 'defines' object in V1 config.json".to_string())?;

        let mut decoded_cache: HashMap<PathBuf, (Vec<f32>, Vec<f32>, f64)> = HashMap::new();
        let default_audio = root
            .get("sound")
            .and_then(|v| v.as_str())
            .map(|s| dir.join(s));

        if let Some(ref p) = default_audio {
            if p.exists() {
                let decoded = decode_audio_file(p, target_sr)?;
                decoded_cache.insert(p.clone(), decoded);
            }
        }

        let mut slices = Vec::new();
        let mut slice_dedup: HashMap<(PathBuf, i64, i64), u16> = HashMap::new();
        let mut key_slots = [KeySlot::EMPTY; 128];
        let mut mouse_slots = [KeySlot::EMPTY; 8];
        let mut alpha_down_pool = Vec::new();
        let mut all_down_pool = Vec::new();
        let mut space_down_pool = Vec::new();
        let mut enter_down_pool = Vec::new();
        let mut backspace_down_pool = Vec::new();
        let mut modifier_down_pool = Vec::new();

        for (k_str, val) in defines {
            let down_idx = if define_type == "multi" || val.is_string() {
                if let Some(fname) = val.as_str() {
                    let p = dir.join(fname);
                    let dedup_key = (p.clone(), 0, 0);
                    if let Some(&idx) = slice_dedup.get(&dedup_key) {
                        idx
                    } else if let Ok((l, r, sr)) = decode_audio_file(&p, target_sr) {
                        let (sl, sr_v) = extract_and_trim(&l, &r, sr, trim_silence);
                        let idx = slices.len() as u16;
                        slices.push(SampleSlice::from_planar(sl, sr_v));
                        slice_dedup.insert(dedup_key, idx);
                        idx
                    } else {
                        u16::MAX
                    }
                } else {
                    u16::MAX
                }
            } else if let Some(arr) = val.as_array() {
                // V1 single-file format: [start_ms, duration_ms]
                if arr.len() >= 2 {
                    if let Some(ref p) = default_audio {
                        if let Some((ref l, ref r, sr)) = decoded_cache.get(p) {
                            let start_ms = arr[0].as_f64().unwrap_or(0.0);
                            let dur_ms = arr[1].as_f64().unwrap_or(0.0);
                            let end_ms = start_ms + dur_ms;
                            let dedup_key = (
                                p.clone(),
                                (start_ms * 10.0).round() as i64,
                                (end_ms * 10.0).round() as i64,
                            );
                            if let Some(&idx) = slice_dedup.get(&dedup_key) {
                                idx
                            } else {
                                let s_idx =
                                    ((start_ms * 0.001 * sr).round().max(0.0) as usize).min(l.len());
                                let e_idx =
                                    ((end_ms * 0.001 * sr).round().max(0.0) as usize).min(l.len());
                                if e_idx > s_idx + 8 {
                                    let (sl, sr_v) = extract_and_trim(
                                        &l[s_idx..e_idx],
                                        &r[s_idx..e_idx],
                                        *sr,
                                        trim_silence,
                                    );
                                    let idx = slices.len() as u16;
                                    slices.push(SampleSlice::from_planar(sl, sr_v));
                                    slice_dedup.insert(dedup_key, idx);
                                    idx
                                } else {
                                    u16::MAX
                                }
                            }
                        } else {
                            u16::MAX
                        }
                    } else {
                        u16::MAX
                    }
                } else {
                    u16::MAX
                }
            } else {
                u16::MAX
            };

            if down_idx == u16::MAX {
                continue;
            }
            push_unique(&mut all_down_pool, down_idx);

            if is_mouse {
                if let Ok(b) = k_str.parse::<usize>() {
                    if b > 0 && b <= 8 {
                        mouse_slots[b - 1].down_idx = down_idx;
                    }
                }
            } else if let Ok(v1_code) = k_str.parse::<u32>() {
                if let Some(cg) = v1_keycode_to_cg_keycode(v1_code) {
                    key_slots[cg as usize].down_idx = down_idx;
                    match key_category(cg) {
                        KeyCategory::AlphaNum | KeyCategory::Navigation => {
                            push_unique(&mut alpha_down_pool, down_idx)
                        }
                        KeyCategory::Space => push_unique(&mut space_down_pool, down_idx),
                        KeyCategory::Enter => push_unique(&mut enter_down_pool, down_idx),
                        KeyCategory::Backspace => push_unique(&mut backspace_down_pool, down_idx),
                        KeyCategory::Modifier => push_unique(&mut modifier_down_pool, down_idx),
                    }
                }
            }
        }

        if slices.is_empty() {
            return Err("No valid audio slices decoded from V1 soundpack".to_string());
        }
        // Keep Spacebar sound strictly exclusive to Space (never leak into regular letter/typing pool!)
        if !space_down_pool.is_empty() {
            let filtered: Vec<u16> = alpha_down_pool
                .iter()
                .copied()
                .filter(|idx| !space_down_pool.contains(idx))
                .collect();
            if !filtered.is_empty() {
                alpha_down_pool = filtered;
            }
            let filtered_mod: Vec<u16> = modifier_down_pool
                .iter()
                .copied()
                .filter(|idx| !space_down_pool.contains(idx))
                .collect();
            if !filtered_mod.is_empty() {
                modifier_down_pool = filtered_mod;
            }
        }

        if alpha_down_pool.is_empty() {
            alpha_down_pool = all_down_pool.clone();
        }
        if is_mouse && mouse_slots[0].down_idx == u16::MAX {
            mouse_slots[0].down_idx = all_down_pool[0];
        }

        let mut bank = Self {
            slices,
            key_slots,
            mouse_slots,
            alpha_down_pool,
            alpha_up_pool: Vec::new(),
            all_down_pool,
            all_up_pool: Vec::new(),
            space_down_pool,
            enter_down_pool,
            backspace_down_pool,
            modifier_down_pool,
            has_release_sounds: false,
            total_frames: 0,
            memory_bytes: 0,
        };
        bank.compute_stats();
        Ok(bank)
    }

    /// Synthesizes a high-fidelity, multi-sampled "Thockstar Studio Tactile" keyboard bank
    /// (8 organic key-down variations, 4 soft key-up variations, plus deeper resonant Space/Enter/Backspace).
    pub fn builtin_keyboard(sample_rate: f64) -> Self {
        let mut slices = Vec::new();
        let mut alpha_down_pool = Vec::new();
        let mut alpha_up_pool = Vec::new();
        let mut all_down_pool = Vec::new();
        let mut all_up_pool = Vec::new();

        // 8 organic alphanumeric "thock" variations (subtle body resonance & transient differences)
        for v in 0..8usize {
            let body_hz = 165.0 + (v as f64) * 9.5;
            let click_hz = 2150.0 + ((v * 3) % 7) as f64 * 140.0;
            let slice = synth_key_thock(sample_rate, body_hz, click_hz, 0.068, 0.92, (v as u64) + 11);
            let idx = slices.len() as u16;
            slices.push(slice);
            alpha_down_pool.push(idx);
            all_down_pool.push(idx);
        }

        // 4 subtle key-up (return top-out) variations
        for v in 0..4usize {
            let body_hz = 320.0 + (v as f64) * 22.0;
            let click_hz = 3100.0 + (v as f64) * 180.0;
            let slice = synth_key_thock(sample_rate, body_hz, click_hz, 0.036, 0.34, (v as u64) + 77);
            let idx = slices.len() as u16;
            slices.push(slice);
            alpha_up_pool.push(idx);
            all_up_pool.push(idx);
        }

        // Deep stabilized Spacebar
        let space_idx = slices.len() as u16;
        slices.push(synth_key_thock(sample_rate, 118.0, 1550.0, 0.095, 1.0, 201));
        all_down_pool.push(space_idx);

        // Resonant Enter
        let enter_idx = slices.len() as u16;
        slices.push(synth_key_thock(sample_rate, 138.0, 1820.0, 0.085, 0.96, 202));
        all_down_pool.push(enter_idx);

        // Crisp Backspace
        let bs_idx = slices.len() as u16;
        slices.push(synth_key_thock(sample_rate, 148.0, 1960.0, 0.078, 0.94, 203));
        all_down_pool.push(bs_idx);

        // Modifier
        let mod_idx = slices.len() as u16;
        slices.push(synth_key_thock(sample_rate, 152.0, 1900.0, 0.072, 0.88, 204));
        all_down_pool.push(mod_idx);

        let mut key_slots = [KeySlot::EMPTY; 128];
        for code in 0..128usize {
            let down_idx = match key_category(code as u16) {
                KeyCategory::Space => space_idx,
                KeyCategory::Enter => enter_idx,
                KeyCategory::Backspace => bs_idx,
                KeyCategory::Modifier => mod_idx,
                _ => alpha_down_pool[code % alpha_down_pool.len()],
            };
            key_slots[code] = KeySlot {
                down_idx,
                up_idx: alpha_up_pool[code % alpha_up_pool.len()],
            };
        }

        let mut bank = Self {
            slices,
            key_slots,
            mouse_slots: [KeySlot::EMPTY; 8],
            alpha_down_pool,
            alpha_up_pool,
            all_down_pool,
            all_up_pool,
            space_down_pool: vec![space_idx],
            enter_down_pool: vec![enter_idx],
            backspace_down_pool: vec![bs_idx],
            modifier_down_pool: vec![mod_idx],
            has_release_sounds: true,
            total_frames: 0,
            memory_bytes: 0,
        };
        bank.compute_stats();
        bank
    }

    /// Synthesizes a crisp, tactile studio microswitch mouse bank (press + release, 4 variations).
    pub fn builtin_mouse(sample_rate: f64) -> Self {
        let mut slices = Vec::new();
        let mut all_down_pool = Vec::new();
        let mut all_up_pool = Vec::new();

        for v in 0..4usize {
            let press = synth_mouse_click(sample_rate, 2600.0 + v as f64 * 110.0, 0.024, 0.85, 300 + v as u64);
            let p_idx = slices.len() as u16;
            slices.push(press);
            all_down_pool.push(p_idx);

            let rel = synth_mouse_click(sample_rate, 3400.0 + v as f64 * 130.0, 0.018, 0.42, 400 + v as u64);
            let r_idx = slices.len() as u16;
            slices.push(rel);
            all_up_pool.push(r_idx);
        }

        let mut mouse_slots = [KeySlot::EMPTY; 8];
        for b in 0..8 {
            mouse_slots[b] = KeySlot {
                down_idx: all_down_pool[b % all_down_pool.len()],
                up_idx: all_up_pool[b % all_up_pool.len()],
            };
        }

        let mut bank = Self {
            slices,
            key_slots: [KeySlot::EMPTY; 128],
            mouse_slots,
            alpha_down_pool: all_down_pool.clone(),
            alpha_up_pool: all_up_pool.clone(),
            all_down_pool,
            all_up_pool,
            space_down_pool: Vec::new(),
            enter_down_pool: Vec::new(),
            backspace_down_pool: Vec::new(),
            modifier_down_pool: Vec::new(),
            has_release_sounds: true,
            total_frames: 0,
            memory_bytes: 0,
        };
        bank.compute_stats();
        bank
    }
}

fn push_unique(vec: &mut Vec<u16>, val: u16) {
    if !vec.contains(&val) {
        vec.push(val);
    }
}

/// Decodes any audio file (.wav, .ogg, .mp3, .flac, .m4a) via Symphonia into stereo planar f32
/// resampled to `target_sr`.
fn decode_audio_file(path: &Path, target_sr: f64) -> Result<(Vec<f32>, Vec<f32>, f64), String> {
    let file = File::open(path).map_err(|e| format!("Cannot open {}: {}", path.display(), e))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("Unsupported audio format {}: {}", path.display(), e))?;

    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| format!("No audio track in {}", path.display()))?;
    let track_id = track.id;
    let src_sr = track.codec_params.sample_rate.unwrap_or(48_000) as f64;
    let channels = track.codec_params.channels.map(|c| c.count()).unwrap_or(2);

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("Decoder init failed for {}: {}", path.display(), e))?;

    let mut left: Vec<f32> = Vec::new();
    let mut right: Vec<f32> = Vec::new();
    let mut sample_buf: Option<SampleBuffer<f32>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(_)) => break,
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(_) => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(audio_buf) => {
                let spec = *audio_buf.spec();
                let ch = spec.channels.count().max(1);
                let frames = audio_buf.frames();
                let buf = sample_buf.get_or_insert_with(|| {
                    SampleBuffer::<f32>::new(audio_buf.capacity() as u64, spec)
                });
                if buf.capacity() < frames * ch {
                    *buf = SampleBuffer::<f32>::new(audio_buf.capacity() as u64, spec);
                }
                buf.copy_interleaved_ref(audio_buf);
                let samples = buf.samples();

                left.reserve(frames);
                right.reserve(frames);
                if ch == 1 {
                    for &s in samples.iter().take(frames) {
                        left.push(s);
                        right.push(s);
                    }
                } else {
                    for f in 0..frames {
                        left.push(samples[f * ch]);
                        right.push(samples[f * ch + 1]);
                    }
                }
            }
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }

    let _ = channels;
    if left.is_empty() {
        return Err(format!("Decoded 0 samples from {}", path.display()));
    }

    if (src_sr - target_sr).abs() > 1.0 {
        let (rl, rr) = resample_linear(&left, &right, src_sr, target_sr);
        Ok((rl, rr, target_sr))
    } else {
        Ok((left, right, src_sr))
    }
}

fn resample_linear(l: &[f32], r: &[f32], src_sr: f64, dst_sr: f64) -> (Vec<f32>, Vec<f32>) {
    let ratio = src_sr / dst_sr;
    let out_len = ((l.len() as f64) / ratio).round() as usize;
    let mut ol = Vec::with_capacity(out_len);
    let mut or = Vec::with_capacity(out_len);
    let max_idx = l.len().saturating_sub(1);

    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = (pos as usize).min(max_idx);
        let next = (idx + 1).min(max_idx);
        let frac = (pos - idx as f64) as f32;
        ol.push(l[idx] + (l[next] - l[idx]) * frac);
        or.push(r[idx] + (r[next] - r[idx]) * frac);
    }
    (ol, or)
}

/// Trims leading AND trailing dead silence so slices trigger with ZERO wasted onset latency
/// and consume minimum RAM & active voice time!
fn extract_and_trim(l: &[f32], r: &[f32], sr: f64, trim_silence: bool) -> (Vec<f32>, Vec<f32>) {
    if !trim_silence || l.len() < 64 {
        return (l.to_vec(), r.to_vec());
    }
    let onset_thresh = 0.004f32; // ~ -48 dB
    let mut onset = 0usize;
    for i in 0..l.len() {
        if l[i].abs() > onset_thresh || r[i].abs() > onset_thresh {
            onset = i;
            break;
        }
    }
    // Keep 0.5ms pre-roll before transient so attack is never clipped
    let pre_roll = (sr * 0.0005) as usize;
    let start = onset.saturating_sub(pre_roll);

    // Trim trailing dead silence (< -54 dB), keeping 3ms natural decay tail
    let tail_thresh = 0.002f32;
    let mut end_idx = l.len();
    for i in (start..l.len()).rev() {
        if l[i].abs() > tail_thresh || r[i].abs() > tail_thresh {
            end_idx = (i + 1 + (sr * 0.003) as usize).min(l.len());
            break;
        }
    }
    if end_idx <= start + 32 {
        end_idx = l.len();
    }
    (l[start..end_idx].to_vec(), r[start..end_idx].to_vec())
}

/// Scans a single keystroke slice's 4 ms RMS energy envelope for a distinct quiet valley
/// followed by a second (key-up) transient peak. Returns the frame index of the valley if found.
pub fn detect_release_split_frame(l: &[f32], r: &[f32], sr: f64) -> Option<usize> {
    let n = l.len().min(r.len());
    // Must be at least 75 ms long to contain both press and release
    if n < (sr * 0.075) as usize {
        return None;
    }

    let win = ((sr * 0.004) as usize).max(16); // 4 ms RMS buckets
    let num_bins = n / win;
    if num_bins < 18 {
        return None;
    }

    let mut env = Vec::with_capacity(num_bins);
    for b in 0..num_bins {
        let start = b * win;
        let mut sum_sq = 0.0f32;
        for i in start..start + win {
            let m = 0.5 * (l[i] + r[i]);
            sum_sq += m * m;
        }
        env.push((sum_sq / win as f32).sqrt());
    }

    // 1. Find primary press transient peak in first 36 ms
    let peak1_end = ((0.036 * sr) as usize / win).clamp(3, num_bins - 1);
    let mut peak1_bin = 0usize;
    let mut peak1_val = 0.0f32;
    for (b, &v) in env.iter().enumerate().take(peak1_end) {
        if v > peak1_val {
            peak1_val = v;
            peak1_bin = b;
        }
    }
    if peak1_val < 0.01 {
        return None;
    }

    // 2. Search for secondary (release) peak at least 36 ms after press peak
    let search_start = peak1_bin + ((0.036 * sr) as usize / win).max(8);
    let search_end = num_bins.saturating_sub(2);
    if search_start >= search_end {
        return None;
    }

    let mut peak2_bin = search_start;
    let mut peak2_val = 0.0f32;
    for b in search_start..search_end {
        if env[b] > peak2_val {
            peak2_val = env[b];
            peak2_bin = b;
        }
    }

    // Require a real second transient (at least 8% of press peak amplitude)
    if peak2_val < peak1_val * 0.08 {
        return None;
    }

    // 3. Find the quietest valley between press decay (+20 ms) and peak2
    let valley_start = peak1_bin + ((0.020 * sr) as usize / win).max(4);
    if valley_start >= peak2_bin {
        return None;
    }
    let mut valley_bin = valley_start;
    let mut valley_val = f32::MAX;
    for b in valley_start..peak2_bin {
        if env[b] < valley_val {
            valley_val = env[b];
            valley_bin = b;
        }
    }

    // Require a clear energy dip (valley <= 45% of peak2) so we never split sustained resonance
    if valley_val > peak2_val * 0.45 {
        return None;
    }

    let split_frame = valley_bin * win + win / 2;
    if split_frame < (sr * 0.025) as usize || split_frame + (sr * 0.015) as usize >= n {
        return None;
    }
    Some(split_frame)
}

/// Synthesizes an organic mechanical keyswitch thock (low-end housing resonance + mid stem bottom-out + filtered click transient).
fn synth_key_thock(
    sr: f64,
    body_hz: f64,
    click_hz: f64,
    duration_s: f64,
    gain: f32,
    mut seed: u64,
) -> SampleSlice {
    let n = (sr * duration_s) as usize;
    let mut left = Vec::with_capacity(n);
    let mut right = Vec::with_capacity(n);

    let mut next_noise = || -> f32 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let u = (seed >> 40) as f32 / ((1u32 << 24) as f32);
        u * 2.0 - 1.0
    };

    let mut lp_state = 0.0f32;
    for i in 0..n {
        let t = i as f64 / sr;
        // Fast pitch-drop housing thock (exponential pitch envelope)
        let f_body = body_hz * (1.0 + 0.55 * (-t * 140.0).exp());
        let env_body = (-t * 58.0).exp() * (1.0 - (-t * 1800.0).exp());
        let body = (2.0 * std::f64::consts::PI * f_body * t).sin() * env_body * 0.62;

        // Crisp PBT keycap tap
        let env_tap = (-t * 210.0).exp();
        let tap = (2.0 * std::f64::consts::PI * click_hz * t).sin() * env_tap * 0.22;

        // Short tactile noise burst (low-passed)
        let raw_n = next_noise();
        lp_state += 0.35 * (raw_n - lp_state);
        let noise_env = (-t * 290.0).exp() as f32;
        let noise = lp_state * noise_env * 0.35;

        let s = ((body + tap) as f32 + noise) * gain;
        // Subtle stereo micro-width
        left.push(s);
        right.push(s * 0.985 + noise * 0.05 * gain);
    }

    SampleSlice::from_planar(left, right)
}

/// Synthesizes a crisp microswitch mouse click.
fn synth_mouse_click(
    sr: f64,
    click_hz: f64,
    duration_s: f64,
    gain: f32,
    mut seed: u64,
) -> SampleSlice {
    let n = (sr * duration_s) as usize;
    let mut left = Vec::with_capacity(n);
    let mut right = Vec::with_capacity(n);

    let mut next_noise = || -> f32 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        ((seed >> 40) as f32 / ((1u32 << 24) as f32)) * 2.0 - 1.0
    };

    for i in 0..n {
        let t = i as f64 / sr;
        let env1 = (-t * 420.0).exp();
        let env2 = (-t * 150.0).exp();
        let snap = (2.0 * std::f64::consts::PI * click_hz * t).sin() * env1 * 0.55;
        let shell = (2.0 * std::f64::consts::PI * 520.0 * t).sin() * env2 * 0.30;
        let impulse = next_noise() * (-t * 680.0).exp() as f32 * 0.45;
        let s = ((snap + shell) as f32 + impulse) * gain;
        left.push(s);
        right.push(s);
    }

    SampleSlice::from_planar(left, right)
}
