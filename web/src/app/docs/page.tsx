"use client";

import React, { useEffect, useRef, useState } from "react";
import Link from "next/link";
import { motion, AnimatePresence } from "framer-motion";
import { ArrowRight, Check, ChevronDown, Copy } from "lucide-react";
import {
  IndianFlourish,
  LotusEmblem,
  MandalaWatermark,
  MughalArchBg,
  ShieldEmblem,
  SparkleMark,
  WaveEmblem,
} from "@/components/Icons";
import { AuditEvidence, collectRequestIds, parseJsonSafe } from "@/lib/api";

const SECTIONS = [
  { id: "overview", label: "Overview" },
  { id: "proof", label: "A/B Proof" },
  { id: "quickstart", label: "Quickstart" },
  { id: "audit", label: "Audit Probes" },
];

const CODE_TABS = {
  rust: {
    label: "Rust SDK",
    header: "main.rs · bulbul-safe v0.4.1",
    code: `use bulbul_safe::{BulbulSafeClient, SpeakOptions, list_voices};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("Assamese voices: {}", list_voices(Some("as-IN"), None, None).len());

    let client = BulbulSafeClient::from_env()?;
    let res = client
        .speak(
            "<b>Receipt:</b> Dr. Rao paid ₹1,25,000 on 14/08/2026. [YAWN] <shout>Paid!</shout>",
            &SpeakOptions {
                language_code: "en-IN".into(), // language-aware INR/date/STEM expansion
                loudness: 2.2,                 // clamped <= 1.5 before synthesis
                use_crossfade: true,           // -52 dBFS trim + zero-crossing + Hann fades
                target_lufs: Some(-16.0),      // BS.1770-4 gated LUFS + 4x true-peak ceiling
                ..Default::default()
            },
            false,
        )
        .await?;

    std::fs::write("out.wav", &res.audio)?;
    println!(
        "LUFS={:?} dBTP={:?} p95={}ms circuit={:?}",
        res.clipping.as_ref().map(|c| c.lufs),
        res.clipping.as_ref().map(|c| c.true_peak_dbtp),
        res.telemetry.p95_ms,
        res.telemetry.circuit_state,
    );
    Ok(())
}`,
  },
  python: {
    label: "Python SDK",
    header: "sdk/python/bulbul_safe.py · stdlib only",
    code: `import asyncio
from bulbul_safe import BulbulSafeClient, SpeakOptions, compute_wer_cer, list_voices

async def main():
    print("Gujarati voices:", len(list_voices(language="gu-IN")))

    client = BulbulSafeClient()  # Reads SARVAM_API_KEY
    res = await client.speak(
        "<b>Tip:</b> Dr. Rao paid ₹1,25,000 on 14/08/2026. [YAWN] Water boils at 100&deg;C.",
        SpeakOptions(language_code="en-IN", loudness=2.2, use_crossfade=True, target_lufs=-16.0),
    )
    with open("out.wav", "wb") as f:
        f.write(res.audio)

    # Incremental HTTP /text-to-speech/stream (on_chunk callback supported)
    sres = await client.speak(
        "Hello from bulbul-safe.",
        SpeakOptions(mode="stream", language_code="en-IN", output_audio_codec="mp3"),
    )
    metrics = compute_wer_cer("water boils at 100 degrees C", "water boils at 100 degrees C")
    print(f"stream={len(sres.audio)}B WER={metrics.wer:.2f} CER={metrics.cer:.2f}")

asyncio.run(main())`,
  },
  cli: {
    label: "CLI & CI",
    header: "bulbul-safe binary · exit code 2 on invalid flags",
    code: `# Offline dry-run plan (no API key required)
bulbul-safe speak --text "<b>Tip:</b> Dr. Rao paid ₹1,25,000 on 14/08/2026." --dry-run --json

# Stdin synthesis with BS.1770-4 loudness target & Hann crossfade
echo "Namaste dosto, aaj hum physics padhenge." | bulbul-safe speak - --out lesson.wav --target-lufs -16

# Golden suite -> writes report.json, report.junit.xml, report.md
bulbul-safe eval --suite tests/golden_suite.json --out-dir ./eval-out

# Regression diff against baseline (exits non-zero on regression)
bulbul-safe eval --suite tests/golden_suite.json --compare ./baseline/report.json --fail-on-regression --out-dir ./eval-out

# Latency benchmark & live API probe snapshot
bulbul-safe bench --runs 12 --concurrency 4 --json
bulbul-safe audit --out audit-evidence.json`,
  },
} as const;

const PROBE_META: Record<string, { group: "guard" | "limits" | "routing"; title: string; summary: string; guard: string }> = {
  concurrency_5x: {
    group: "limits",
    title: "Concurrency cap (4 in-flight)",
    summary: "5 parallel requests return 4 HTTP 200 and 1 HTTP 429 (request_id: null).",
    guard: "AIMD limiter (max 4) with cooldown outside the permit slot and Retry-After backoff.",
  },
  unsupported_brackets: {
    group: "guard",
    title: "Unsupported bracket tags",
    summary: "\"A [CHUCKLE] B [YAWN] C.\" transcribed as \"A chuckle, B, I.\" with warnings: [].",
    guard: "Maps aliases ([CHUCKLE] -> [LAUGH]) and strips unknown vocal cues while preserving [sic]/[Note].",
  },
  html_literal_readout: {
    group: "guard",
    title: "HTML tags spoken verbatim",
    summary: "\"<b>bold text</b> check.\" read out \"less than B, greater than...\" with warnings: [].",
    guard: "Neutralizes escaped/numeric emotion entities and strips allowlisted HTML/SSML while keeping math.",
  },
  loudness_clipping: {
    group: "guard",
    title: "Hard PCM clipping on <shout>",
    summary: "At loudness=2.5, 70 samples clipped (0.113%, peak=1.0, warnings: []).",
    guard: "Clamps loudness <= 1.5 before synthesis and reports raw_clipped_samples + 4x true-peak dBTP.",
  },
  cold_http_stream: {
    group: "routing",
    title: "Cold HTTP streaming latency",
    summary: "Headers 206 ms, first audio chunk 216 ms, 203,128 bytes in 1,514 ms.",
    guard: "Incremental streaming in both Rust (synthesize_stream_with_callback) and Python (SpeakOptions(mode=\"stream\") / on_chunk).",
  },
  regional_and_hidden_voices: {
    group: "routing",
    title: "Assamese routing & 224-voice catalog",
    summary: "Raw as-IN fails HTTP 400 on bulbul:v4-pro; routing kangkana_as_conversational via bn-IN returns 200.",
    guard: "Resolves default as-IN speaker before rewriting language_code to bn-IN.",
  },
  opus_22050_error: {
    group: "limits",
    title: "OPUS 22050 Hz rejection",
    summary: "Returns HTTP 400 listing 8000, 12000, 16000, 24000, 48000 Hz.",
    guard: "Auto-upgrades invalid OPUS sample rates (such as 22050 Hz) to 24000 Hz.",
  },
  stream_32000_cap: {
    group: "limits",
    title: "Streaming sample rate cap",
    summary: "HTTP streaming at 32000 Hz returns HTTP 400 (max 24000 Hz).",
    guard: "Clamps streaming requests to <= 24000 Hz before sending.",
  },
  unicode_500_vs_501_limit: {
    group: "limits",
    title: "500 Unicode-character ceiling",
    summary: "500 Devanagari chars (1,288 bytes) -> 200; 501 chars (1,291 bytes) -> 400.",
    guard: "Unicode scalar chunker splits at danda/sentence/clause boundaries (440 pro / 2450 clamp; v4-flash API 2500, rec 1800).",
  },
  whisper_rms_drift: {
    group: "guard",
    title: "Whisper RMS stability",
    summary: "Neutral (-15.47 dB) vs <whisper> (-15.51 dB) stayed uniform on the 3-sentence test.",
    guard: "Carries top active emotion tag across chunk boundaries for multi-request tone.",
  },
  whisper_spectral_hf: {
    group: "guard",
    title: "Whisper high-frequency ratio",
    summary: "Measures > 2.5 kHz spectral energy ratio to verify whispered speech vs modal tone.",
    guard: "Carries balanced <emotion>...</emotion> tags across split chunk boundaries.",
  },
};

export default function DocsPage() {
  const [activeSec, setActiveSec] = useState("overview");
  const [codeTab, setCodeTab] = useState<keyof typeof CODE_TABS>("rust");
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [audit, setAudit] = useState<AuditEvidence | null>(null);
  const [auditError, setAuditError] = useState("");
  const [filter, setFilter] = useState<"all" | "guard" | "limits" | "routing">("all");
  const [openProbe, setOpenProbe] = useState<string | null>("html_literal_readout");
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    fetch("/api/audit-evidence", { signal: controller.signal })
      .then(async (r) => {
        const d = await parseJsonSafe<AuditEvidence & { error?: string }>(r);
        if (controller.signal.aborted) return;
        if (!r.ok || !d.checks) {
          setAuditError(d.error || `HTTP ${r.status}`);
          return;
        }
        setAuditError("");
        setAudit(d);
      })
      .catch((err) => {
        if ((err as Error).name !== "AbortError") {
          setAuditError((err as Error).message || "Failed to load audit evidence.");
        }
      });
    return () => {
      controller.abort();
      if (copyTimerRef.current) clearTimeout(copyTimerRef.current);
    };
  }, []);

  useEffect(() => {
    const sync = () => {
      const nearBottom = window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 60;
      if (nearBottom) {
        setActiveSec("audit");
        return;
      }
      let cur = "overview";
      for (const s of SECTIONS) {
        const el = document.getElementById(s.id);
        if (el && el.getBoundingClientRect().top <= 140) cur = s.id;
      }
      setActiveSec(cur);
    };
    sync();
    window.addEventListener("scroll", sync, { passive: true });
    return () => window.removeEventListener("scroll", sync);
  }, []);

  const copyText = async (key: string, value: string) => {
    try {
      await navigator.clipboard.writeText(value);
      setCopiedKey(key);
      if (copyTimerRef.current) clearTimeout(copyTimerRef.current);
      copyTimerRef.current = setTimeout(() => setCopiedKey((prev) => (prev === key ? null : prev)), 1600);
    } catch {
      // clipboard unavailable
    }
  };

  const checks = (audit?.checks || []).filter((c) => {
    if (filter === "all") return true;
    return PROBE_META[c.probe]?.group === filter;
  });

  return (
    <div className="mx-auto grid max-w-6xl grid-cols-1 gap-6 px-4 pb-20 pt-6 sm:px-6 lg:grid-cols-[190px_minmax(0,1fr)] lg:gap-10 lg:pt-10">
      {/* Minimal sticky rail */}
      <nav
        aria-label="On this page"
        className="flex flex-wrap justify-center gap-1 rounded-2xl border border-[var(--border)] bg-[var(--surface)]/85 p-1.5 backdrop-blur-sm lg:sticky lg:top-20 lg:flex-col lg:flex-nowrap lg:justify-start lg:self-start lg:rounded-2xl lg:border-0 lg:bg-transparent lg:p-0"
      >
        <div className="hidden lg:block px-3 pb-2 font-mono-code text-[10px] font-semibold uppercase tracking-widest text-[var(--muted)]">
          Documentation
        </div>
        {SECTIONS.map((s) => {
          const active = activeSec === s.id;
          return (
            <a
              key={s.id}
              href={`#${s.id}`}
              aria-current={active ? "location" : undefined}
              onClick={() => setActiveSec(s.id)}
              className={`whitespace-nowrap rounded-full lg:rounded-lg px-3 py-1.5 text-[13px] font-medium no-underline transition-colors lg:border-l-2 ${
                active
                  ? "bg-[var(--saffron-soft)] text-[var(--ink)] lg:border-[var(--saffron-bright)]"
                  : "text-[var(--muted)] hover:text-[var(--ink)] lg:border-transparent"
              }`}
            >
              {s.label}
            </a>
          );
        })}
      </nav>

      {/* Calm, airy content column */}
      <div className="min-w-0 flex flex-col gap-16">
        {/* 1. Overview */}
        <section id="overview" className="scroll-mt-24">
          <div className="flex flex-col items-start">
            <IndianFlourish className="mb-2 h-6 w-32 text-[#2b3158]/60 [body.high-contrast_&]:text-[#facc15] [body.high-contrast_&]:opacity-100" />
            <h1 className="font-serif-display m-0 text-[clamp(2rem,4vw,2.85rem)] font-normal leading-[1.08] tracking-[-0.025em] text-[var(--ink)]">
              Clean up messy text before Sarvam reads it aloud
            </h1>
            <p className="mt-3 max-w-2xl text-[0.98rem] text-[var(--muted)]">
              Raw AI voices read HTML tags, broken symbols, and awkward codes straight out loud. Bulbul Safe filters that out automatically so Indian-language audio sounds natural and reliable — no coding background needed to try it.
            </p>
            <p className="mt-2 max-w-2xl font-mono-code text-[11.5px] text-[var(--muted)]">
              Under the hood: unofficial Rust SDK, broadcast DSP stitcher, CI eval harness &amp; stdlib Python companion · 8 live Sarvam AI products.
            </p>
            <div className="mt-5 flex flex-wrap gap-2.5">
              <Link
                href="/demos/"
                className="btn-primary-pill inline-flex items-center gap-1.5 rounded-full px-5 py-2 text-sm font-medium no-underline"
              >
                <span>Try Raw OFF vs Guarded ON</span>
                <ArrowRight className="h-4 w-4" aria-hidden="true" />
              </Link>
              <Link
                href="/sandbox/"
                className="btn-secondary-pill rounded-full px-5 py-2 text-sm font-medium no-underline"
              >
                Open Sandbox
              </Link>
              <Link
                href="/"
                className="btn-secondary-pill rounded-full px-5 py-2 text-sm font-medium no-underline"
              >
                DrishtiBook Reader
              </Link>
            </div>
          </div>

          <div className="mt-9 grid grid-cols-1 gap-4 sm:grid-cols-3">
            {[
              {
                kicker: "Pre-Flight",
                title: "Sanitize & Normalize",
                body: "HTML/bracket stripping, Indic ZWNJ/ZWJ & math safety, INR/dates/OTP, danda chunking.",
                bg: "from-[#4f4bc0] via-[#3c50c6] to-[#283593]",
                orb1: "-top-10 -left-6 h-28 w-28 bg-[#9cb0ff]/55",
                orb2: "-bottom-10 -right-4 h-24 w-24 bg-[#ff9f70]/35",
                Icon: LotusEmblem,
              },
              {
                kicker: "Transport",
                title: "AIMD & Routing",
                body: "Max 4 in-flight, Retry-After backoff, 3-state circuit breaker, as-IN via bn-IN.",
                bg: "from-[#d86022] via-[#b84612] to-[#7e2b09]",
                orb1: "-top-10 -left-6 h-28 w-28 bg-[#ffba82]/55",
                orb2: "-bottom-10 -right-4 h-24 w-24 bg-[#ffd7a1]/30",
                Icon: WaveEmblem,
              },
              {
                kicker: "DSP & CI",
                title: "Loudness & Eval",
                body: "BS.1770-4 LUFS, 4x true-peak dBTP (beta 6.5), Hann crossfade, WER/CER & JUnit.",
                bg: "from-[#3f822f] via-[#2c661f] to-[#1a4212]",
                orb1: "-top-10 -left-6 h-28 w-28 bg-[#86efac]/45",
                orb2: "-bottom-10 -right-4 h-24 w-24 bg-[#fde047]/22",
                Icon: ShieldEmblem,
              },
            ].map(({ kicker, title, body, bg, orb1, orb2, Icon }) => (
              <div
                key={title}
                className="studio-card overflow-hidden rounded-2xl flex flex-col"
              >
                <div
                  className={`relative grid h-28 place-items-center overflow-hidden bg-gradient-to-br ${bg} text-white border-b border-transparent [body.high-contrast_&]:border-[var(--border)]`}
                >
                  <div className={`pillar-blur pointer-events-none absolute rounded-full blur-2xl ${orb1}`} aria-hidden="true" />
                  <div className={`pillar-blur pointer-events-none absolute rounded-full blur-2xl ${orb2}`} aria-hidden="true" />
                  <MandalaWatermark className="pointer-events-none absolute h-40 w-40 text-white/18" aria-hidden="true" />
                  <div className="pillar-grain pointer-events-none absolute inset-0" aria-hidden="true" />
                  <Icon className="relative z-10 h-10 w-10 drop-shadow-xs" aria-hidden="true" />
                </div>
                <div className="p-4">
                  <div className="font-mono-code text-[10px] font-semibold uppercase tracking-widest text-[var(--muted)]">
                    {kicker}
                  </div>
                  <h2 className="font-serif-display mt-1 mb-1 text-lg font-normal text-[var(--ink)]">
                    {title}
                  </h2>
                  <p className="m-0 text-xs leading-relaxed text-[var(--muted)]">{body}</p>
                </div>
              </div>
            ))}
          </div>
        </section>

        {/* 2. A/B Proof */}
        <section id="proof" className="scroll-mt-24">
          <div className="mb-5">
            <div className="inline-flex items-center gap-1.5 font-mono-code text-[11px] font-semibold uppercase tracking-widest text-[var(--saffron)]">
              <SparkleMark className="h-2.5 w-2.5" aria-hidden="true" />
              <span>Why Guard TTS</span>
            </div>
            <h2 className="font-serif-display mt-1 m-0 text-[1.85rem] font-normal tracking-[-0.02em] text-[var(--ink)]">
              Same input, measured directly
            </h2>
          </div>

          <div className="grid grid-cols-1 gap-5 md:grid-cols-[1.05fr_0.95fr]">
            <div className="relative overflow-hidden rounded-2xl border border-[var(--indigo-line)] bg-[var(--indigo-soft)] p-6 flex flex-col justify-between gap-5">
              <MughalArchBg className="pointer-events-none absolute inset-0 h-full w-full text-[var(--indigo)]/12" />
              <div className="relative flex flex-col gap-3">
                <span className="font-mono-code text-[10px] font-semibold uppercase tracking-wider text-[var(--indigo)]">
                  aparna_en_companion · live capture (BULBUL_V4_PRO_AUDIT.md)
                </span>
                <div className="rounded-xl border border-[var(--border)] bg-[#14151c] px-3.5 py-2.5 font-mono-code text-xs text-slate-100">
                  &lt;b&gt;Exam Tip:&lt;/b&gt; Water boils at 100&amp;deg;C. [YAWN]
                </div>
                <div className="rounded-xl border border-[var(--border)] border-l-[3px] border-l-[var(--err)] bg-[var(--surface)] p-3.5">
                  <div className="flex justify-between text-xs">
                    <span className="font-semibold text-[var(--ink)]">Raw API</span>
                    <span className="font-mono-code font-bold text-[var(--err)]">13.79 s</span>
                  </div>
                  <div className="mt-2 h-1.5 rounded-full bg-[var(--surface-muted)] overflow-hidden">
                    <div className="h-full w-full rounded-full bg-[var(--err)]" />
                  </div>
                  <div className="mt-1.5 font-mono-code text-[10px] text-[var(--muted)]">
                    prefix 20261225_63e73175
                  </div>
                </div>
                <div className="rounded-xl border border-[var(--border)] border-l-[3px] border-l-[var(--sage)] bg-[var(--surface)] p-3.5">
                  <div className="flex justify-between text-xs">
                    <span className="font-semibold text-[var(--ink)]">With bulbul-safe</span>
                    <span className="font-mono-code font-bold text-[var(--sage)]">3.89 s</span>
                  </div>
                  <div className="mt-2 h-1.5 rounded-full bg-[var(--surface-muted)] overflow-hidden">
                    <div className="h-full w-[28.2%] rounded-full bg-[var(--sage)]" />
                  </div>
                  <div className="mt-1.5 font-mono-code text-[10px] text-[var(--muted)]">
                    prefix 20261225_adaefd29 · raw clipped 0
                  </div>
                </div>
              </div>
              <div className="relative flex justify-between border-t border-[var(--indigo-line)] pt-3 font-mono-code text-[11px] text-[var(--indigo)]">
                <span>3.5x shorter</span>
                <span>224 Pro voices</span>
              </div>
            </div>

            <div className="flex flex-col justify-center divide-y divide-[var(--border)]">
              {[
                ["Markup readout", "HTML tags & unknown [BRACKET] cues speak aloud with warnings: []."],
                ["4 in-flight cap", "5 parallel calls return 4 HTTP 200 and 1 HTTP 429."],
                ["Hard PCM clipping", "loudness=2.5 on <shout> clipped 70 samples (peak=1.0)."],
                ["500-char limit", "501 Devanagari chars return 400; raw as-IN requires bn-IN routing."],
              ].map(([title, desc]) => (
                <div key={title} className="py-4 first:pt-1 last:pb-1">
                  <h3 className="m-0 text-sm font-semibold text-[var(--ink)]">{title}</h3>
                  <p className="mt-1 m-0 text-xs leading-relaxed text-[var(--muted)]">{desc}</p>
                </div>
              ))}
            </div>
          </div>
        </section>

        {/* 3. Quickstart */}
        <section id="quickstart" className="scroll-mt-24">
          <div className="mb-4 flex flex-wrap items-end justify-between gap-3">
            <div>
              <div className="inline-flex items-center gap-1.5 font-mono-code text-[11px] font-semibold uppercase tracking-widest text-[var(--saffron)]">
                <SparkleMark className="h-2.5 w-2.5" aria-hidden="true" />
                <span>Quickstart</span>
              </div>
              <h2 className="font-serif-display mt-1 m-0 text-[1.85rem] font-normal tracking-[-0.02em] text-[var(--ink)]">
                Rust, Python &amp; CLI
              </h2>
            </div>

            <div role="tablist" aria-label="SDK examples" className="flex gap-1 rounded-full border border-[var(--border)] bg-[var(--surface-muted)] p-1">
              {(Object.keys(CODE_TABS) as Array<keyof typeof CODE_TABS>).map((k) => {
                const active = codeTab === k;
                return (
                  <button
                    key={k}
                    id={`quickstart-tab-${k}`}
                    type="button"
                    role="tab"
                    aria-selected={active}
                    aria-controls="quickstart-panel"
                    onClick={() => setCodeTab(k)}
                    className={`relative rounded-full px-3.5 py-1 text-xs font-medium cursor-pointer transition-colors ${
                      active
                        ? "text-[var(--ink)] [body.high-contrast_&]:text-black"
                        : "text-[var(--muted)] hover:text-[var(--ink)]"
                    }`}
                  >
                    {active && (
                      <motion.span
                        layoutId="code-tab"
                        transition={{ type: "spring", stiffness: 450, damping: 36 }}
                        className="absolute inset-0 rounded-full bg-[var(--surface)] border border-[var(--border)] [body.high-contrast_&]:bg-[#facc15] [body.high-contrast_&]:border-[#facc15]"
                        aria-hidden="true"
                      />
                    )}
                    <span className="relative z-10">{CODE_TABS[k].label}</span>
                  </button>
                );
              })}
            </div>
          </div>

          <div
            id="quickstart-panel"
            role="tabpanel"
            aria-labelledby={`quickstart-tab-${codeTab}`}
            className="overflow-hidden rounded-2xl border border-[#26293d] border-t-2 border-t-[#ffb086] bg-[#12141e] text-slate-100"
          >
            <div className="flex items-center justify-between gap-2 border-b border-[#26293d] bg-[#181a26] px-4 py-2.5 font-mono-code text-xs text-slate-300">
              <span>{CODE_TABS[codeTab].header}</span>
              <button
                type="button"
                onClick={() => copyText("code", CODE_TABS[codeTab].code)}
                className="inline-flex items-center gap-1.5 rounded-full border border-white/20 bg-white/10 px-3 py-1 font-sans text-xs font-medium text-white hover:bg-white/20 cursor-pointer"
              >
                {copiedKey === "code" ? <Check className="h-3.5 w-3.5 text-emerald-300" aria-hidden="true" /> : <Copy className="h-3.5 w-3.5" aria-hidden="true" />}
                <span>{copiedKey === "code" ? "Copied" : "Copy"}</span>
              </button>
            </div>
            <pre
              key={codeTab}
              tabIndex={0}
              className="m-0 overflow-x-auto p-5 font-mono-code text-[12.5px] leading-[1.68]"
            >
              <code>{CODE_TABS[codeTab].code}</code>
            </pre>
          </div>
          <p className="mt-2.5 text-xs text-[var(--muted)]">
            Python computes ungated K-weighted LUFS and supports incremental <code className="font-mono-code">/stream</code> callbacks (<code className="font-mono-code">on_chunk</code>); full BS.1770-4 gated DSP, 4x true-peak dBTP, edge trimming, zero-crossing alignment, and TPDF dithering run in Rust.
          </p>
        </section>

        {/* 4. Compact expandable 10-Probe Audit list */}
        <section id="audit" className="scroll-mt-24">
          <div className="mb-4 flex flex-wrap items-end justify-between gap-3">
            <div>
              <div className="inline-flex items-center gap-1.5 font-mono-code text-[11px] font-semibold uppercase tracking-widest text-[var(--saffron)]">
                <SparkleMark className="h-2.5 w-2.5" aria-hidden="true" />
                <span>Live Evidence</span>
              </div>
              <h2 className="font-serif-display mt-1 m-0 text-[1.85rem] font-normal tracking-[-0.02em] text-[var(--ink)]">
                10-Probe Pre-GA Audit
              </h2>
            </div>

            <div className="flex flex-wrap gap-1.5" role="group" aria-label="Filter probes">
              {([
                ["all", "All (10)"],
                ["guard", "Bugs"],
                ["limits", "Limits"],
                ["routing", "Routing"],
              ] as const).map(([key, label]) => (
                <button
                  key={key}
                  type="button"
                  aria-pressed={filter === key}
                  onClick={() => setFilter(key)}
                  className={`rounded-full border px-3 py-1 text-xs font-medium cursor-pointer transition-colors ${
                    filter === key
                      ? "bg-[var(--indigo-soft)] border-[var(--indigo-line)] text-[var(--indigo)]"
                      : "border-[var(--border)] text-[var(--muted)] hover:text-[var(--ink)]"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          <div className="studio-card overflow-hidden rounded-2xl divide-y divide-[var(--border)]">
            {checks.map((item) => {
              const meta = PROBE_META[item.probe];
              const isOpen = openProbe === item.probe;
              const reqIds = collectRequestIds(item);
              return (
                <div key={item.probe}>
                  <button
                    id={`probe-btn-${item.probe}`}
                    type="button"
                    aria-expanded={isOpen}
                    aria-controls={`probe-panel-${item.probe}`}
                    onClick={() => setOpenProbe(isOpen ? null : item.probe)}
                    className="flex w-full items-center justify-between gap-3 px-4 py-3.5 text-left hover:bg-[var(--surface-muted)]/60 cursor-pointer transition-colors"
                  >
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="font-mono-code text-xs font-semibold text-[var(--ink)]">
                          {item.probe}
                        </span>
                        <span className="hidden sm:inline text-xs text-[var(--muted)]">
                          {meta?.title}
                        </span>
                      </div>
                    </div>
                    <div className="flex items-center gap-2 shrink-0">
                      <span className="font-mono-code text-[10px] text-[var(--muted)]">
                        {reqIds.length} ID{reqIds.length === 1 ? "" : "s"}
                      </span>
                      <ChevronDown
                        className={`h-4 w-4 text-[var(--muted)] transition-transform ${isOpen ? "rotate-180" : ""}`}
                        aria-hidden="true"
                      />
                    </div>
                  </button>

                  <AnimatePresence initial={false}>
                    {isOpen && (
                      <motion.div
                        id={`probe-panel-${item.probe}`}
                        role="region"
                        aria-labelledby={`probe-btn-${item.probe}`}
                        initial={{ height: 0, opacity: 0 }}
                        animate={{ height: "auto", opacity: 1 }}
                        exit={{ height: 0, opacity: 0 }}
                        transition={{ duration: 0.18 }}
                        className="overflow-hidden"
                      >
                        <div className="border-t border-[var(--border)] bg-[var(--surface-prose)] px-4 py-3.5 text-xs">
                          <p className="m-0 text-[var(--ink-secondary)]">{meta?.summary}</p>
                          <p className="mt-1 m-0 text-[var(--muted)]">
                            <strong className="text-[var(--ink)]">Guard:</strong> {meta?.guard}
                          </p>
                          <div className="mt-2.5 flex flex-wrap gap-2">
                            <Link
                              href="/demos/"
                              className="inline-flex items-center gap-1 rounded-full border border-[var(--indigo-line)] bg-[var(--indigo-soft)] px-2.5 py-0.5 text-[10px] font-medium text-[var(--indigo)] no-underline hover:opacity-85"
                            >
                              <span>Try live in Demos</span>
                              <ArrowRight className="h-2.5 w-2.5" aria-hidden="true" />
                            </Link>
                            <Link
                              href="/sandbox/"
                              className="inline-flex items-center gap-1 rounded-full border border-[var(--border)] bg-[var(--surface)] px-2.5 py-0.5 text-[10px] font-medium text-[var(--ink-secondary)] no-underline hover:bg-[var(--surface-muted)]"
                            >
                              <span>Test in Sandbox</span>
                            </Link>
                          </div>
                          {reqIds.length > 0 && (
                            <div className="mt-3 flex flex-col gap-1.5">
                              {reqIds.map((id) => (
                                <div
                                  key={id}
                                  className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-[var(--border)] bg-[var(--surface)] px-2.5 py-1.5"
                                >
                                  <span className="font-mono-code text-[11px] text-[var(--indigo)] break-all">
                                    {id}
                                  </span>
                                  <button
                                    type="button"
                                    onClick={() => copyText(id, id)}
                                    aria-label={`Copy request ID ${id}`}
                                    className="inline-flex items-center gap-1 rounded-full border border-[var(--border)] px-2 py-0.5 text-[10px] font-medium text-[var(--ink)] hover:bg-[var(--surface-muted)] cursor-pointer"
                                  >
                                    {copiedKey === id ? "Copied" : "Copy"}
                                  </button>
                                </div>
                              ))}
                            </div>
                          )}
                        </div>
                      </motion.div>
                    )}
                  </AnimatePresence>
                </div>
              );
            })}
            {!audit && !auditError && (
              <div className="px-4 py-6 text-center text-xs text-[var(--muted)]">
                Loading audit-evidence.json...
              </div>
            )}
            {!audit && auditError && (
              <div role="alert" className="px-4 py-6 text-center text-xs text-[var(--err)]">
                Could not load audit-evidence.json: {auditError}
              </div>
            )}
          </div>
        </section>
      </div>
    </div>
  );
}
