//! Pure-Rust broadcast audio DSP for chunked TTS output.
//!
//! Implements:
//! - Arbitrary-sample-rate ITU-R BS.1770-4 / EBU R128 K-weighting biquads (De Man 2018)
//! - Two-stage gated integrated loudness (LUFS) metering
//! - 4x oversampled polyphase FIR True-Peak (dBTP) metering (Annex 2 style)
//! - Energy edge-silence trimming with safety pads, zero-crossing alignment,
//!   and raised-cosine (Hann) overlap-add crossfade stitching
//! - TPDF-dithered loudness normalization + true-peak ceiling
//! - Spectral high-frequency energy ratio for whisper vs modal verification

use crate::chunker::BoundaryKind;
use crate::wav::{DecodedWav, WavError, parse_wav_samples, try_encode_wav_pcm16};
use serde::Serialize;
use std::f64::consts::PI;
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize)]
pub struct AudioMetrics {
    pub sample_rate: u32,
    pub num_channels: u16,
    pub duration_sec: f64,
    pub sample_peak: f64,
    pub true_peak_dbtp: f64,
    pub integrated_lufs: f64,
    pub rms_db: f64,
    pub dc_offset: f64,
    pub clipped_samples: usize,
    pub active_speech_ratio: f64,
    pub spectral_hf_ratio: f64,
}

#[derive(Debug, Clone)]
pub struct CrossfadeConfig {
    /// Leading/trailing silence gate threshold in dBFS (default -52.0).
    pub trim_threshold_db: f64,
    /// Pre-roll kept before detected speech onset (default 25 ms).
    pub pre_roll_ms: f64,
    /// Tail kept after detected speech offset (default 40 ms).
    pub tail_ms: f64,
    /// Raised-cosine overlap-add crossfade when joining directly (default 15 ms).
    pub crossfade_ms: f64,
    /// Fade-out / fade-in ramp used around inserted silence pauses (default 5 ms).
    pub edge_fade_ms: f64,
    /// Punctuation-aware pause durations in milliseconds.
    pub clause_pause_ms: f64,
    pub sentence_pause_ms: f64,
    pub paragraph_pause_ms: f64,
}

impl Default for CrossfadeConfig {
    fn default() -> Self {
        Self {
            trim_threshold_db: -52.0,
            pre_roll_ms: 25.0,
            tail_ms: 40.0,
            crossfade_ms: 15.0,
            edge_fade_ms: 5.0,
            clause_pause_ms: 120.0,
            sentence_pause_ms: 260.0,
            paragraph_pause_ms: 500.0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    w1: f64,
    w2: f64,
}

impl Biquad {
    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.w1;
        self.w1 = self.b1 * x - self.a1 * y + self.w2;
        self.w2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Bilinear-transform ITU-R BS.1770-4 K-weighting stage 1 (high-shelf pre-filter)
/// & stage 2 (RLB high-pass) generalized to any sample rate (De Man 2018).
fn k_weighting_filters(sr: f64) -> (Biquad, Biquad) {
    // Stage 1: High-shelf
    let f0_1 = 1_681.974_450_955_533_f64;
    let g_1 = 3.999_843_853_973_323_f64;
    let q_1 = 0.707_175_236_955_419_6_f64;
    let k1 = (PI * f0_1 / sr).tan();
    let vh = 10f64.powf(g_1 / 20.0);
    let vb = vh.powf(0.499_666_774_154_541_6);
    let a0_1 = 1.0 + k1 / q_1 + k1 * k1;
    let shelf = Biquad {
        b0: (vh + vb * k1 / q_1 + k1 * k1) / a0_1,
        b1: 2.0 * (k1 * k1 - vh) / a0_1,
        b2: (vh - vb * k1 / q_1 + k1 * k1) / a0_1,
        a1: 2.0 * (k1 * k1 - 1.0) / a0_1,
        a2: (1.0 - k1 / q_1 + k1 * k1) / a0_1,
        w1: 0.0,
        w2: 0.0,
    };

    // Stage 2: RLB High-pass
    let f0_2 = 38.135_470_876_024_44_f64;
    let q_2 = 0.500_327_037_323_877_3_f64;
    let k2 = (PI * f0_2 / sr).tan();
    let a0_2 = 1.0 + k2 / q_2 + k2 * k2;
    let hpf = Biquad {
        b0: 1.0 / a0_2,
        b1: -2.0 / a0_2,
        b2: 1.0 / a0_2,
        a1: 2.0 * (k2 * k2 - 1.0) / a0_2,
        a2: (1.0 - k2 / q_2 + k2 * k2) / a0_2,
        w1: 0.0,
        w2: 0.0,
    };

    (shelf, hpf)
}

/// Measure ITU-R BS.1770-4 gated integrated loudness in LUFS.
pub fn compute_integrated_lufs(samples: &[f64], sr: u32, num_channels: u16) -> f64 {
    let ch = (num_channels.max(1)) as usize;
    let frames = samples.len() / ch;
    if frames == 0 || sr == 0 {
        return -70.0;
    }

    // At sr < 4000 Hz the bilinear BS.1770 high-shelf tan() approaches/passes PI/2.
    if sr < 4000 {
        let mean_sq = samples.iter().map(|&x| x * x).sum::<f64>() / frames as f64;
        if mean_sq <= 1e-12 {
            return -70.0;
        }
        return (-0.691 + 10.0 * mean_sq.log10()).max(-70.0);
    }

    // Apply K-weighting per channel and sum mean-square power across channels.
    let mut kw_sq = vec![0.0f64; frames];
    for c in 0..ch {
        let (mut shelf, mut hpf) = k_weighting_filters(sr as f64);
        for (f, sq) in kw_sq.iter_mut().enumerate() {
            let x = samples[f * ch + c];
            let y = hpf.process(shelf.process(x));
            *sq += y * y;
        }
    }

    let win = ((0.4 * sr as f64).round() as usize).max(1);
    let hop = ((0.1 * sr as f64).round() as usize).max(1);
    if frames < win {
        let mean_sq = kw_sq.iter().sum::<f64>() / frames as f64;
        if mean_sq <= 1e-12 {
            return -70.0;
        }
        return (-0.691 + 10.0 * mean_sq.log10()).max(-70.0);
    }

    // Prefix sum for O(N) sliding 400 ms block mean square.
    let mut prefix = Vec::with_capacity(frames + 1);
    prefix.push(0.0);
    for &v in &kw_sq {
        prefix.push(prefix.last().copied().unwrap_or(0.0) + v);
    }

    let mut block_z = Vec::new();
    let mut start = 0usize;
    while start + win <= frames {
        let z = (prefix[start + win] - prefix[start]) / win as f64;
        let lkfs = if z > 1e-12 {
            -0.691 + 10.0 * z.log10()
        } else {
            -120.0
        };
        if lkfs > -70.0 {
            block_z.push(z);
        }
        start += hop;
    }

    if block_z.is_empty() {
        return -70.0;
    }

    let mean_abs = block_z.iter().sum::<f64>() / block_z.len() as f64;
    let l_abs = -0.691 + 10.0 * mean_abs.log10();
    let rel_thresh = l_abs - 10.0;

    let gated: Vec<f64> = block_z
        .into_iter()
        .filter(|&z| -0.691 + 10.0 * z.log10() > rel_thresh)
        .collect();
    if gated.is_empty() {
        return l_abs;
    }
    let mean_rel = gated.iter().sum::<f64>() / gated.len() as f64;
    -0.691 + 10.0 * mean_rel.log10()
}

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let half_x_sq = (x * 0.5) * (x * 0.5);
    for k in 1..25 {
        term *= half_x_sq / ((k * k) as f64);
        sum += term;
        if term < 1e-12 * sum {
            break;
        }
    }
    sum
}

/// Build and cache 4x polyphase windowed-sinc FIR filter banks (4 phases x 12 taps, Kaiser beta=6.5).
fn oversample_4x_banks() -> &'static [[f64; 12]; 4] {
    static BANKS: OnceLock<[[f64; 12]; 4]> = OnceLock::new();
    BANKS.get_or_init(|| {
        const TAPS: usize = 48;
        const HALF: f64 = (TAPS as f64 - 1.0) * 0.5;
        const BETA: f64 = 6.5;
        let denom = bessel_i0(BETA);

        let mut h = [0.0f64; TAPS];
        for (n, coeff) in h.iter_mut().enumerate() {
            let t = n as f64 - HALF;
            let sinc = if t.abs() < 1e-12 {
                1.0
            } else {
                let x = PI * t / 4.0;
                x.sin() / x
            };
            let r = t / HALF;
            let w = bessel_i0(BETA * (1.0 - r * r).max(0.0).sqrt()) / denom;
            *coeff = sinc * w;
        }

        let mut banks = [[0.0f64; 12]; 4];
        for phase in 0..4 {
            let mut sum = 0.0;
            for tap in 0..12 {
                let c = h[tap * 4 + phase];
                banks[phase][tap] = c;
                sum += c;
            }
            // Normalize each polyphase branch to unity DC gain.
            if sum.abs() > 1e-12 {
                for c in &mut banks[phase] {
                    *c /= sum;
                }
            }
        }
        banks
    })
}

/// Compute 4x oversampled true peak in dBTP using a 48-tap Kaiser-sinc polyphase filter.
pub fn compute_true_peak_dbtp(samples: &[f64], num_channels: u16) -> f64 {
    let ch = (num_channels.max(1)) as usize;
    let frames = samples.len() / ch;
    if frames == 0 {
        return -120.0;
    }

    let banks = oversample_4x_banks();
    let mut max_tp = 0.0f64;
    for c in 0..ch {
        for n in 0..frames {
            let s = samples[n * ch + c].abs();
            if s > max_tp {
                max_tp = s;
            }
        }
        // Polyphase interpolation across all 4 fractional phases.
        for n in 0..frames {
            for bank in banks {
                let mut acc = 0.0;
                for (tap, &coeff) in bank.iter().enumerate() {
                    let idx = n as isize + tap as isize - 6;
                    if idx >= 0 && (idx as usize) < frames {
                        acc += samples[(idx as usize) * ch + c] * coeff;
                    }
                }
                let a = acc.abs();
                if a > max_tp {
                    max_tp = a;
                }
            }
        }
    }

    if max_tp <= 1e-12 {
        -120.0
    } else {
        20.0 * max_tp.log10()
    }
}

/// Estimate high-frequency energy ratio (`> 2.5 kHz` / total) via a first-order
/// high-pass difference filter. Whispered speech typically shows elevated HF ratio
/// compared to modal voiced speech of the same speaker.
pub fn spectral_hf_ratio(samples: &[f64], sr: u32, num_channels: u16) -> f64 {
    let ch = (num_channels.max(1)) as usize;
    let frames = samples.len() / ch;
    if frames < 2 || sr == 0 {
        return 0.0;
    }
    let rc = 1.0 / (2.0 * PI * 2500.0);
    let dt = 1.0 / sr as f64;
    let alpha = rc / (rc + dt);

    let mut total_e = 0.0f64;
    let mut hf_e = 0.0f64;
    let mut prev_x = 0.0f64;
    let mut prev_y = 0.0f64;
    for f in 0..frames {
        let mut x = 0.0;
        for c in 0..ch {
            x += samples[f * ch + c];
        }
        x /= ch as f64;
        let y = alpha * (prev_y + x - prev_x);
        prev_x = x;
        prev_y = y;
        total_e += x * x;
        hf_e += y * y;
    }
    if total_e <= 1e-12 {
        return 0.0;
    }
    ((hf_e / total_e).clamp(0.0, 1.0) * 10_000.0).round() / 10_000.0
}

fn active_speech_ratio(samples: &[f64], sr: u32, num_channels: u16) -> f64 {
    let ch = (num_channels.max(1)) as usize;
    let frames = samples.len() / ch;
    let win = ((0.02 * sr as f64).round() as usize).max(1);
    if frames == 0 {
        return 0.0;
    }
    let thresh = 10f64.powf(-45.0 / 20.0);
    let mut active = 0usize;
    let mut total = 0usize;
    let mut pos = 0usize;
    while pos < frames {
        let end = (pos + win).min(frames);
        let mut sum_sq = 0.0;
        for f in pos..end {
            for c in 0..ch {
                let s = samples[f * ch + c];
                sum_sq += s * s;
            }
        }
        let rms = (sum_sq / ((end - pos) * ch) as f64).sqrt();
        if rms > thresh {
            active += 1;
        }
        total += 1;
        pos = end;
    }
    ((active as f64 / total.max(1) as f64) * 1000.0).round() / 1000.0
}

fn measure_decoded_metrics(parsed: &DecodedWav) -> AudioMetrics {
    let samples = &parsed.samples;
    if samples.is_empty() {
        return AudioMetrics {
            sample_rate: parsed.sample_rate,
            num_channels: parsed.num_channels,
            duration_sec: 0.0,
            sample_peak: 0.0,
            true_peak_dbtp: -120.0,
            integrated_lufs: -70.0,
            rms_db: -60.0,
            dc_offset: 0.0,
            clipped_samples: 0,
            active_speech_ratio: 0.0,
            spectral_hf_ratio: 0.0,
        };
    }

    let mut max_abs = 0.0f64;
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut clipped = 0usize;
    for &s in samples {
        let a = s.abs();
        if a > max_abs {
            max_abs = a;
        }
        if a >= 32_760.0 / 32_768.0 {
            clipped += 1;
        }
        sum += s;
        sum_sq += s * s;
    }
    let rms = (sum_sq / samples.len() as f64).sqrt();
    let rms_db = if rms > 1e-6 {
        20.0 * rms.log10()
    } else {
        -60.0
    };
    let dc_offset = sum / samples.len() as f64;
    let lufs = compute_integrated_lufs(samples, parsed.sample_rate, parsed.num_channels);
    let dbtp = compute_true_peak_dbtp(samples, parsed.num_channels);
    let vad = active_speech_ratio(samples, parsed.sample_rate, parsed.num_channels);
    let hf = spectral_hf_ratio(samples, parsed.sample_rate, parsed.num_channels);

    AudioMetrics {
        sample_rate: parsed.sample_rate,
        num_channels: parsed.num_channels,
        duration_sec: parsed.duration_sec,
        sample_peak: (max_abs * 10_000.0).round() / 10_000.0,
        true_peak_dbtp: (dbtp * 100.0).round() / 100.0,
        integrated_lufs: (lufs * 100.0).round() / 100.0,
        rms_db: (rms_db * 100.0).round() / 100.0,
        dc_offset: (dc_offset * 10_000.0).round() / 10_000.0,
        clipped_samples: clipped,
        active_speech_ratio: vad,
        spectral_hf_ratio: hf,
    }
}

/// Measure comprehensive broadcast & acoustic QA metrics on a 16-bit PCM WAV buffer.
pub fn measure_audio_metrics(wav_buf: &[u8]) -> Result<AudioMetrics, WavError> {
    let parsed = parse_wav_samples(wav_buf)?;
    Ok(measure_decoded_metrics(&parsed))
}

/// Apply optional BS.1770-4 loudness gain (`target_lufs`) capped by a 4x true-peak
/// ceiling (`max_true_peak_dbtp`, e.g. `-1.0 dBTP`), writing TPDF-dithered 16-bit PCM.
pub fn apply_loudness_and_true_peak(
    wav_buf: &[u8],
    target_lufs: Option<f64>,
    max_true_peak_dbtp: f64,
) -> Result<(Vec<u8>, bool, AudioMetrics, AudioMetrics), WavError> {
    if !max_true_peak_dbtp.is_finite()
        || max_true_peak_dbtp <= -96.0
        || target_lufs.is_some_and(|t| !t.is_finite())
    {
        return Err(WavError::MalformedHeader);
    }
    let parsed = parse_wav_samples(wav_buf)?;
    let before = measure_decoded_metrics(&parsed);
    let mut gain_db = 0.0f64;

    if let Some(target) = target_lufs
        && before.integrated_lufs > -60.0
    {
        gain_db = (target - before.integrated_lufs).clamp(-12.0, 12.0);
    }

    let tp_ceiling = max_true_peak_dbtp.min(-0.1);
    let projected_tp = before.true_peak_dbtp + gain_db;
    if projected_tp > tp_ceiling {
        gain_db = tp_ceiling - before.true_peak_dbtp;
    }

    if gain_db.abs() < 0.05 {
        return Ok((wav_buf.to_vec(), false, before.clone(), before));
    }

    let gain = 10f64.powf(gain_db / 20.0);
    // Deterministic xorshift64 for reproducible TPDF dithering (+/- 1 LSB).
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next_u = || -> f64 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 / ((1u64 << 53) as f64)
    };

    let mut out_samples = Vec::with_capacity(parsed.samples.len());
    for &s in &parsed.samples {
        let dither = (next_u() - next_u()) / 32_768.0;
        let v = (s * gain + dither).clamp(-32_767.0 / 32_768.0, 32_767.0 / 32_768.0);
        out_samples.push(v);
    }

    let out_wav = try_encode_wav_pcm16(parsed.sample_rate, parsed.num_channels, &out_samples)?;
    let after = measure_audio_metrics(&out_wav)?;
    Ok((out_wav, true, before, after))
}

fn find_zero_crossing_frame(
    samples: &[f64],
    ch: usize,
    center: usize,
    radius: usize,
    min_frame: usize,
    max_frame: usize,
) -> usize {
    let lo = center.saturating_sub(radius).max(min_frame);
    let hi = (center + radius).min(max_frame);
    let mut best_idx = center.clamp(min_frame, max_frame);
    let mut best_slope = f64::MAX;

    for f in (lo + 1)..=hi {
        let prev = samples[(f - 1) * ch];
        let curr = samples[f * ch];
        if prev <= 0.0 && curr >= 0.0 {
            let slope = (curr - prev).abs();
            if slope < best_slope {
                best_slope = slope;
                best_idx = f;
            }
        }
    }
    best_idx
}

/// Trim leading/trailing silence below `threshold_db` leaving safety pre-roll/tail pads.
pub fn trim_edge_silence(
    samples: &[f64],
    sr: u32,
    num_channels: u16,
    cfg: &CrossfadeConfig,
) -> Vec<f64> {
    let ch = (num_channels.max(1)) as usize;
    let frames = samples.len() / ch;
    let win = ((0.010 * sr as f64).round() as usize).max(1);
    if frames <= win * 2 {
        return samples.to_vec();
    }

    let thresh = 10f64.powf(cfg.trim_threshold_db / 20.0);
    let mut first_active = 0usize;
    let mut found_first = false;
    let mut pos = 0usize;
    while pos < frames {
        let end = (pos + win).min(frames);
        let mut sum_sq = 0.0;
        for f in pos..end {
            for c in 0..ch {
                let s = samples[f * ch + c];
                sum_sq += s * s;
            }
        }
        if (sum_sq / ((end - pos) * ch) as f64).sqrt() >= thresh {
            first_active = pos;
            found_first = true;
            break;
        }
        pos = end;
    }

    if !found_first {
        return samples.to_vec();
    }

    let mut last_active = frames;
    let mut end_pos = frames;
    while end_pos > 0 {
        let start = end_pos.saturating_sub(win);
        let mut sum_sq = 0.0;
        for f in start..end_pos {
            for c in 0..ch {
                let s = samples[f * ch + c];
                sum_sq += s * s;
            }
        }
        if (sum_sq / ((end_pos - start) * ch) as f64).sqrt() >= thresh {
            last_active = end_pos;
            break;
        }
        end_pos = start;
    }

    let pre = ((cfg.pre_roll_ms / 1000.0) * sr as f64).round() as usize;
    let tail = ((cfg.tail_ms / 1000.0) * sr as f64).round() as usize;
    let raw_start = first_active.saturating_sub(pre);
    let raw_end = (last_active + tail).min(frames);
    let radius = ((0.005 * sr as f64).round() as usize).max(1);

    let start = find_zero_crossing_frame(
        samples,
        ch,
        raw_start,
        radius,
        0,
        (raw_start + radius).min(frames.saturating_sub(1)),
    );
    let end = find_zero_crossing_frame(
        samples,
        ch,
        raw_end,
        radius,
        start.min(frames.saturating_sub(1)),
        frames.saturating_sub(1),
    );
    let final_end = end.max(start + 1).min(frames);
    samples[start * ch..final_end * ch].to_vec()
}

fn apply_hann_fade_in(buf: &mut [f64], ch: usize, fade_frames: usize) {
    let frames = buf.len() / ch;
    let n = fade_frames.min(frames / 2);
    if n < 2 {
        return;
    }
    for i in 0..n {
        let w_in = 0.5 * (1.0 - (PI * i as f64 / (n - 1) as f64).cos());
        for c in 0..ch {
            buf[i * ch + c] *= w_in;
        }
    }
}

fn apply_hann_fade_out(buf: &mut [f64], ch: usize, fade_frames: usize) {
    let frames = buf.len() / ch;
    let n = fade_frames.min(frames / 2);
    if n < 2 {
        return;
    }
    for i in 0..n {
        let w_out = 0.5 * (1.0 + (PI * i as f64 / (n - 1) as f64).cos());
        for c in 0..ch {
            let tail_idx = (frames - n + i) * ch + c;
            buf[tail_idx] *= w_out;
        }
    }
}

/// Stitch multiple 16-bit PCM WAV buffers using edge-silence trimming, zero-crossing
/// alignment, and raised-cosine (Hann) crossfades or punctuation-aware silence gaps.
pub fn stitch_pcm_crossfade(
    chunks: &[Vec<u8>],
    boundaries: &[BoundaryKind],
    pause_override_sec: Option<f64>,
    cfg: &CrossfadeConfig,
) -> Result<Vec<u8>, WavError> {
    if chunks.is_empty() {
        return Err(WavError::EmptyInput);
    }

    let first = parse_wav_samples(&chunks[0])?;
    let sr = first.sample_rate;
    let ch = first.num_channels;
    let ch_usize = ch.max(1) as usize;
    let mut first_opt = Some(first);

    let mut trimmed_chunks: Vec<Vec<f64>> = Vec::with_capacity(chunks.len());
    for (idx, buf) in chunks.iter().enumerate() {
        let p = if idx == 0 {
            first_opt.take().unwrap()
        } else {
            parse_wav_samples(buf)?
        };
        if idx > 0 && (p.sample_rate != sr || p.num_channels != ch || p.bits_per_sample != 16) {
            return Err(WavError::FormatMismatch {
                index: idx,
                expected_sr: sr,
                expected_ch: ch,
                expected_bps: 16,
                got_sr: p.sample_rate,
                got_ch: p.num_channels,
                got_bps: p.bits_per_sample,
            });
        }
        let mut s = if chunks.len() > 1 {
            trim_edge_silence(&p.samples, sr, ch, cfg)
        } else {
            p.samples
        };
        let safe_override = pause_override_sec
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(0.0, 60.0));
        let next_pause = match safe_override {
            Some(sec) => sec * 1000.0,
            None => match boundaries
                .get(idx)
                .copied()
                .unwrap_or(BoundaryKind::Sentence)
            {
                BoundaryKind::Clause => cfg.clause_pause_ms,
                BoundaryKind::Sentence => cfg.sentence_pause_ms,
                BoundaryKind::Paragraph => cfg.paragraph_pause_ms,
                BoundaryKind::End => 0.0,
            },
        };
        let prev_pause = if idx > 0 {
            match safe_override {
                Some(sec) => sec * 1000.0,
                None => match boundaries
                    .get(idx - 1)
                    .copied()
                    .unwrap_or(BoundaryKind::Sentence)
                {
                    BoundaryKind::Clause => cfg.clause_pause_ms,
                    BoundaryKind::Sentence => cfg.sentence_pause_ms,
                    BoundaryKind::Paragraph => cfg.paragraph_pause_ms,
                    BoundaryKind::End => 0.0,
                },
            }
        } else {
            0.0
        };
        let fade_frames = ((cfg.edge_fade_ms / 1000.0) * sr as f64).round() as usize;
        if idx > 0 && prev_pause > 0.0 {
            apply_hann_fade_in(&mut s, ch_usize, fade_frames);
        }
        if idx + 1 < chunks.len() && next_pause > 0.0 {
            apply_hann_fade_out(&mut s, ch_usize, fade_frames);
        }
        trimmed_chunks.push(s);
    }

    if trimmed_chunks.len() == 1 {
        return try_encode_wav_pcm16(sr, ch, &trimmed_chunks[0]);
    }

    const MAX_STITCH_SAMPLES: usize = 100_000_000;
    let xfade_frames = ((cfg.crossfade_ms / 1000.0) * sr as f64).round() as usize;
    let mut out = Vec::new();

    for (i, chunk) in trimmed_chunks.into_iter().enumerate() {
        if i == 0 {
            out = chunk;
            continue;
        }
        let boundary = boundaries
            .get(i - 1)
            .copied()
            .unwrap_or(BoundaryKind::Sentence);
        let pause_ms = match pause_override_sec.filter(|v| v.is_finite()) {
            Some(sec) => sec.clamp(0.0, 60.0) * 1000.0,
            None => match boundary {
                BoundaryKind::Clause => cfg.clause_pause_ms,
                BoundaryKind::Sentence => cfg.sentence_pause_ms,
                BoundaryKind::Paragraph => cfg.paragraph_pause_ms,
                BoundaryKind::End => 0.0,
            },
        };

        if pause_ms > 0.0 {
            let pause_frames = ((pause_ms / 1000.0) * sr as f64).round() as usize;
            let pause_samples = pause_frames
                .checked_mul(ch_usize)
                .ok_or(WavError::SizeOverflow)?;
            let next_len = out
                .len()
                .checked_add(pause_samples)
                .and_then(|v| v.checked_add(chunk.len()))
                .ok_or(WavError::SizeOverflow)?;
            if next_len > MAX_STITCH_SAMPLES {
                return Err(WavError::SizeOverflow);
            }
            out.resize(out.len() + pause_samples, 0.0);
            out.extend_from_slice(&chunk);
        } else {
            // Overlap-add Hann crossfade with zero amplitude dip for coherent signals.
            let out_frames = out.len() / ch_usize;
            let in_frames = chunk.len() / ch_usize;
            let n = xfade_frames.min(out_frames).min(in_frames);
            if n >= 2 {
                let out_tail_start = (out_frames - n) * ch_usize;
                for k in 0..n {
                    let w_out = 0.5 * (1.0 + (PI * k as f64 / (n - 1) as f64).cos());
                    let w_in = 1.0 - w_out;
                    for c in 0..ch_usize {
                        let oi = out_tail_start + k * ch_usize + c;
                        out[oi] = out[oi] * w_out + chunk[k * ch_usize + c] * w_in;
                    }
                }
                let rem = &chunk[n * ch_usize..];
                if out.len().saturating_add(rem.len()) > MAX_STITCH_SAMPLES {
                    return Err(WavError::SizeOverflow);
                }
                out.extend_from_slice(rem);
            } else {
                if out.len().saturating_add(chunk.len()) > MAX_STITCH_SAMPLES {
                    return Err(WavError::SizeOverflow);
                }
                out.extend_from_slice(&chunk);
            }
        }
    }

    try_encode_wav_pcm16(sr, ch, &out)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::wav::encode_wav_pcm16;

    #[test]
    fn true_peak_detects_intersample_peak_above_0dbfs() {
        // fs/4 sine shifted by pi/4: sample peak = 0.7071 (-3.01 dBFS), true peak = 1.0 (0.0 dBTP)
        let n = 256;
        let samples: Vec<f64> = (0..n)
            .map(|i| (2.0 * PI * 0.25 * i as f64 + PI / 4.0).sin())
            .collect();
        let sample_peak = samples.iter().map(|s| s.abs()).fold(0.0f64, f64::max);
        let dbtp = compute_true_peak_dbtp(&samples, 1);
        let sample_dbfs = 20.0 * sample_peak.log10();
        assert!(
            (dbtp - sample_dbfs - 3.01).abs() < 0.35,
            "expected ~+3.01 dBTP delta, got dbtp={dbtp:.2}, sample_dbfs={sample_dbfs:.2}"
        );
    }

    #[test]
    fn integrated_lufs_matches_full_scale_sine_reference() {
        let sr = 48_000u32;
        let amp = 10f64.powf(-18.0 / 20.0);
        let samples: Vec<f64> = (0..sr as usize * 2)
            .map(|i| amp * (2.0 * PI * 997.0 * i as f64 / sr as f64).sin())
            .collect();
        let lufs = compute_integrated_lufs(&samples, sr, 1);
        // 997 Hz sine RMS is -3.01 dB below peak; K-weighting adds ~+0.6 dB around 1 kHz.
        assert!(
            lufs > -22.0 && lufs < -19.0,
            "unexpected 997Hz LUFS: {lufs:.2}"
        );
    }

    #[test]
    fn hann_crossfade_eliminates_out_of_phase_step_click() {
        let sr = 22_050u32;
        let a_samples: Vec<f64> = (0..4410)
            .map(|i| 0.5 * (2.0 * PI * 440.0 * i as f64 / sr as f64).sin())
            .collect();
        // Force a sharp opposite-phase start on chunk b.
        let b_samples: Vec<f64> = (0..4410)
            .map(|i| -0.5 * (2.0 * PI * 440.0 * i as f64 / sr as f64).sin())
            .collect();
        let a = encode_wav_pcm16(sr, 1, &a_samples);
        let b = encode_wav_pcm16(sr, 1, &b_samples);
        let stitched = stitch_pcm_crossfade(
            &[a, b],
            &[BoundaryKind::End],
            Some(0.0),
            &CrossfadeConfig::default(),
        )
        .unwrap();
        let parsed = parse_wav_samples(&stitched).unwrap();
        let max_diff = parsed
            .samples
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f64, f64::max);
        assert!(
            max_diff < 0.15,
            "expected smooth Hann join without step click, got max_diff={max_diff:.4}"
        );
    }

    #[test]
    fn trims_excess_leading_and_trailing_silence() {
        let sr = 16_000u32;
        let mut s = vec![0.0; 8000]; // 500 ms lead silence
        s.extend((0..8000).map(|i| 0.3 * (2.0 * PI * 300.0 * i as f64 / sr as f64).sin())); // 500 ms tone
        s.extend(vec![0.0; 8000]); // 500 ms tail silence
        let trimmed = trim_edge_silence(&s, sr, 1, &CrossfadeConfig::default());
        assert!(
            trimmed.len() < 10_000 && trimmed.len() > 8_200,
            "unexpected trimmed len: {}",
            trimmed.len()
        );
    }

    #[test]
    fn handles_low_sample_rate_and_rejects_non_finite_gain_args() {
        let low_sr = [0.5, -0.5].repeat(200);
        let lufs = compute_integrated_lufs(&low_sr, 1000, 1);
        assert!(
            lufs.is_finite() && (-70.0..=0.0).contains(&lufs),
            "got {lufs}"
        );

        let quiet = [1e-5, -1e-5].repeat(50);
        let quiet_lufs = compute_integrated_lufs(&quiet, 22_050, 1);
        assert!(quiet_lufs >= -70.0, "got {quiet_lufs}");

        let wav = encode_wav_pcm16(22_050, 1, &[0.2, -0.2, 0.3, -0.3]);
        assert!(apply_loudness_and_true_peak(&wav, Some(f64::NAN), -1.0).is_err());
        assert!(apply_loudness_and_true_peak(&wav, None, f64::NEG_INFINITY).is_err());
    }
}
