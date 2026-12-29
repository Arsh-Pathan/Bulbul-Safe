# CLI & CI Guide

The `bulbul-safe` binary wraps the SDK, DSP stitcher, audit probes, and evaluation harness with strict argument parsing (exit code `2` on unknown flags or invalid numeric values).

## Subcommands

### `voices`
List or filter the 224 API-validated `bulbul:v4-pro` speakers.

```bash
bulbul-safe voices --lang gu-IN
bulbul-safe voices --domain audiobook
```

### `sanitize`
Run the sanitizer and language-aware Indic normalizer offline.

```bash
bulbul-safe sanitize "<b>Note:</b> Dr. Rao paid ₹1,25,000 on 14/08/2026. [YAWN]" --lang en-IN
bulbul-safe sanitize "வெப்பநிலை 100°C, விலை ₹500." --lang ta-IN
```

### `refine`
Run optional guarded LLM pre-flight refinement via `sarvam-105b-conversations` (`temperature: 0.0`) with deterministic numeric/tag/length/preamble guardrails and automatic fallback to `sanitize_for_bulbul`. Loads `.env` automatically.

```bash
bulbul-safe refine "The trans-\nformation cost Rs. 1,25,000 near St. Xavier's." --mode clean-ocr --lang en-IN --json
```

Supported `--mode` values: `clean-ocr`, `spoken`, `hinglish`, `table-to-prose` (exit code `2` on invalid mode).

### `parse`
Extract reading-order text from a PDF or scanned image via Sarvam Document AI (skips running headers, footers, and page numbers).

```bash
bulbul-safe parse textbook.pdf --lang hi-IN --out chapter.txt
```

### `speak`
Synthesize text, files (`.txt`, `.md`, `.html`, `.pdf`, images), or stdin (`-`).

Key flags:
- `--text <string>` or positional file / `-` for stdin
- `--out <path>` (if codec outputs WAV, automatically adjusts extension rather than writing RIFF bytes to `.mp3`)
- `--lang`, `--translate`, `--model`, `--speaker`, `--mode`, `--codec`, `--style`, `--sample-rate`, `--max-chars`, `--pause-sec`, `--base-url`
- `--target-lufs <float>` (BS.1770-4 normalization)
- `--no-crossfade`, `--no-headroom`, `--no-normalize`, `--no-sanitize`
- `--dry-run` (prints JSON plan with `dry_run`, `model`, `source_lang`, `target_lang`, `routed_language_code`, `resolved_speaker`, `codec`, `sample_rate`, `loudness`, `mode`, `guards`, `chars`, `chunks` without network calls)
- `--json` (machine-readable output)

```bash
bulbul-safe speak --text "<b>Tip:</b> 100&deg;C [YAWN]" --dry-run --json
echo "Namaste dosto" | bulbul-safe speak - --out hello.wav --target-lufs -16
```

### `batch`
Convert a folder of chapters concurrently under the shared AIMD limiter and emit `batch-report.json`.

```bash
bulbul-safe batch ./chapters --out ./audio_out --lang hi-IN
```

### `eval`
Run a golden evaluation suite (`tests/golden_suite.json` ships 18 cases across all 12 supported Indian languages, covering safety, Indic TN, code-mix, chunking, routing, multilingual, and acoustics).

```bash
bulbul-safe eval \
  --suite tests/golden_suite.json \
  --out-dir ./eval-out

# Compare against saved baseline (non-zero exit on regression)
bulbul-safe eval \
  --suite tests/golden_suite.json \
  --compare ./baseline/report.json \
  --fail-on-regression \
  --out-dir ./eval-out
```

`--out-dir` writes `report.json`, `report.junit.xml`, and `report.md`. Pass `--asr-verify` to enable round-trip `saaras:v3` WER/CER scoring and `--base-url <URL>` to target an alternate endpoint.

### `bench`
Measure `ttfb_p50` / `ttfb_p95`, chunk latency percentiles (`p50` / `p95`), and throughput across repeated runs.

```bash
bulbul-safe bench --runs 12 --concurrency 4 --json
```

### `audit`
Re-run the 10 live pre-GA probes against `bulbul:v4-pro` (supports `--base-url` and `--save-audio`).

```bash
bulbul-safe audit --out audit-evidence.json
```

### `sync-voices`
Refresh/inspect speaker catalog metadata from the API.

## GitHub Actions CI

[`.github/workflows/ci.yml`](../.github/workflows/ci.yml) runs on every push and pull request:
1. `cargo fmt --all -- --check`
2. `cargo test --no-default-features`
3. `cargo test --doc`
4. `cargo clippy --all-targets -- -D warnings`
5. `cargo test --all-targets`
6. `cargo build --release --bin bulbul-safe` + CLI smoke tests (`--dry-run`, `eval`, `refine --offline`)
7. `python -m unittest discover -s sdk/python -v`
8. `npm ci && npm run build` (static export in `web/`)
