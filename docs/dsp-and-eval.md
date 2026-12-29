# DSP & Evaluation Reference

Pure-Rust acoustic processing (`src/dsp.rs`, `src/wav.rs`) and automated regression evaluation (`src/eval.rs`). No `ffmpeg`, `sox`, or native C libraries are required.

## 1. Strict WAV Parsing (`src/wav.rs`)

Before stitching or analyzing audio, `bulbul-safe` enforces:
- `wFormatTag == 1` (uncompressed linear PCM)
- `4000 <= sample_rate <= 384000` and `1 <= num_channels <= 8`
- `bits_per_sample == 16` checked across every chunk (including single-chunk inputs)
- Even PCM byte length (rejects truncated odd-byte payloads)
- Checked 32-bit length math for RIFF/data headers
- Matching sample rate and channel count across stitched chunks

## 2. Integrated Loudness (ITU-R BS.1770-4 / EBU R128)

`src/dsp.rs` computes arbitrary-sample-rate K-weighting biquad coefficients using bilinear transforms (De Man 2018):
- **Stage 1:** High-shelf pre-filter (`f0 = 1681.97 Hz`, `G = +4.00 dB`, `Q = 0.7072`)
- **Stage 2:** Revised Low-frequency B-weighting (RLB) high-pass filter

Energy is integrated over `400 ms` blocks with `75%` overlap (`100 ms` step), applying:
1. Absolute gate at `-70.0 LUFS`
2. Relative gate at `L_abs - 10.0 LU`

## 3. True-Peak Measurement (4x Oversampled FIR)

Standard sample-peak checks miss intersample peaks produced by DAC reconstruction filters. `src/dsp.rs` runs a `48`-tap, `4x` oversampled Kaiser-sinc polyphase FIR filter (`beta = 6.5`) to measure `raw_true_peak_dbtp` and post-normalization `true_peak_dbtp`.

## 4. Silence Trim, Zero-Crossing & Hann Crossfade

When `use_crossfade: true` (the default):
1. Excess leading/trailing silence below `-52 dBFS` is trimmed while preserving short natural margins.
2. Splice points snap to the nearest upward zero-crossing to avoid DC step clicks.
3. With default `pause_override_sec: None` (`pause_sec: 0.0`), punctuation-aware silence gaps (`Clause`: 120 ms, `Sentence`: 260 ms, `Paragraph`: 500 ms) are inserted with 5 ms Hann fade-out/fade-in edges.
4. When `pause_override_sec: Some(0.0)` (or `--pause-sec 0` on the CLI) is passed, adjacent chunks overlap directly with a `15 ms` half-Hann crossfade (`w(k) = 0.5 * (1 + cos(pi * k / (N - 1)))`).

## 5. Loudness Normalization & TPDF Dither

When `target_lufs` is set (for example `-16.0` for podcasts/mobile):
- Gain is computed from measured integrated LUFS and clamped so the output stays under the configured true-peak ceiling.
- Triangular Probability Density Function (TPDF) dither is applied before quantizing back to `i16` PCM.
- Both pre-attenuation (`raw_peak`, `raw_clipped_samples`, `raw_true_peak_dbtp`, `raw_lufs`) and post-processing metrics are reported separately in `ClippingReport` so uniform attenuation never hides upstream hard clipping.

## 6. Additional Acoustic Diagnostics

- `dc_offset`: Mean normalized sample value
- `active_speech_ratio`: Fraction of frames above the speech activity threshold
- `spectral_hf_ratio`: High-frequency energy ratio (useful for checking whisper/sibilance levels)

## 7. Evaluation Metrics (`src/eval.rs`)

- **WER / CER:** Normalized Wagner-Fischer Levenshtein edit distance. Strips HTML and Bulbul tags before alignment so markup differences do not inflate error rates.
- **3-gram Repetition Loop Detection:** Flags repeated 3-grams whose count is `>= 3` and exceeds `reference_count + 1`, or excessive word-count inflation (`> 1.40x` reference) indicative of neural decoding loops.
- **Modified Z-Score Duration Anomaly:** Computes `M_z = 0.6745 * (x - median) / MAD` against expected chars-per-second duration to catch runaway sighs, truncated chunks, or dead air.
- **Outputs:** Structured JSON report, JUnit XML (`report_to_junit_xml`) for CI test tabs, Markdown summary (`report_to_markdown`) for pull requests, and baseline diffing (`compare_reports`).
