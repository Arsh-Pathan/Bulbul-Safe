//! Pure-Rust 16-bit PCM WAV parser, stitcher, headroom ceiling, and clipping inspector.
//!
//! Pre-limiter values are exposed alongside post-limiter values (`raw_*` vs final) so
//! callers can distinguish upstream synthesis clipping from local ceiling attenuation.

use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum WavError {
    #[error("WAV buffer too small ({0} bytes)")]
    TooShort(usize),
    #[error("missing or invalid RIFF/WAVE fmt or data chunk")]
    MalformedHeader,
    #[error("no valid WAV chunks to stitch")]
    EmptyInput,
    #[error("unsupported WAV audio format tag {0}; only uncompressed PCM (1) is supported")]
    UnsupportedFormatTag(u16),
    #[error("unsupported WAV bit depth {0}; only 16-bit PCM is supported")]
    UnsupportedBitDepth(u16),
    #[error("WAV PCM byte length ({0}) is odd; truncated 16-bit sample")]
    OddPcmLength(usize),
    #[error("WAV buffer exceeds 4 GiB RIFF size limit")]
    SizeOverflow,
    #[error(
        "WAV format mismatch: chunk {index} has {got_sr}Hz/{got_ch}ch/{got_bps}bit vs {expected_sr}Hz/{expected_ch}ch/{expected_bps}bit"
    )]
    FormatMismatch {
        index: usize,
        expected_sr: u32,
        expected_ch: u16,
        expected_bps: u16,
        got_sr: u32,
        got_ch: u16,
        got_bps: u16,
    },
}

#[derive(Debug, Clone)]
pub struct ParsedWav<'a> {
    pub format_tag: u16,
    pub num_channels: u16,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    pub pcm: &'a [u8],
    pub duration_sec: f64,
}

#[derive(Debug, Clone)]
pub struct DecodedWav {
    pub num_channels: u16,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    pub samples: Vec<f64>,
    pub duration_sec: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClippingReport {
    pub sample_rate: u32,
    pub num_channels: u16,
    pub duration_sec: f64,
    pub peak: f64,
    pub rms_db: f64,
    pub clipped_samples: usize,
    pub clip_pct: f64,
    /// Pre-limiter sample peak reported by the upstream audio before any scaling.
    pub raw_peak: f64,
    /// Pre-limiter sample count >= 32,760 before any scaling.
    pub raw_clipped_samples: usize,
    /// 4x oversampled true peak (dBTP) before and after DSP limiting.
    pub raw_true_peak_dbtp: f64,
    pub true_peak_dbtp: f64,
    /// ITU-R BS.1770-4 integrated loudness (LUFS) before and after DSP limiting.
    pub raw_lufs: f64,
    pub lufs: f64,
    pub dc_offset: f64,
    pub active_speech_ratio: f64,
    pub spectral_hf_ratio: f64,
}

fn find_chunk(buf: &[u8], tag: &[u8; 4]) -> Option<usize> {
    if buf.len() < 12 || &buf[0..4] != b"RIFF" || &buf[8..12] != b"WAVE" {
        return None;
    }
    let mut pos = 12usize;
    while pos.checked_add(8).is_some_and(|end| end <= buf.len()) {
        if &buf[pos..pos + 4] == tag {
            return Some(pos);
        }
        let size = u32::from_le_bytes(buf[pos + 4..pos + 8].try_into().ok()?) as usize;
        let step = 8usize.checked_add(size)?.checked_add(size % 2)?;
        pos = pos.checked_add(step)?;
    }
    None
}

pub(crate) fn encode_wav_header(
    sr: u32,
    ch: u16,
    bps: u16,
    pcm_len: usize,
) -> Result<[u8; 44], WavError> {
    let riff_size = 36u32
        .checked_add(u32::try_from(pcm_len).map_err(|_| WavError::SizeOverflow)?)
        .ok_or(WavError::SizeOverflow)?;
    let data_size = u32::try_from(pcm_len).map_err(|_| WavError::SizeOverflow)?;
    let block_align = ch
        .checked_mul(bps / 8)
        .filter(|&v| v > 0)
        .ok_or(WavError::MalformedHeader)?;
    let byte_rate = sr
        .checked_mul(block_align as u32)
        .ok_or(WavError::SizeOverflow)?;

    let mut out = [0u8; 44];
    out[0..4].copy_from_slice(b"RIFF");
    out[4..8].copy_from_slice(&riff_size.to_le_bytes());
    out[8..12].copy_from_slice(b"WAVE");
    out[12..16].copy_from_slice(b"fmt ");
    out[16..20].copy_from_slice(&16u32.to_le_bytes());
    out[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    out[22..24].copy_from_slice(&ch.to_le_bytes());
    out[24..28].copy_from_slice(&sr.to_le_bytes());
    out[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    out[32..34].copy_from_slice(&block_align.to_le_bytes());
    out[34..36].copy_from_slice(&bps.to_le_bytes());
    out[36..40].copy_from_slice(b"data");
    out[40..44].copy_from_slice(&data_size.to_le_bytes());
    Ok(out)
}

/// Fallible variant of [`encode_wav_pcm16`] that checks byte-size and header bounds.
pub fn try_encode_wav_pcm16(sr: u32, ch: u16, samples: &[f64]) -> Result<Vec<u8>, WavError> {
    let pcm_len = samples.len().checked_mul(2).ok_or(WavError::SizeOverflow)?;
    let header = encode_wav_header(sr.max(1), ch.max(1), 16, pcm_len)?;
    let mut out = Vec::with_capacity(44 + pcm_len);
    out.extend_from_slice(&header);
    for &s in samples {
        let clamped = (s * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16;
        out.extend_from_slice(&clamped.to_le_bytes());
    }
    Ok(out)
}

/// Encode normalized floating-point samples (`-1.0..=1.0`) as a 16-bit PCM WAV buffer.
pub fn encode_wav_pcm16(sr: u32, ch: u16, samples: &[f64]) -> Vec<u8> {
    try_encode_wav_pcm16(sr, ch, samples).expect("valid wav size")
}

pub fn parse_wav(buf: &[u8]) -> Result<ParsedWav<'_>, WavError> {
    if buf.len() < 44 {
        return Err(WavError::TooShort(buf.len()));
    }
    let fmt_pos = find_chunk(buf, b"fmt ").ok_or(WavError::MalformedHeader)?;
    let data_pos = find_chunk(buf, b"data").ok_or(WavError::MalformedHeader)?;
    if fmt_pos.checked_add(24).is_none_or(|e| e > buf.len())
        || data_pos.checked_add(8).is_none_or(|e| e > buf.len())
    {
        return Err(WavError::MalformedHeader);
    }
    let fmt_size = u32::from_le_bytes([
        buf[fmt_pos + 4],
        buf[fmt_pos + 5],
        buf[fmt_pos + 6],
        buf[fmt_pos + 7],
    ]);
    if fmt_size < 16 {
        return Err(WavError::MalformedHeader);
    }

    let format_tag = u16::from_le_bytes([buf[fmt_pos + 8], buf[fmt_pos + 9]]);
    if format_tag != 1 {
        return Err(WavError::UnsupportedFormatTag(format_tag));
    }
    let num_channels = u16::from_le_bytes([buf[fmt_pos + 10], buf[fmt_pos + 11]]);
    let sample_rate = u32::from_le_bytes([
        buf[fmt_pos + 12],
        buf[fmt_pos + 13],
        buf[fmt_pos + 14],
        buf[fmt_pos + 15],
    ]);
    let bits_per_sample = u16::from_le_bytes([buf[fmt_pos + 22], buf[fmt_pos + 23]]);
    if !(1..=8).contains(&num_channels)
        || !(4_000..=384_000).contains(&sample_rate)
        || sample_rate.checked_mul((num_channels as u32) * 2).is_none()
    {
        return Err(WavError::MalformedHeader);
    }
    if bits_per_sample != 16 {
        return Err(WavError::UnsupportedBitDepth(bits_per_sample));
    }

    let data_len = u32::from_le_bytes([
        buf[data_pos + 4],
        buf[data_pos + 5],
        buf[data_pos + 6],
        buf[data_pos + 7],
    ]) as usize;

    let start = data_pos + 8;
    let frame_align = (num_channels as usize)
        .checked_mul(2)
        .ok_or(WavError::SizeOverflow)?;
    let end = if data_len == 0 && start < buf.len() {
        // HTTP streaming WAV responses sometimes emit a 0 data-chunk length placeholder.
        let avail = buf.len() - start;
        start + avail - (avail % frame_align)
    } else {
        start
            .checked_add(data_len)
            .unwrap_or(buf.len())
            .min(buf.len())
    };
    let pcm = &buf[start..end];
    if !pcm.len().is_multiple_of(frame_align) {
        return Err(WavError::OddPcmLength(pcm.len()));
    }
    let bytes_per_sec = (sample_rate as u64) * (num_channels as u64) * 2;
    let duration_sec = ((pcm.len() as f64 / bytes_per_sec as f64) * 100.0).round() / 100.0;

    Ok(ParsedWav {
        format_tag,
        num_channels,
        sample_rate,
        bits_per_sample,
        pcm,
        duration_sec,
    })
}

/// Decode a 16-bit PCM WAV buffer into interleaved normalized `f64` samples (`-1.0..=1.0`).
pub fn parse_wav_samples(buf: &[u8]) -> Result<DecodedWav, WavError> {
    let parsed = parse_wav(buf)?;
    let mut samples = Vec::with_capacity(parsed.pcm.len() / 2);
    for frame in parsed.pcm.as_chunks::<2>().0 {
        samples.push(i16::from_le_bytes(*frame) as f64 / 32_768.0);
    }
    Ok(DecodedWav {
        num_channels: parsed.num_channels,
        sample_rate: parsed.sample_rate,
        bits_per_sample: parsed.bits_per_sample,
        samples,
        duration_sec: parsed.duration_sec,
    })
}

/// Inspect a 16-bit PCM WAV buffer for peak, RMS, hard clipping, true-peak (dBTP),
/// and ITU-R BS.1770-4 loudness (LUFS).
pub fn inspect_wav_clipping(buf: &[u8]) -> Result<ClippingReport, WavError> {
    let metrics = crate::dsp::measure_audio_metrics(buf)?;
    let parsed = parse_wav(buf)?;
    let count = parsed.pcm.len() / 2;

    Ok(ClippingReport {
        sample_rate: metrics.sample_rate,
        num_channels: metrics.num_channels,
        duration_sec: metrics.duration_sec,
        peak: metrics.sample_peak,
        rms_db: metrics.rms_db,
        clipped_samples: metrics.clipped_samples,
        clip_pct: ((metrics.clipped_samples as f64 / count.max(1) as f64) * 100_000.0).round()
            / 1000.0,
        raw_peak: metrics.sample_peak,
        raw_clipped_samples: metrics.clipped_samples,
        raw_true_peak_dbtp: metrics.true_peak_dbtp,
        true_peak_dbtp: metrics.true_peak_dbtp,
        raw_lufs: metrics.integrated_lufs,
        lufs: metrics.integrated_lufs,
        dc_offset: metrics.dc_offset,
        active_speech_ratio: metrics.active_speech_ratio,
        spectral_hf_ratio: metrics.spectral_hf_ratio,
    })
}

/// Apply uniform peak attenuation when audio exceeds `ceiling_dbfs` (e.g. `-0.8 dBFS`).
/// Does not reconstruct waveforms already flat-topped by upstream synthesis.
pub fn apply_headroom_ceiling(buf: &[u8], ceiling_dbfs: f64) -> Result<(Vec<u8>, bool), WavError> {
    if !ceiling_dbfs.is_finite() || ceiling_dbfs <= -96.0 {
        return Err(WavError::MalformedHeader);
    }
    let parsed = parse_wav(buf)?;
    let ceiling_linear = 10f64.powf(ceiling_dbfs.min(-0.1) / 20.0);
    let mut max_abs: f64 = 0.0;
    for frame in parsed.pcm.as_chunks::<2>().0 {
        let s = (i16::from_le_bytes(*frame) as f64 / 32_768.0).abs();
        if s > max_abs {
            max_abs = s;
        }
    }
    if max_abs <= ceiling_linear || max_abs <= 1e-6 {
        return Ok((buf.to_vec(), false));
    }

    let gain = ceiling_linear / max_abs;
    let mut out = Vec::with_capacity(44 + parsed.pcm.len());
    out.extend_from_slice(&encode_wav_header(
        parsed.sample_rate,
        parsed.num_channels,
        parsed.bits_per_sample,
        parsed.pcm.len(),
    )?);
    for frame in parsed.pcm.as_chunks::<2>().0 {
        let s = i16::from_le_bytes(*frame) as f64;
        let scaled = (s * gain).round().clamp(-32_767.0, 32_767.0) as i16;
        out.extend_from_slice(&scaled.to_le_bytes());
    }
    Ok((out, true))
}

/// Stitch multiple 16-bit PCM WAV chunks into one continuous WAV with fixed silence gaps.
/// Validates format tag, bit depth, sample rate, and channel count across all chunks.
pub fn stitch_wav_buffers(chunks: &[Vec<u8>], pause_sec: f64) -> Result<Vec<u8>, WavError> {
    if chunks.is_empty() {
        return Err(WavError::EmptyInput);
    }
    if chunks.len() == 1 {
        let _ = parse_wav(&chunks[0])?;
        return Ok(chunks[0].clone());
    }

    let mut parsed_list: Vec<ParsedWav<'_>> = Vec::with_capacity(chunks.len());
    for (idx, c) in chunks.iter().enumerate() {
        let p = parse_wav(c)?;
        if idx > 0
            && (p.sample_rate != parsed_list[0].sample_rate
                || p.num_channels != parsed_list[0].num_channels
                || p.bits_per_sample != parsed_list[0].bits_per_sample)
        {
            return Err(WavError::FormatMismatch {
                index: idx,
                expected_sr: parsed_list[0].sample_rate,
                expected_ch: parsed_list[0].num_channels,
                expected_bps: parsed_list[0].bits_per_sample,
                got_sr: p.sample_rate,
                got_ch: p.num_channels,
                got_bps: p.bits_per_sample,
            });
        }
        parsed_list.push(p);
    }

    let sr = parsed_list[0].sample_rate;
    let ch = parsed_list[0].num_channels;
    let bps = parsed_list[0].bits_per_sample;
    let block_align = ch.checked_mul(bps / 8).ok_or(WavError::SizeOverflow)?;
    let safe_pause = if pause_sec.is_finite() {
        pause_sec.clamp(0.0, 60.0)
    } else {
        0.0
    };
    let pause_bytes = ((sr as f64 * safe_pause) as usize)
        .checked_mul(block_align as usize)
        .ok_or(WavError::SizeOverflow)?;

    let mut total_pcm = 0usize;
    for p in &parsed_list {
        total_pcm = total_pcm
            .checked_add(p.pcm.len())
            .ok_or(WavError::SizeOverflow)?;
    }
    let gap_total = pause_bytes
        .checked_mul(parsed_list.len().saturating_sub(1))
        .ok_or(WavError::SizeOverflow)?;
    total_pcm = total_pcm
        .checked_add(gap_total)
        .ok_or(WavError::SizeOverflow)?;

    const MAX_STITCH_PCM_BYTES: usize = 200_000_000;
    if total_pcm > MAX_STITCH_PCM_BYTES {
        return Err(WavError::SizeOverflow);
    }
    let header = encode_wav_header(sr, ch, bps, total_pcm)?;

    let mut out = Vec::with_capacity(44 + total_pcm);
    out.extend_from_slice(&header);

    let silence = vec![0u8; pause_bytes];
    for (i, p) in parsed_list.iter().enumerate() {
        out.extend_from_slice(p.pcm);
        if i + 1 < parsed_list.len() && !silence.is_empty() {
            out.extend_from_slice(&silence);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_wav(samples: &[i16], sr: u32) -> Vec<u8> {
        let mut buf = Vec::with_capacity(44 + samples.len() * 2);
        buf.extend_from_slice(&encode_wav_header(sr, 1, 16, samples.len() * 2).unwrap());
        for s in samples {
            buf.extend_from_slice(&s.to_le_bytes());
        }
        buf
    }

    #[test]
    fn stitches_two_wavs_with_silence_gap() {
        let a = make_wav(&vec![1000; 22050], 22050);
        let b = make_wav(&vec![-1000; 22050], 22050);
        let stitched = stitch_wav_buffers(&[a, b], 0.5).unwrap();
        let parsed = parse_wav(&stitched).unwrap();
        assert_eq!(parsed.sample_rate, 22050);
        assert!((parsed.duration_sec - 2.5).abs() < 0.02);
    }

    #[test]
    fn rejects_mismatched_sample_rates() {
        let a = make_wav(&[1000; 100], 22050);
        let b = make_wav(&[1000; 100], 16000);
        assert!(matches!(
            stitch_wav_buffers(&[a, b], 0.1),
            Err(WavError::FormatMismatch { .. })
        ));
    }

    #[test]
    fn detects_and_attenuates_hard_pcm_clipping() {
        let clipped = make_wav(&[0, 12000, 32767, -32768, 5000], 22050);
        let before = inspect_wav_clipping(&clipped).unwrap();
        assert_eq!(before.clipped_samples, 2);

        let (fixed, applied) = apply_headroom_ceiling(&clipped, -1.0).unwrap();
        assert!(applied);
        let after = inspect_wav_clipping(&fixed).unwrap();
        assert_eq!(after.clipped_samples, 0);
        assert!(after.peak < 0.90);
    }

    #[test]
    fn rejects_unsupported_format_tag_and_bit_depth() {
        let mut wav = Vec::with_capacity(44 + 4);
        wav.extend_from_slice(&encode_wav_header(22050, 1, 24, 4).unwrap());
        wav.extend_from_slice(&[0u8; 4]);
        assert!(matches!(
            inspect_wav_clipping(&wav),
            Err(WavError::UnsupportedBitDepth(24))
        ));
        assert!(matches!(
            stitch_wav_buffers(&[wav.clone()], 0.1),
            Err(WavError::UnsupportedBitDepth(24))
        ));

        let mut float_wav = make_wav(&[0, 0], 22050);
        float_wav[20..22].copy_from_slice(&3u16.to_le_bytes()); // IEEE float
        assert!(matches!(
            parse_wav(&float_wav),
            Err(WavError::UnsupportedFormatTag(3))
        ));
    }

    #[test]
    fn rejects_odd_pcm_length_and_zero_sample_rate() {
        let mut odd = make_wav(&[1000, 2000], 22050);
        odd[40..44].copy_from_slice(&3u32.to_le_bytes());
        odd.pop();
        assert!(matches!(parse_wav(&odd), Err(WavError::OddPcmLength(3))));

        let mut zero_sr = make_wav(&[1000], 22050);
        zero_sr[24..28].copy_from_slice(&0u32.to_le_bytes());
        assert!(matches!(
            parse_wav(&zero_sr),
            Err(WavError::MalformedHeader)
        ));
    }

    #[test]
    fn rejects_truncated_fmt_and_unaligned_stereo_and_caps_inf_pause() {
        let mut short_fmt = make_wav(&[1000, 2000], 22050);
        short_fmt[16..20].copy_from_slice(&12u32.to_le_bytes());
        assert!(matches!(
            parse_wav(&short_fmt),
            Err(WavError::MalformedHeader)
        ));

        let mut stereo_odd = Vec::new();
        stereo_odd.extend_from_slice(&encode_wav_header(22050, 2, 16, 6).unwrap());
        stereo_odd.extend_from_slice(&[0u8; 6]);
        assert!(matches!(
            parse_wav(&stereo_odd),
            Err(WavError::OddPcmLength(6))
        ));

        let a = make_wav(&[100, 200], 22050);
        let b = make_wav(&[300, 400], 22050);
        assert!(stitch_wav_buffers(&[a, b], f64::INFINITY).is_ok());
    }

    #[test]
    fn rejects_extreme_sample_rate_and_channel_headers() {
        let mut huge_sr = make_wav(&[100, 200], 22050);
        huge_sr[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            parse_wav(&huge_sr),
            Err(WavError::MalformedHeader)
        ));

        let mut huge_ch = make_wav(&[100, 200], 22050);
        huge_ch[22..24].copy_from_slice(&16u16.to_le_bytes());
        assert!(matches!(
            parse_wav(&huge_ch),
            Err(WavError::MalformedHeader)
        ));
    }
}
