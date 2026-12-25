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
Run the sanitizer and Indic normalizer offline.

```bash
bulbul-safe sanitize "<b>Note:</b> Dr. Rao paid ₹1,25,000 on 14/08/2026. [YAWN]"
```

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
- `--lang`, `--speaker`, `--style`, `--sample-rate`, `--max-chars`, `--pause-sec`
- `--target-lufs <float>` (BS.1770-4 normalization)
- `--no-crossfade`, `--no-headroom`, `--no-normalize`, `--no-sanitize`
- `--dry-run` (prints JSON plan with `dry_run`, `source_lang`, `target_lang`, `codec`, `mode`, `chars`, `chunks` without network calls)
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
Run a golden evaluation suite (`tests/golden_suite.json` ships 12 cases across safety, Indic TN, code-mix, chunking, routing, multilingual, and acoustics).

```bash
bulbul-safe eval \
  --suite tests/golden_suite.json \
  --out-dir ./eval-out

# Compare against saved baseline (non-zero exit on regression)
bulbul-safe eval \
  --suite tests/golden_suite.json \
  --compare ./baseline/eval-report.json \
  --fail-on-regression \
  --out-dir ./eval-out
```

`--out-dir` writes `eval-report.json`, `junit.xml`, and `eval-summary.md`. Pass `--asr-verify` to enable round-trip `saaras:v3` WER/CER scoring and `--base-url <URL>` to target an alternate endpoint.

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
2. `cargo check --lib --no-default-features`
3. `cargo clippy --all-targets -- -D warnings`
4. `cargo test --all-targets`
5. `cargo build --release --bin bulbul-safe`
6. `python -m unittest discover -s sdk/python -v`
