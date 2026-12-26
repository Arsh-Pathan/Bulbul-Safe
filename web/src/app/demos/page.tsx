"use client";

import React, { useEffect, useRef, useState } from "react";
import Link from "next/link";
import { motion } from "framer-motion";
import {
  ArrowRight,
  Check,
  Copy,
  ShieldCheck,
  ShieldOff,
  Sparkles,
} from "lucide-react";
import { IndianFlourish, SparkleMark } from "@/components/Icons";
import { useTheme } from "@/components/ThemeContext";
import {
  b64ToBlobUrl,
  NarrateResponse,
  parseJsonSafe,
  SandboxResponse,
} from "@/lib/api";

interface DemoScenario {
  id: string;
  kicker: string;
  title: string;
  summary: string;
  lang: string;
  loudness: number;
  maxChars: number;
  command: string;
  accent: string;
  input: string;
}

const SCENARIOS: DemoScenario[] = [
  {
    id: "upi",
    kicker: "Finance · Ledger",
    title: "UPI & Finance Alerts",
    summary: "Expands INR lakh/crore, dates, OTP digits & URLs while leaving RS232 untouched.",
    lang: "en-IN",
    loudness: 1.0,
    maxChars: 440,
    command: "cargo run --example upi_finance_alerts",
    accent: "from-[#4f4bc0] via-[#3c50c6] to-[#283593]",
    input:
      "<b>Alert:</b> Dr. Rao sent ₹1,25,000.50 on 14/08/2026 via https://upi.example.com/tx?id=99. OTP is 482910. RS232 port ok.",
  },
  {
    id: "agent",
    kicker: "LLM · Streaming",
    title: "Voice Agent & Dev Mentor",
    summary: "Strips Markdown, code fences & escaped tag injections while keeping math intact.",
    lang: "en-IN",
    loudness: 1.0,
    maxChars: 180,
    command: "cargo run --example voice_agent_guard",
    accent: "from-[#d86022] via-[#b84612] to-[#7e2b09]",
    input:
      "### Quick Answer\n**Check** retries! &lt;angry &gt;Never ignore 429s.&lt;/angry &gt;\n```rust\nfn retry(){}\n```\nIn bulbul:v4-pro, if x<b and y=1> ok is math. [YAWN] [CHUCKLE]",
  },
  {
    id: "care",
    kicker: "Health · Elder Care",
    title: "Health & Elder Care",
    summary: "Handles clinic abbreviations, dosages, HTML tags, follow-up dates & gentle tone.",
    lang: "en-IN",
    loudness: 1.0,
    maxChars: 440,
    command: "cargo run --example prescription_care_voice",
    accent: "from-[#3f822f] via-[#2c661f] to-[#1a4212]",
    input:
      "<b>Morning Dose:</b> Dr. Mehta advised Metformin 500mg after breakfast. Fasting sugar 112 mg/dl, HbA1c 6.4%. Follow-up on 03/01/2027. [SIGH]",
  },
  {
    id: "story",
    kicker: "Audio · DSP",
    title: "Story & Podcast Master",
    summary: "Indic grapheme-safe danda chunking, emotion carry & -16 LUFS Hann crossfade.",
    lang: "hi-IN",
    loudness: 1.0,
    maxChars: 140,
    command: "cargo run --example story_podcast_master",
    accent: "from-[#6b4298] via-[#4c3485] to-[#2e2063]",
    input:
      "<whisper>जुलाई की उस रात कोंकण रेलवे की खिड़की पर बारिश की बूँदें बज रही थीं। दादाजी ने पुराना रेडियो खोला।</whisper>\n<excited>अचानक बिजली चमकी!</excited> [CHUCKLE]",
  },
  {
    id: "assamese",
    kicker: "Routing · Clipping",
    title: "Assamese & Loudness Guard",
    summary: "Raw as-IN fails HTTP 400. Guarded mode routes via bn-IN and clamps loudness 2.5 to 1.5.",
    lang: "as-IN",
    loudness: 2.5,
    maxChars: 440,
    command: "cargo run --example multilingual_router",
    accent: "from-[#b4432a] via-[#8f2e19] to-[#631c0e]",
    input:
      "সন্ধিয়া ব্ৰহ্মপুত্ৰৰ পাৰত যেতিয়া ৰঙা বেলিটো ডুবিবলৈ ধৰে, তেতিয়া দূৰৰ বিহুগীত বতাহত ভাঁহি আহে।",
  },
  {
    id: "stem",
    kicker: "Education · OCR",
    title: "Textbook OCR & STEM",
    summary: "Turns HTML exam notes, degree signs & formulas into natural spoken narration.",
    lang: "en-IN",
    loudness: 1.0,
    maxChars: 440,
    command: "cargo run --example drishtibook",
    accent: "from-[#1d6f7a] via-[#175561] to-[#103942]",
    input:
      "<b>Exam Tip:</b> Water boils at 100&deg;C. [YAWN] Kinetic energy is KE = 1/2 mv^2, so doubling speed gives ≥ 4× energy.",
  },
];

interface PrismAnalysis {
  domain: string;
  domain_confidence: number;
  needs_stem_prob: number;
  hazard_level: number;
  recommended_speaker: string;
}

export default function DemosPage() {
  const { authHeaders } = useTheme();
  const [activeId, setActiveId] = useState(SCENARIOS[0].id);
  const [sandbox, setSandbox] = useState<SandboxResponse | null>(null);
  const [sandboxError, setSandboxError] = useState("");
  const [copiedCmd, setCopiedCmd] = useState(false);

  const [prismLoading, setPrismLoading] = useState(false);
  const [prism, setPrism] = useState<PrismAnalysis | null>(null);
  const [prismError, setPrismError] = useState("");

  const [rawLoading, setRawLoading] = useState(false);
  const [rawRes, setRawRes] = useState<NarrateResponse | null>(null);
  const [rawError, setRawError] = useState("");
  const [rawUrl, setRawUrl] = useState<string | null>(null);

  const [safeLoading, setSafeLoading] = useState(false);
  const [safeRes, setSafeRes] = useState<NarrateResponse | null>(null);
  const [safeError, setSafeError] = useState("");
  const [safeUrl, setSafeUrl] = useState<string | null>(null);

  const rawUrlRef = useRef<string | null>(null);
  const safeUrlRef = useRef<string | null>(null);

  const scenario = SCENARIOS.find((s) => s.id === activeId) || SCENARIOS[0];

  useEffect(() => {
    return () => {
      if (rawUrlRef.current) URL.revokeObjectURL(rawUrlRef.current);
      if (safeUrlRef.current) URL.revokeObjectURL(safeUrlRef.current);
    };
  }, []);

  useEffect(() => {
    setPrism(null);
    setPrismError("");
    setRawRes(null);
    setRawError("");
    setSafeRes(null);
    setSafeError("");
    if (rawUrlRef.current) {
      URL.revokeObjectURL(rawUrlRef.current);
      rawUrlRef.current = null;
      setRawUrl(null);
    }
    if (safeUrlRef.current) {
      URL.revokeObjectURL(safeUrlRef.current);
      safeUrlRef.current = null;
      setSafeUrl(null);
    }

    const controller = new AbortController();
    fetch("/api/sandbox", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        text: scenario.input,
        max_chars: scenario.maxChars,
        normalize_indic: true,
        normalize_textbook: true,
        carry_emotion: true,
      }),
      signal: controller.signal,
    })
      .then(async (res) => {
        const json = await parseJsonSafe<SandboxResponse>(res);
        if (controller.signal.aborted) return;
        if (!res.ok || !json.ok) {
          setSandboxError(json.error || `HTTP ${res.status}`);
          return;
        }
        setSandboxError("");
        setSandbox(json);
      })
      .catch((err) => {
        if ((err as Error).name !== "AbortError") {
          setSandboxError((err as Error).message);
        }
      });

    return () => controller.abort();
  }, [scenario]);

  const copyCommand = async () => {
    try {
      await navigator.clipboard.writeText(scenario.command);
      setCopiedCmd(true);
      setTimeout(() => setCopiedCmd(false), 1600);
    } catch {
      // clipboard unavailable
    }
  };

  const runPrism = async () => {
    setPrismLoading(true);
    setPrismError("");
    try {
      const res = await fetch("/api/prism-analyze", {
        method: "POST",
        headers: authHeaders(),
        body: JSON.stringify({
          text: scenario.input,
          language_code: scenario.lang,
        }),
      });
      const json = await parseJsonSafe<{
        ok: boolean;
        error?: string;
        analysis?: PrismAnalysis;
      }>(res);
      if (!res.ok || !json.ok || !json.analysis) {
        setPrismError(json.error || `HTTP ${res.status}`);
        return;
      }
      setPrism(json.analysis);
    } catch (err) {
      setPrismError((err as Error).message);
    } finally {
      setPrismLoading(false);
    }
  };

  const runNarrate = async (bulbulSafe: boolean) => {
    if (bulbulSafe) {
      setSafeLoading(true);
      setSafeError("");
    } else {
      setRawLoading(true);
      setRawError("");
    }
    try {
      const res = await fetch("/api/narrate", {
        method: "POST",
        headers: authHeaders(),
        body: JSON.stringify({
          text: scenario.input,
          source_lang: scenario.lang,
          target_lang: scenario.lang,
          speaker: bulbulSafe ? prism?.recommended_speaker || null : null,
          pace: 1.0,
          loudness: scenario.loudness,
          translate: false,
          normalize_textbook: true,
          translation_style: "formal",
          bulbul_safe: bulbulSafe,
        }),
      });
      const json = await parseJsonSafe<NarrateResponse>(res);
      if (!res.ok || !json.ok || !json.audio_base64) {
        const msg = json.error || `HTTP ${res.status}`;
        if (bulbulSafe) setSafeError(msg);
        else setRawError(msg);
        return;
      }
      const nextUrl = b64ToBlobUrl(
        json.audio_base64,
        json.mime_type || "audio/wav"
      );
      if (bulbulSafe) {
        if (safeUrlRef.current) URL.revokeObjectURL(safeUrlRef.current);
        safeUrlRef.current = nextUrl;
        setSafeUrl(nextUrl);
        setSafeRes(json);
      } else {
        if (rawUrlRef.current) URL.revokeObjectURL(rawUrlRef.current);
        rawUrlRef.current = nextUrl;
        setRawUrl(nextUrl);
        setRawRes(json);
      }
    } catch (err) {
      const msg = (err as Error).message;
      if (bulbulSafe) setSafeError(msg);
      else setRawError(msg);
    } finally {
      if (bulbulSafe) setSafeLoading(false);
      else setRawLoading(false);
    }
  };

  const san = sandbox?.sanitized;
  const chunks = sandbox?.chunks || [];
  const safeClipped =
    safeRes?.clipping?.raw_clipped_samples ??
    safeRes?.clipping?.clipped_samples ??
    0;
  const rawClipped =
    rawRes?.clipping?.raw_clipped_samples ??
    rawRes?.clipping?.clipped_samples ??
    0;

  return (
    <div className="mx-auto max-w-6xl px-4 pb-20 pt-6 sm:px-6 sm:pt-10">
      <motion.div
        initial={{ opacity: 0, y: 12 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ duration: 0.3 }}
        className="flex flex-col items-center text-center"
      >
        <IndianFlourish className="mb-2 h-6 w-36 text-[#2b3158]/60 [body.high-contrast_&]:text-[#facc15] [body.high-contrast_&]:opacity-100" />
        <h1 className="font-serif-display m-0 text-[clamp(2rem,4vw,2.9rem)] font-normal leading-[1.08] tracking-[-0.025em] text-[var(--ink)]">
          Built on Bulbul Safe
        </h1>
        <p className="mt-2.5 max-w-2xl text-sm sm:text-[0.96rem] text-[var(--muted)]">
          Compare raw <code className="font-mono-code text-xs text-[var(--indigo)]">bulbul:v4-pro</code> against guarded synthesis across 6 real Indian-language workloads — plus 10 runnable Rust &amp; Python examples in the repo.
        </p>
      </motion.div>

      {/* Scenario Selector Grid */}
      <div
        role="group"
        aria-label="Demo scenarios"
        className="mt-8 grid grid-cols-1 gap-3.5 sm:grid-cols-2 lg:grid-cols-3"
      >
        {SCENARIOS.map((s) => {
          const active = s.id === scenario.id;
          return (
            <button
              key={s.id}
              type="button"
              aria-pressed={active}
              onClick={() => setActiveId(s.id)}
              className={`studio-card group relative overflow-hidden rounded-2xl p-4 text-left cursor-pointer transition-all ${
                active
                  ? "border-[var(--indigo)] ring-1 ring-[var(--indigo)]/35 [body.high-contrast_&]:border-[#facc15]"
                  : "hover:border-[var(--border-strong)]"
              }`}
            >
              <div
                className={`absolute inset-x-0 top-0 h-1.5 bg-gradient-to-r ${s.accent} ${
                  active ? "opacity-100" : "opacity-55 group-hover:opacity-85"
                }`}
                aria-hidden="true"
              />
              <div className="pt-1 flex items-center justify-between gap-2">
                <span className="font-mono-code text-[10px] font-semibold uppercase tracking-widest text-[var(--muted)]">
                  {s.kicker}
                </span>
                <span className="font-mono-code text-[10px] rounded-full border border-[var(--border)] bg-[var(--surface-muted)] px-2 py-0.5 text-[var(--ink-secondary)]">
                  {s.lang}
                </span>
              </div>
              <h2 className="font-serif-display mt-1.5 mb-1 text-lg font-normal text-[var(--ink)]">
                {s.title}
              </h2>
              <p className="m-0 text-xs leading-relaxed text-[var(--muted)]">
                {s.summary}
              </p>
            </button>
          );
        })}
      </div>

      {/* Live Workbench */}
      <motion.section
        key={scenario.id}
        initial={{ opacity: 0, y: 10 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ duration: 0.22 }}
        aria-label="Active demo workbench"
        className="studio-card mt-6 overflow-hidden rounded-3xl"
      >
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)] bg-[var(--surface-muted)]/60 px-5 py-3.5 sm:px-7">
          <div className="flex items-center gap-2">
            <SparkleMark className="h-3 w-3 text-[var(--saffron)]" />
            <span className="text-sm font-semibold text-[var(--ink)]">
              {scenario.title}
            </span>
          </div>

          <div className="flex items-center gap-2 rounded-full border border-[var(--border)] bg-[var(--surface)] px-3 py-1">
            <code className="font-mono-code text-[11px] text-[var(--indigo)]">
              {scenario.command}
            </code>
            <button
              type="button"
              onClick={copyCommand}
              aria-label="Copy example command"
              className="inline-flex items-center gap-1 rounded-full border border-[var(--border)] px-2 py-0.5 text-[10px] font-medium text-[var(--ink)] hover:bg-[var(--surface-muted)] cursor-pointer"
            >
              {copiedCmd ? (
                <Check className="h-3 w-3 text-[var(--sage)]" />
              ) : (
                <Copy className="h-3 w-3" />
              )}
              <span>{copiedCmd ? "Copied" : "Copy"}</span>
            </button>
          </div>
        </div>

        <div className="grid grid-cols-1 lg:grid-cols-2">
          {/* Left: Offline Rust Pre-Flight */}
          <div className="flex flex-col gap-4 border-b border-[var(--border)] p-5 sm:p-7 lg:border-b-0 lg:border-r">
            <div>
              <div className="mb-1.5 flex items-center justify-between text-xs">
                <span className="font-semibold text-[var(--ink-secondary)]">
                  Raw input (sent if bulbul-safe OFF)
                </span>
                <span className="font-mono-code text-[var(--muted)]">
                  loudness {scenario.loudness.toFixed(1)}
                </span>
              </div>
              <pre className="m-0 overflow-x-auto whitespace-pre-wrap break-words rounded-2xl border border-[var(--border)] bg-[#14151c] p-4 font-mono-code text-xs leading-relaxed text-slate-100">
                {scenario.input}
              </pre>
            </div>

            <div>
              <div className="mb-1.5 flex items-center justify-between text-xs">
                <span className="font-semibold text-[var(--ink-secondary)]">
                  Guarded output (Rust /api/sandbox)
                </span>
                <span className="font-mono-code text-[var(--muted)]">
                  {san?.char_count ?? 0} chars · {chunks.length} chunk
                  {chunks.length === 1 ? "" : "s"}
                </span>
              </div>
              <div className="min-h-[84px] whitespace-pre-wrap break-words rounded-2xl border border-[var(--sage-line)] bg-[var(--sage-soft)]/50 p-4 font-mono-code text-xs leading-relaxed text-[var(--ink)]">
                {sandboxError ? (
                  <span className="text-[var(--err)]">{sandboxError}</span>
                ) : (
                  san?.text || "Running Rust sanitizer..."
                )}
              </div>
            </div>

            <div>
              <div className="mb-2 text-xs font-medium text-[var(--muted)]">
                Pre-flight guards applied
              </div>
              <div className="flex flex-wrap gap-1.5">
                {san && san.events.length > 0 ? (
                  san.events.map((ev) => (
                    <span
                      key={ev.rule_id}
                      className="rounded-full border border-[var(--indigo-line)] bg-[var(--indigo-soft)] px-2.5 py-0.5 font-mono-code text-[11px] text-[var(--indigo)]"
                    >
                      {ev.rule_id} ×{ev.count}
                    </span>
                  ))
                ) : (
                  <span className="text-xs text-[var(--muted)]">
                    Clean input — route &amp; loudness guards still apply on send.
                  </span>
                )}
              </div>
            </div>
          </div>

          {/* Right: Live Prism + Raw vs Guarded Audio A/B */}
          <div className="flex flex-col gap-4 p-5 sm:p-7">
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                disabled={prismLoading}
                onClick={runPrism}
                className="btn-secondary-pill inline-flex items-center gap-1.5 rounded-full px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-55"
              >
                <Sparkles className="h-3.5 w-3.5" aria-hidden="true" />
                <span>
                  {prismLoading ? "Analyzing..." : "Run Sarvam Prism"}
                </span>
              </button>
              <button
                type="button"
                disabled={rawLoading}
                onClick={() => runNarrate(false)}
                className="inline-flex items-center gap-1.5 rounded-full border border-[var(--err-line)] bg-[var(--err-soft)] px-3.5 py-2 text-xs font-semibold text-[var(--err)] cursor-pointer disabled:opacity-55"
              >
                <ShieldOff className="h-3.5 w-3.5" aria-hidden="true" />
                <span>{rawLoading ? "Calling..." : "Test Raw API (OFF)"}</span>
              </button>
              <button
                type="button"
                disabled={safeLoading}
                onClick={() => runNarrate(true)}
                className="btn-primary-pill inline-flex items-center gap-1.5 rounded-full px-4 py-2 text-xs font-medium cursor-pointer disabled:opacity-55"
              >
                <ShieldCheck className="h-3.5 w-3.5" aria-hidden="true" />
                <span>{safeLoading ? "Synthesizing..." : "Test Guarded (ON)"}</span>
              </button>
            </div>

            {prismError && (
              <div
                role="alert"
                className="rounded-xl border border-[var(--err-line)] bg-[var(--err-soft)] px-3.5 py-2.5 text-xs text-[var(--err)]"
              >
                {prismError}
              </div>
            )}

            {prism && (
              <div className="rounded-xl border border-[var(--indigo-line)] bg-[var(--indigo-soft)] px-3.5 py-2.5 font-mono-code text-[11px] text-[var(--indigo)]">
                Sarvam Prism: domain={prism.domain} (
                {Math.round(prism.domain_confidence * 100)}%) · STEM=
                {Math.round(prism.needs_stem_prob * 100)}% · hazard=
                {prism.hazard_level}/2 · speaker={prism.recommended_speaker}
              </div>
            )}

            {/* Raw A/B slot */}
            <div className="rounded-2xl border border-[var(--border)] border-l-[3px] border-l-[var(--err)] bg-[var(--surface-prose)] p-4">
              <div className="mb-2 flex items-center justify-between text-xs">
                <span className="font-semibold text-[var(--ink)]">
                  Raw API (bulbul-safe OFF)
                </span>
                {rawRes?.clipping && (
                  <span className="font-mono-code text-[11px] text-[var(--err)]">
                    {rawRes.clipping.duration_sec}s · clipped {rawClipped}
                  </span>
                )}
              </div>
              {rawError ? (
                <p className="m-0 break-words font-mono-code text-xs text-[var(--err)]">
                  {rawError}
                </p>
              ) : rawUrl ? (
                <audio controls src={rawUrl} className="w-full" />
              ) : (
                <p className="m-0 text-xs text-[var(--muted)]">
                  Click &ldquo;Test Raw API (OFF)&rdquo; to hit{" "}
                  <code className="font-mono-code">/text-to-speech</code>{" "}
                  directly with no guards.
                </p>
              )}
              {rawRes?.request_ids?.[0] && (
                <div className="mt-2 font-mono-code text-[10px] text-[var(--muted)] break-all">
                  req {rawRes.request_ids[0]}
                </div>
              )}
            </div>

            {/* Guarded A/B slot */}
            <div className="rounded-2xl border border-[var(--border)] border-l-[3px] border-l-[var(--sage)] bg-[var(--surface-prose)] p-4">
              <div className="mb-2 flex items-center justify-between text-xs">
                <span className="font-semibold text-[var(--ink)]">
                  Guarded (bulbul-safe ON)
                </span>
                {safeRes?.clipping && (
                  <span className="font-mono-code text-[11px] text-[var(--sage)]">
                    {safeRes.clipping.duration_sec}s · raw clipped {safeClipped}
                  </span>
                )}
              </div>
              {safeError ? (
                <p className="m-0 break-words font-mono-code text-xs text-[var(--err)]">
                  {safeError}
                </p>
              ) : safeUrl ? (
                <audio controls src={safeUrl} className="w-full" />
              ) : (
                <p className="m-0 text-xs text-[var(--muted)]">
                  Click &ldquo;Test Guarded (ON)&rdquo; to run sanitization,
                  routing, chunking, and loudness guards.
                </p>
              )}
              {safeRes?.request_ids?.[0] && (
                <div className="mt-2 font-mono-code text-[10px] text-[var(--muted)] break-all">
                  req {safeRes.request_ids[0]}
                </div>
              )}
            </div>
          </div>
        </div>
      </motion.section>

      {/* Companion Python & CI Callout */}
      <div className="mt-8 grid grid-cols-1 gap-4 md:grid-cols-2">
        <div className="studio-card rounded-2xl p-5">
          <div className="font-mono-code text-[10px] font-semibold uppercase tracking-widest text-[var(--saffron)]">
            CI Regression Gate
          </div>
          <h3 className="font-serif-display mt-1 mb-1.5 text-xl font-normal text-[var(--ink)]">
            Zero-key audio QA in GitHub Actions
          </h3>
          <p className="m-0 text-xs leading-relaxed text-[var(--muted)]">
            Run <code className="font-mono-code text-[var(--indigo)]">cargo run --example ci_eval_gate</code> to inspect WER/CER, Modified Z-score duration anomalies, repetition loops, and JUnit XML output.
          </p>
        </div>
        <div className="studio-card rounded-2xl p-5 flex flex-col justify-between gap-3">
          <div>
            <div className="font-mono-code text-[10px] font-semibold uppercase tracking-widest text-[var(--saffron)]">
              Python Companion · Stdlib Only
            </div>
            <h3 className="font-serif-display mt-1 mb-1.5 text-xl font-normal text-[var(--ink)]">
              Drop-in scripts with zero pip installs
            </h3>
            <p className="m-0 text-xs leading-relaxed text-[var(--muted)]">
              Try <code className="font-mono-code text-[var(--indigo)]">python sdk/python/examples/voice_agent_quickstart.py</code> or <code className="font-mono-code text-[var(--indigo)]">batch_upi_alerts.py</code>.
            </p>
          </div>
          <div className="flex flex-wrap gap-2">
            <Link
              href="/docs/"
              className="btn-secondary-pill inline-flex items-center gap-1 rounded-full px-3.5 py-1.5 text-xs font-medium no-underline"
            >
              <span>SDK Docs</span>
              <ArrowRight className="h-3.5 w-3.5" aria-hidden="true" />
            </Link>
            <Link
              href="/"
              className="btn-secondary-pill rounded-full px-3.5 py-1.5 text-xs font-medium no-underline"
            >
              DrishtiBook Reader
            </Link>
          </div>
        </div>
      </div>
    </div>
  );
}
