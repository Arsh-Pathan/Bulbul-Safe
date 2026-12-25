//! Pure-Rust 16-bit PCM WAV parser, stitcher, output headroom ceiling, and clipping inspector.
//!
//! Note on DSP honesty: preventing hard clipping at synthesis time requires keeping `loudness`
//! within safe bounds (`<= 1.5` in `client.rs`). `apply_headroom_ceiling` uniformly scales peak
//! amplitude down to a target ceiling (e.g. `-0.8 dBFS`) to protect downstream playback/mixers;
//! it does **not** reconstruct waveforms that were already flat-topped by the upstream model.

use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum WavError {
    #[error("WAV buffer too small ({0} bytes)")]
    TooShort(usize),
    #[error("missing RIFF/WAVE fmt or data chunk")]
    MalformedHeader,
    #[error("no valid WAV chunks to stitch")]
    EmptyInput,
    #[error("unsupported WAV bit depth {0}; only 16-bit PCM is supported")]
    UnsupportedBitDepth(u16),
    #[error(
        "WAV format mismatch: chunk {index} has {got_sr}Hz/{got_ch}ch vs {expected_sr}Hz/{expected_ch}ch"
    )]
    FormatMismatch {
        index: usize,
        expected_sr: u32,
        expected_ch: u16,
        got_sr: u32,
        got_ch: u16,
    },
}

#[derive(Debug, Clone)]
pub struct ParsedWav<'a> {
    pub num_channels: u16,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    pub pcm: &'a [u8],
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
    /// Pre-attenuation peak amplitude reported by the upstream audio before any headroom scaling.
    pub raw_peak: f64,
    /// Pre-attenuation sample count >= 32,760 before any headroom scaling.
    pub raw_clipped_samples: usize,
}

fn find_chunk(buf: &[u8], tag: &[u8; 4]) -> Option<usize> {
    if buf.len() < 12 || &buf[0..4] != b"RIFF" || &buf[8..12] != b"WAVE" {
        return None;
    }
    let mut pos = 12;
    while pos + 8 <= buf.len() {
        if &buf[pos..pos + 4] == tag {
            return Some(pos);
        }
        let size = u32::from_le_bytes(buf[pos + 4..pos + 8].try_into().ok()?) as usize;
        pos = pos.saturating_add(8 + size + (size % 2));
    }
    None
}

fn encode_wav_header(sr: u32, ch: u16, bps: u16, pcm_len: usize) -> [u8; 44] {
    let block_align = ch * (bps / 8);
    let mut out = [0u8; 44];
    out[0..4].copy_from_slice(b"RIFF");
    out[4..8].copy_from_slice(&(36u32 + pcm_len as u32).to_le_bytes());
    out[8..12].copy_from_slice(b"WAVE");
    out[12..16].copy_from_slice(b"fmt ");
    out[16..20].copy_from_slice(&16u32.to_le_bytes());
    out[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    out[22..24].copy_from_slice(&ch.to_le_bytes());
    out[24..28].copy_from_slice(&sr.to_le_bytes());
    out[28..32].copy_from_slice(&(sr * block_align as u32).to_le_bytes());
    out[32..34].copy_from_slice(&block_align.to_le_bytes());
    out[34..36].copy_from_slice(&bps.to_le_bytes());
    out[36..40].copy_from_slice(b"data");
    out[40..44].copy_from_slice(&(pcm_len as u32).to_le_bytes());
    out
}

pub fn parse_wav(buf: &[u8]) -> Result<ParsedWav<'_>, WavError> {
    if buf.len() < 44 {
        return Err(WavError::TooShort(buf.len()));
    }
    let fmt_pos = find_chunk(buf, b"fmt ").ok_or(WavError::MalformedHeader)?;
    let data_pos = find_chunk(buf, b"data").ok_or(WavError::MalformedHeader)?;
    if fmt_pos + 24 > buf.len() || data_pos + 8 > buf.len() {
        return Err(WavError::MalformedHeader);
    }

    let num_channels = u16::from_le_bytes([buf[fmt_pos + 10], buf[fmt_pos + 11]]);
    let sample_rate = u32::from_le_bytes([
        buf[fmt_pos + 12],
        buf[fmt_pos + 13],
        buf[fmt_pos + 14],
        buf[fmt_pos + 15],
    ]);
    let bits_per_sample = u16::from_le_bytes([buf[fmt_pos + 22], buf[fmt_pos + 23]]);
    let data_len = u32::from_le_bytes([
        buf[data_pos + 4],
        buf[data_pos + 5],
        buf[data_pos + 6],
        buf[data_pos + 7],
    ]) as usize;

    let start = data_pos + 8;
    let end = (start + data_len).min(buf.len());
    let pcm = &buf[start..end];
    let bytes_per_sec = (sample_rate as usize
        * num_channels.max(1) as usize
        * (bits_per_sample.max(8) / 8) as usize)
        .max(1);
    let duration_sec = ((pcm.len() as f64 / bytes_per_sec as f64) * 100.0).round() / 100.0;

    Ok(ParsedWav {
        num_channels,
        sample_rate,
        bits_per_sample,
        pcm,
        duration_sec,
    })
}

/// Inspect a 16-bit PCM WAV buffer for peak amplitude, RMS dB, and hard clipping.
pub fn inspect_wav_clipping(buf: &[u8]) -> Result<ClippingReport, WavError> {
    let parsed = parse_wav(buf)?;
    if parsed.bits_per_sample != 16 {
        return Err(WavError::UnsupportedBitDepth(parsed.bits_per_sample));
    }
    let mut max_abs: i32 = 0;
    let mut clipped_samples: usize = 0;
    let mut sum_sq: f64 = 0.0;
    let mut count: usize = 0;

    for frame in parsed.pcm.as_chunks::<2>().0 {
        let sample = i16::from_le_bytes(*frame) as i32;
        let abs = sample.abs();
        if abs > max_abs {
            max_abs = abs;
        }
        if abs >= 32_760 {
            clipped_samples += 1;
        }
        let norm = abs as f64 / 32_768.0;
        sum_sq += norm * norm;
        count += 1;
    }

    let rms = (sum_sq / count.max(1) as f64).sqrt();
    let rms_db = if rms > 1e-6 {
        20.0 * rms.log10()
    } else {
        -60.0
    };

    let peak = ((max_abs as f64 / 32_768.0) * 10_000.0).round() / 10_000.0;
    Ok(ClippingReport {
        sample_rate: parsed.sample_rate,
        num_channels: parsed.num_channels,
        duration_sec: parsed.duration_sec,
        peak,
        rms_db: (rms_db * 100.0).round() / 100.0,
        clipped_samples,
        clip_pct: ((clipped_samples as f64 / count.max(1) as f64) * 100_000.0).round() / 1000.0,
        raw_peak: peak,
        raw_clipped_samples: clipped_samples,
    })
}

/// Apply uniform peak attenuation when audio exceeds `ceiling_dbfs` (e.g. `-0.8 dBFS`).
///
/// This protects downstream playback/mixers from full-scale peaks, though it cannot reconstruct
/// harmonic distortion if samples were already flat-topped by upstream synthesis.
pub fn apply_headroom_ceiling(buf: &[u8], ceiling_dbfs: f64) -> Result<(Vec<u8>, bool), WavError> {
    let parsed = parse_wav(buf)?;
    if parsed.bits_per_sample != 16 {
        return Err(WavError::UnsupportedBitDepth(parsed.bits_per_sample));
    }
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
    ));
    for frame in parsed.pcm.as_chunks::<2>().0 {
        let s = i16::from_le_bytes(*frame) as f64;
        let scaled = (s * gain).round().clamp(-32767.0, 32767.0) as i16;
        out.extend_from_slice(&scaled.to_le_bytes());
    }
    Ok((out, true))
}

/// Stitch multiple 16-bit PCM WAV chunks into one continuous WAV with breath pauses.
/// Rejects mismatched sample rates or channel counts to prevent corrupted output.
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
                || p.num_channels != parsed_list[0].num_channels)
        {
            return Err(WavError::FormatMismatch {
                index: idx,
                expected_sr: parsed_list[0].sample_rate,
                expected_ch: parsed_list[0].num_channels,
                got_sr: p.sample_rate,
                got_ch: p.num_channels,
            });
        }
        parsed_list.push(p);
    }

    let sr = parsed_list[0].sample_rate;
    let ch = parsed_list[0].num_channels;
    let bps = parsed_list[0].bits_per_sample;
    let block_align = ch * (bps / 8);
    let pause_bytes = ((sr as f64 * pause_sec.max(0.0)) as usize) * block_align as usize;

    let total_pcm: usize = parsed_list.iter().map(|p| p.pcm.len()).sum::<usize>()
        + pause_bytes * parsed_list.len().saturating_sub(1);

    let mut out = Vec::with_capacity(44 + total_pcm);
    out.extend_from_slice(&encode_wav_header(sr, ch, bps, total_pcm));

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
        buf.extend_from_slice(&encode_wav_header(sr, 1, 16, samples.len() * 2));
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
    fn rejects_unsupported_bit_depth() {
        let mut wav = Vec::with_capacity(44 + 4);
        wav.extend_from_slice(&encode_wav_header(22050, 1, 24, 4));
        wav.extend_from_slice(&[0u8; 4]);
        assert!(matches!(
            inspect_wav_clipping(&wav),
            Err(WavError::UnsupportedBitDepth(24))
        ));
        assert!(matches!(
            apply_headroom_ceiling(&wav, -0.8),
            Err(WavError::UnsupportedBitDepth(24))
        ));
    }
}
