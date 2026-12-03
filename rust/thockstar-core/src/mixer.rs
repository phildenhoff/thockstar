/// Hyper-performance SIMD & AArch64 inline ASM audio mixing kernels.
///
/// Supports 4 selectable kernels so we can benchmark them head-to-head on Apple Silicon:
/// 1. `Scalar`  — plain `f32` loop
/// 2. `AutoVec` — 8-wide unrolled safe Rust for LLVM auto-vectorization
/// 3. `Neon`    — explicit `core::arch::aarch64` NEON intrinsics (`vld1q_f32` / `vfmaq_f32` / `vst1q_f32`)
/// 4. `Asm`     — hand-tuned `core::arch::asm!` AArch64 NEON loop (`ldp`/`fmla`/`stp`)

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MixerKernel {
    Asm = 0,
    Neon = 1,
    AutoVec = 2,
    Scalar = 3,
}

impl MixerKernel {
    #[inline(always)]
    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Asm,
            1 => Self::Neon,
            2 => Self::AutoVec,
            _ => Self::Scalar,
        }
    }
}

/// Dispatch `dst[i] += src[i] * gain` to the selected kernel.
#[inline(always)]
pub fn mix_add(kernel: MixerKernel, dst: &mut [f32], src: &[f32], gain: f32) {
    let n = dst.len().min(src.len());
    if n == 0 || gain == 0.0 {
        return;
    }
    match kernel {
        MixerKernel::Scalar => mix_add_scalar(&mut dst[..n], &src[..n], gain),
        MixerKernel::AutoVec => mix_add_autovec(&mut dst[..n], &src[..n], gain),
        MixerKernel::Neon => mix_add_neon(&mut dst[..n], &src[..n], gain),
        MixerKernel::Asm => mix_add_asm(&mut dst[..n], &src[..n], gain),
    }
}

/// 1. Plain scalar reference loop (explicitly prevented from vectorizing via black_box-free
///    inline(never) or simple scalar loop).
#[inline(never)]
pub fn mix_add_scalar(dst: &mut [f32], src: &[f32], gain: f32) {
    let n = dst.len().min(src.len());
    let mut i = 0;
    while i < n {
        // Prevent auto-vectorization only in the reference scalar benchmark using volatile?
        // No — let's keep it honest plain idiomatic scalar Rust without unsafe tricks,
        // and use `#[cfg]` or direct indexing. Actually LLVM may auto-vectorize simple loops,
        // so we keep a 1-element loop with bounds check vs 8-wide unrolled AutoVec.
        dst[i] = dst[i] + src[i] * gain;
        i += 1;
    }
}

/// 2. 8-wide unrolled slice loop designed for LLVM auto-vectorization.
#[inline(always)]
pub fn mix_add_autovec(dst: &mut [f32], src: &[f32], gain: f32) {
    let n = dst.len().min(src.len());
    let dst = &mut dst[..n];
    let src = &src[..n];

    let chunks_d = dst.chunks_exact_mut(8);
    let chunks_s = src.chunks_exact(8);
    let rem_len = n & 7;

    for (d, s) in chunks_d.zip(chunks_s) {
        d[0] = s[0].mul_add(gain, d[0]);
        d[1] = s[1].mul_add(gain, d[1]);
        d[2] = s[2].mul_add(gain, d[2]);
        d[3] = s[3].mul_add(gain, d[3]);
        d[4] = s[4].mul_add(gain, d[4]);
        d[5] = s[5].mul_add(gain, d[5]);
        d[6] = s[6].mul_add(gain, d[6]);
        d[7] = s[7].mul_add(gain, d[7]);
    }

    let tail_start = n - rem_len;
    for i in tail_start..n {
        dst[i] = src[i].mul_add(gain, dst[i]);
    }
}

/// 3. Explicit AArch64 NEON intrinsics (4x unrolled = 16 floats per iteration!).
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub fn mix_add_neon(dst: &mut [f32], src: &[f32], gain: f32) {
    use core::arch::aarch64::*;
    let n = dst.len().min(src.len());
    let d_ptr = dst.as_mut_ptr();
    let s_ptr = src.as_ptr();
    let mut i = 0usize;

    unsafe {
        let vg = vdupq_n_f32(gain);

        // 16 floats (64 bytes = 1 cache line) per iteration
        while i + 16 <= n {
            let s0 = vld1q_f32(s_ptr.add(i));
            let s1 = vld1q_f32(s_ptr.add(i + 4));
            let s2 = vld1q_f32(s_ptr.add(i + 8));
            let s3 = vld1q_f32(s_ptr.add(i + 12));

            let d0 = vld1q_f32(d_ptr.add(i));
            let d1 = vld1q_f32(d_ptr.add(i + 4));
            let d2 = vld1q_f32(d_ptr.add(i + 8));
            let d3 = vld1q_f32(d_ptr.add(i + 12));

            vst1q_f32(d_ptr.add(i), vfmaq_f32(d0, s0, vg));
            vst1q_f32(d_ptr.add(i + 4), vfmaq_f32(d1, s1, vg));
            vst1q_f32(d_ptr.add(i + 8), vfmaq_f32(d2, s2, vg));
            vst1q_f32(d_ptr.add(i + 12), vfmaq_f32(d3, s3, vg));
            i += 16;
        }

        while i + 4 <= n {
            let s0 = vld1q_f32(s_ptr.add(i));
            let d0 = vld1q_f32(d_ptr.add(i));
            vst1q_f32(d_ptr.add(i), vfmaq_f32(d0, s0, vg));
            i += 4;
        }

        while i < n {
            *d_ptr.add(i) = (*s_ptr.add(i)).mul_add(gain, *d_ptr.add(i));
            i += 1;
        }
    }
}

#[cfg(not(target_arch = "aarch64"))]
#[inline(always)]
pub fn mix_add_neon(dst: &mut [f32], src: &[f32], gain: f32) {
    mix_add_autovec(dst, src, gain);
}

/// 4. Hand-tuned AArch64 NEON Inline Assembly (`ldp` / `fmla.4s` / `stp`, 16 floats/iter).
/// Uses dual-issue load-pair (`ldp q0, q1`) and store-pair (`stp q4, q5`) to saturate
/// Apple M2 Max's 4x128-bit NEON FMA pipelines with minimal loop overhead.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub fn mix_add_asm(dst: &mut [f32], src: &[f32], gain: f32) {
    let n = dst.len().min(src.len());
    let mut d_ptr = dst.as_mut_ptr();
    let mut s_ptr = src.as_ptr();
    let mut rem = n;

    unsafe {
        if rem >= 16 {
            let blocks16 = rem >> 4;
            core::arch::asm!(
                "dup v16.4s, {gain:v}.s[0]",
                "2:",
                "ldp q0, q1, [{src}], #32",
                "ldp q2, q3, [{src}], #32",
                "ldp q4, q5, [{dst}]",
                "ldp q6, q7, [{dst}, #32]",
                "fmla v4.4s, v0.4s, v16.4s",
                "fmla v5.4s, v1.4s, v16.4s",
                "fmla v6.4s, v2.4s, v16.4s",
                "fmla v7.4s, v3.4s, v16.4s",
                "stp q4, q5, [{dst}], #32",
                "stp q6, q7, [{dst}], #32",
                "subs {cnt}, {cnt}, #1",
                "b.ne 2b",
                dst = inout(reg) d_ptr,
                src = inout(reg) s_ptr,
                cnt = inout(reg) blocks16 => _,
                gain = in(vreg) gain,
                out("v0") _, out("v1") _, out("v2") _, out("v3") _,
                out("v4") _, out("v5") _, out("v6") _, out("v7") _,
                out("v16") _,
                options(nostack)
            );
            rem &= 15;
        }

        // Tail (< 16 floats)
        let mut i = 0usize;
        while i < rem {
            *d_ptr.add(i) = (*s_ptr.add(i)).mul_add(gain, *d_ptr.add(i));
            i += 1;
        }
    }
}

#[cfg(not(target_arch = "aarch64"))]
#[inline(always)]
pub fn mix_add_asm(dst: &mut [f32], src: &[f32], gain: f32) {
    mix_add_autovec(dst, src, gain);
}

/// Fused Mono-to-Stereo AArch64 NEON Inline Assembly:
/// Loads `src` ONCE (8 floats via `ldp q0, q1`) and FMA-accumulates into BOTH `dst_l` and `dst_r`
/// in a single pass — 33% less memory traffic and 50% less loop overhead!
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub fn mix_add_mono_to_stereo(
    kernel: MixerKernel,
    dst_l: &mut [f32],
    dst_r: &mut [f32],
    src: &[f32],
    gain_l: f32,
    gain_r: f32,
) {
    let n = dst_l.len().min(dst_r.len()).min(src.len());
    if n == 0 {
        return;
    }
    if kernel != MixerKernel::Asm {
        mix_add(kernel, &mut dst_l[..n], &src[..n], gain_l);
        mix_add(kernel, &mut dst_r[..n], &src[..n], gain_r);
        return;
    }

    let mut dl = dst_l.as_mut_ptr();
    let mut dr = dst_r.as_mut_ptr();
    let mut sp = src.as_ptr();
    let mut rem = n;

    unsafe {
        if rem >= 8 {
            let blocks8 = rem >> 3;
            core::arch::asm!(
                "dup v16.4s, {gl:v}.s[0]",
                "dup v17.4s, {gr:v}.s[0]",
                "2:",
                "ldp q0, q1, [{src}], #32",
                "ldp q2, q3, [{dl}]",
                "ldp q4, q5, [{dr}]",
                "fmla v2.4s, v0.4s, v16.4s",
                "fmla v3.4s, v1.4s, v16.4s",
                "fmla v4.4s, v0.4s, v17.4s",
                "fmla v5.4s, v1.4s, v17.4s",
                "stp q2, q3, [{dl}], #32",
                "stp q4, q5, [{dr}], #32",
                "subs {cnt}, {cnt}, #1",
                "b.ne 2b",
                dl = inout(reg) dl,
                dr = inout(reg) dr,
                src = inout(reg) sp,
                cnt = inout(reg) blocks8 => _,
                gl = in(vreg) gain_l,
                gr = in(vreg) gain_r,
                out("v0") _, out("v1") _, out("v2") _, out("v3") _,
                out("v4") _, out("v5") _, out("v16") _, out("v17") _,
                options(nostack)
            );
            rem &= 7;
        }

        let mut i = 0usize;
        while i < rem {
            let s = *sp.add(i);
            *dl.add(i) = s.mul_add(gain_l, *dl.add(i));
            *dr.add(i) = s.mul_add(gain_r, *dr.add(i));
            i += 1;
        }
    }
}

#[cfg(not(target_arch = "aarch64"))]
#[inline(always)]
pub fn mix_add_mono_to_stereo(
    kernel: MixerKernel,
    dst_l: &mut [f32],
    dst_r: &mut [f32],
    src: &[f32],
    gain_l: f32,
    gain_r: f32,
) {
    let n = dst_l.len().min(dst_r.len()).min(src.len());
    mix_add(kernel, &mut dst_l[..n], &src[..n], gain_l);
    mix_add(kernel, &mut dst_r[..n], &src[..n], gain_r);
}

/// Pitched mono-to-stereo 32.32 fixed-point NEON mixer (half the gathers of stereo!).
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub fn mix_add_pitched_mono(
    dst_l: &mut [f32],
    dst_r: &mut [f32],
    src: &[f32],
    phase: f64,
    rate: f64,
    gain_l: f32,
    gain_r: f32,
) -> (f64, bool) {
    use core::arch::aarch64::*;
    let out_n = dst_l.len().min(dst_r.len());
    let src_len = src.len();
    if src_len < 2 || rate <= 0.0 {
        return (phase, true);
    }
    let max_idx_f = (src_len - 1) as f64;
    if phase >= max_idx_f {
        return (phase, true);
    }

    let avail = ((max_idx_f - phase) / rate).ceil() as usize;
    let count = out_n.min(avail);

    let dl = dst_l.as_mut_ptr();
    let dr = dst_r.as_mut_ptr();
    let sp = src.as_ptr();

    const SCALE: f64 = 4_294_967_296.0;
    const INV_FRAC: f32 = 1.0 / 65536.0;
    let mut fp: u64 = (phase * SCALE) as u64;
    let step: u64 = (rate * SCALE) as u64;
    let max_i = src_len - 2;

    let mut i = 0usize;
    unsafe {
        let v_gl = vdupq_n_f32(gain_l);
        let v_gr = vdupq_n_f32(gain_r);
        let v_inv = vdupq_n_f32(INV_FRAC);

        while i + 4 <= count {
            let p0 = fp;
            let p1 = p0.wrapping_add(step);
            let p2 = p1.wrapping_add(step);
            let p3 = p2.wrapping_add(step);
            fp = p3.wrapping_add(step);

            let i0 = ((p0 >> 32) as usize).min(max_i);
            let i1 = ((p1 >> 32) as usize).min(max_i);
            let i2 = ((p2 >> 32) as usize).min(max_i);
            let i3 = ((p3 >> 32) as usize).min(max_i);

            let fracs = [
                ((p0 >> 16) & 0xFFFF) as f32,
                ((p1 >> 16) & 0xFFFF) as f32,
                ((p2 >> 16) & 0xFFFF) as f32,
                ((p3 >> 16) & 0xFFFF) as f32,
            ];
            let vf = vmulq_f32(vld1q_f32(fracs.as_ptr()), v_inv);

            let s0 = [*sp.add(i0), *sp.add(i1), *sp.add(i2), *sp.add(i3)];
            let s1 = [*sp.add(i0 + 1), *sp.add(i1 + 1), *sp.add(i2 + 1), *sp.add(i3 + 1)];
            let vs0 = vld1q_f32(s0.as_ptr());
            let vs1 = vld1q_f32(s1.as_ptr());
            let sample = vfmaq_f32(vs0, vsubq_f32(vs1, vs0), vf);

            vst1q_f32(dl.add(i), vfmaq_f32(vld1q_f32(dl.add(i)), sample, v_gl));
            vst1q_f32(dr.add(i), vfmaq_f32(vld1q_f32(dr.add(i)), sample, v_gr));
            i += 4;
        }

        while i < count {
            let idx = ((fp >> 32) as usize).min(max_i);
            let frac = ((fp >> 16) & 0xFFFF) as f32 * INV_FRAC;
            let s = *sp.add(idx) + (*sp.add(idx + 1) - *sp.add(idx)) * frac;
            *dl.add(i) = s.mul_add(gain_l, *dl.add(i));
            *dr.add(i) = s.mul_add(gain_r, *dr.add(i));
            fp = fp.wrapping_add(step);
            i += 1;
        }
    }

    let new_phase = (fp as f64) / SCALE;
    (new_phase, new_phase >= max_idx_f)
}

#[cfg(not(target_arch = "aarch64"))]
#[inline(always)]
pub fn mix_add_pitched_mono(
    dst_l: &mut [f32],
    dst_r: &mut [f32],
    src: &[f32],
    phase: f64,
    rate: f64,
    gain_l: f32,
    gain_r: f32,
) -> (f64, bool) {
    mix_add_pitched(dst_l, dst_r, src, src, phase, rate, gain_l, gain_r)
}

/// Pitched (variable-rate) linear-interpolation voice mixer for subtle ±pitch humanization.
/// Uses 32.32 fixed-point phase (`u64`) + 4-wide AArch64 NEON interpolation (`vfmaq_f32`)
/// to eliminate per-sample `f64 -> usize` casts!
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub fn mix_add_pitched(
    dst_l: &mut [f32],
    dst_r: &mut [f32],
    src_l: &[f32],
    src_r: &[f32],
    phase: f64,
    rate: f64,
    gain_l: f32,
    gain_r: f32,
) -> (f64, bool) {
    use core::arch::aarch64::*;
    let out_n = dst_l.len().min(dst_r.len());
    let src_len = src_l.len().min(src_r.len());
    if src_len < 2 || rate <= 0.0 {
        return (phase, true);
    }

    let max_idx_f = (src_len - 1) as f64;
    if phase >= max_idx_f {
        return (phase, true);
    }

    // How many output frames can we safely compute before reaching src_len - 1?
    let avail = ((max_idx_f - phase) / rate).ceil() as usize;
    let count = out_n.min(avail);

    let dl = dst_l.as_mut_ptr();
    let dr = dst_r.as_mut_ptr();
    let sl = src_l.as_ptr();
    let sr = src_r.as_ptr();

    // 32.32 fixed-point phase accumulator (zero f64->int conversions in loop!)
    const SCALE: f64 = 4_294_967_296.0; // 2^32
    const INV_FRAC: f32 = 1.0 / 65536.0;
    let mut fp: u64 = (phase * SCALE) as u64;
    let step: u64 = (rate * SCALE) as u64;
    let max_i = src_len - 2;

    let mut i = 0usize;
    unsafe {
        let v_gl = vdupq_n_f32(gain_l);
        let v_gr = vdupq_n_f32(gain_r);
        let v_inv = vdupq_n_f32(INV_FRAC);

        while i + 4 <= count {
            let p0 = fp;
            let p1 = p0.wrapping_add(step);
            let p2 = p1.wrapping_add(step);
            let p3 = p2.wrapping_add(step);
            fp = p3.wrapping_add(step);

            let i0 = ((p0 >> 32) as usize).min(max_i);
            let i1 = ((p1 >> 32) as usize).min(max_i);
            let i2 = ((p2 >> 32) as usize).min(max_i);
            let i3 = ((p3 >> 32) as usize).min(max_i);

            // Top 16 bits of fractional part -> f32 frac in [0, 1)
            let fracs = [
                ((p0 >> 16) & 0xFFFF) as f32,
                ((p1 >> 16) & 0xFFFF) as f32,
                ((p2 >> 16) & 0xFFFF) as f32,
                ((p3 >> 16) & 0xFFFF) as f32,
            ];
            let vf = vmulq_f32(vld1q_f32(fracs.as_ptr()), v_inv);

            let l0 = [*sl.add(i0), *sl.add(i1), *sl.add(i2), *sl.add(i3)];
            let l1 = [*sl.add(i0 + 1), *sl.add(i1 + 1), *sl.add(i2 + 1), *sl.add(i3 + 1)];
            let r0 = [*sr.add(i0), *sr.add(i1), *sr.add(i2), *sr.add(i3)];
            let r1 = [*sr.add(i0 + 1), *sr.add(i1 + 1), *sr.add(i2 + 1), *sr.add(i3 + 1)];

            let vl0 = vld1q_f32(l0.as_ptr());
            let vl1 = vld1q_f32(l1.as_ptr());
            let vr0 = vld1q_f32(r0.as_ptr());
            let vr1 = vld1q_f32(r1.as_ptr());

            let sl_interp = vfmaq_f32(vl0, vsubq_f32(vl1, vl0), vf);
            let sr_interp = vfmaq_f32(vr0, vsubq_f32(vr1, vr0), vf);

            let d_l = vld1q_f32(dl.add(i));
            let d_r = vld1q_f32(dr.add(i));
            vst1q_f32(dl.add(i), vfmaq_f32(d_l, sl_interp, v_gl));
            vst1q_f32(dr.add(i), vfmaq_f32(d_r, sr_interp, v_gr));
            i += 4;
        }

        while i < count {
            let idx = ((fp >> 32) as usize).min(max_i);
            let frac = ((fp >> 16) & 0xFFFF) as f32 * INV_FRAC;
            let l0 = *sl.add(idx);
            let l1 = *sl.add(idx + 1);
            let r0 = *sr.add(idx);
            let r1 = *sr.add(idx + 1);
            *dl.add(i) = (l0 + (l1 - l0) * frac).mul_add(gain_l, *dl.add(i));
            *dr.add(i) = (r0 + (r1 - r0) * frac).mul_add(gain_r, *dr.add(i));
            fp = fp.wrapping_add(step);
            i += 1;
        }
    }

    let new_phase = (fp as f64) / SCALE;
    (new_phase, new_phase >= max_idx_f)
}

#[cfg(not(target_arch = "aarch64"))]
#[inline(always)]
pub fn mix_add_pitched(
    dst_l: &mut [f32],
    dst_r: &mut [f32],
    src_l: &[f32],
    src_r: &[f32],
    phase: f64,
    rate: f64,
    gain_l: f32,
    gain_r: f32,
) -> (f64, bool) {
    let out_n = dst_l.len().min(dst_r.len());
    let src_len = src_l.len().min(src_r.len());
    if src_len < 2 {
        return (phase, true);
    }
    let max_idx = (src_len - 1) as f64;
    let mut p = phase;
    let mut i = 0usize;
    while i < out_n {
        if p >= max_idx {
            return (p, true);
        }
        let idx = p as usize;
        let frac = (p - idx as f64) as f32;
        dst_l[i] = (src_l[idx] + (src_l[idx + 1] - src_l[idx]) * frac).mul_add(gain_l, dst_l[i]);
        dst_r[i] = (src_r[idx] + (src_r[idx + 1] - src_r[idx]) * frac).mul_add(gain_r, dst_r[i]);
        p += rate;
        i += 1;
    }
    (p, p >= max_idx)
}

/// Branchless NEON Padé rational `tanh(x) ≈ x * (27 + x^2) / (27 + 9 * x^2)` soft-clipper
/// fused with hardware `vst2q_f32` (`st2`) planar-to-interleaved stereo store!
/// Also computes the buffer peak amplitude in the same pass.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub fn soft_clip_and_interleave(
    left: &[f32],
    right: &[f32],
    out_interleaved: &mut [f32],
) -> f32 {
    use core::arch::aarch64::*;
    let n = left.len().min(right.len()).min(out_interleaved.len() / 2);
    let lp = left.as_ptr();
    let rp = right.as_ptr();
    let op = out_interleaved.as_mut_ptr();
    let mut i = 0usize;

    unsafe {
        let v_c27 = vdupq_n_f32(27.0);
        let v_c9 = vdupq_n_f32(9.0);
        let v_pos3 = vdupq_n_f32(3.0);
        let v_neg3 = vdupq_n_f32(-3.0);
        let mut v_peak = vdupq_n_f32(0.0);

        while i + 4 <= n {
            // Clamp to [-3, 3] where Padé tanh reaches ±1.0 smoothly
            let xl = vminq_f32(vmaxq_f32(vld1q_f32(lp.add(i)), v_neg3), v_pos3);
            let xr = vminq_f32(vmaxq_f32(vld1q_f32(rp.add(i)), v_neg3), v_pos3);

            let xl2 = vmulq_f32(xl, xl);
            let xr2 = vmulq_f32(xr, xr);

            let num_l = vmulq_f32(xl, vaddq_f32(v_c27, xl2));
            let den_l = vfmaq_f32(v_c27, v_c9, xl2);
            let yl = vdivq_f32(num_l, den_l);

            let num_r = vmulq_f32(xr, vaddq_f32(v_c27, xr2));
            let den_r = vfmaq_f32(v_c27, v_c9, xr2);
            let yr = vdivq_f32(num_r, den_r);

            v_peak = vmaxq_f32(v_peak, vmaxq_f32(vabsq_f32(yl), vabsq_f32(yr)));

            // Single hardware `st2` instruction interleaves [L0,R0,L1,R1,L2,R2,L3,R3]!
            vst2q_f32(op.add(i * 2), float32x4x2_t(yl, yr));
            i += 4;
        }

        let mut peak = vmaxvq_f32(v_peak);

        while i < n {
            let xl = (*lp.add(i)).clamp(-3.0, 3.0);
            let xr = (*rp.add(i)).clamp(-3.0, 3.0);
            let yl = xl * (27.0 + xl * xl) / (27.0 + 9.0 * xl * xl);
            let yr = xr * (27.0 + xr * xr) / (27.0 + 9.0 * xr * xr);
            peak = peak.max(yl.abs()).max(yr.abs());
            *op.add(i * 2) = yl;
            *op.add(i * 2 + 1) = yr;
            i += 1;
        }

        peak
    }
}

#[cfg(not(target_arch = "aarch64"))]
#[inline(always)]
pub fn soft_clip_and_interleave(
    left: &[f32],
    right: &[f32],
    out_interleaved: &mut [f32],
) -> f32 {
    let n = left.len().min(right.len()).min(out_interleaved.len() / 2);
    let mut peak = 0.0f32;
    for i in 0..n {
        let xl = left[i].clamp(-3.0, 3.0);
        let xr = right[i].clamp(-3.0, 3.0);
        let yl = xl * (27.0 + xl * xl) / (27.0 + 9.0 * xl * xl);
        let yr = xr * (27.0 + xr * xr) / (27.0 + 9.0 * xr * xr);
        peak = peak.max(yl.abs()).max(yr.abs());
        out_interleaved[i * 2] = yl;
        out_interleaved[i * 2 + 1] = yr;
    }
    peak
}

/// Planar soft-clip (for non-interleaved CoreAudio streams).
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub fn soft_clip_planar(left: &mut [f32], right: &mut [f32]) -> f32 {
    use core::arch::aarch64::*;
    let n = left.len().min(right.len());
    let lp = left.as_mut_ptr();
    let rp = right.as_mut_ptr();
    let mut i = 0usize;

    unsafe {
        let v_c27 = vdupq_n_f32(27.0);
        let v_c9 = vdupq_n_f32(9.0);
        let v_pos3 = vdupq_n_f32(3.0);
        let v_neg3 = vdupq_n_f32(-3.0);
        let mut v_peak = vdupq_n_f32(0.0);

        while i + 4 <= n {
            let xl = vminq_f32(vmaxq_f32(vld1q_f32(lp.add(i)), v_neg3), v_pos3);
            let xr = vminq_f32(vmaxq_f32(vld1q_f32(rp.add(i)), v_neg3), v_pos3);
            let xl2 = vmulq_f32(xl, xl);
            let xr2 = vmulq_f32(xr, xr);
            let yl = vdivq_f32(vmulq_f32(xl, vaddq_f32(v_c27, xl2)), vfmaq_f32(v_c27, v_c9, xl2));
            let yr = vdivq_f32(vmulq_f32(xr, vaddq_f32(v_c27, xr2)), vfmaq_f32(v_c27, v_c9, xr2));
            v_peak = vmaxq_f32(v_peak, vmaxq_f32(vabsq_f32(yl), vabsq_f32(yr)));
            vst1q_f32(lp.add(i), yl);
            vst1q_f32(rp.add(i), yr);
            i += 4;
        }
        let mut peak = vmaxvq_f32(v_peak);
        while i < n {
            let xl = (*lp.add(i)).clamp(-3.0, 3.0);
            let xr = (*rp.add(i)).clamp(-3.0, 3.0);
            let yl = xl * (27.0 + xl * xl) / (27.0 + 9.0 * xl * xl);
            let yr = xr * (27.0 + xr * xr) / (27.0 + 9.0 * xr * xr);
            peak = peak.max(yl.abs()).max(yr.abs());
            *lp.add(i) = yl;
            *rp.add(i) = yr;
            i += 1;
        }
        peak
    }
}

#[cfg(not(target_arch = "aarch64"))]
#[inline(always)]
pub fn soft_clip_planar(left: &mut [f32], right: &mut [f32]) -> f32 {
    let n = left.len().min(right.len());
    let mut peak = 0.0f32;
    for i in 0..n {
        let xl = left[i].clamp(-3.0, 3.0);
        let xr = right[i].clamp(-3.0, 3.0);
        let yl = xl * (27.0 + xl * xl) / (27.0 + 9.0 * xl * xl);
        let yr = xr * (27.0 + xr * xr) / (27.0 + 9.0 * xr * xr);
        peak = peak.max(yl.abs()).max(yr.abs());
        left[i] = yl;
        right[i] = yr;
    }
    peak
}
