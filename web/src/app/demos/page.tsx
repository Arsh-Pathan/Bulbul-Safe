"use client";

import React, { useEffect, useRef, useState } from "react";
import Link from "next/link";
import { motion } from "framer-motion";
import {
  ArrowRight,
  Check,
  Copy,
  Play,
  RotateCcw,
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
  speaker: string;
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
    summary: "Expands INR lakh/crore, SBI IFSC, dates & OTP digits while leaving RS232 untouched.",
    lang: "en-IN",
    speaker: "shubh_en_numbers",
    loudness: 1.0,
    maxChars: 440,
    command: "cargo run --example upi_finance_alerts",
    accent: "from-[#4f4bc0] via-[#3c50c6] to-[#283593]",
    input:
      "<b>SBI UPI Alert:</b> ₹1,25,000.50 paid to Meera Kirana on 14/08/2026 via SBIN0001234 (https://sbi.example/tx?id=48&ok=1). OTP 482910. RS232 ok.",
  },
  {
    id: "agent",
    kicker: "LLM · Streaming",
    title: "Voice Agent & Dev Mentor",
    summary: "Neutralizes Markdown, backticks & escaped/obfuscated tags while keeping C++ math intact.",
    lang: "en-IN",
    speaker: "dev_en_conversational",
    loudness: 1.0,
    maxChars: 180,
    command: "cargo run --example voice_agent_guard",
    accent: "from-[#d86022] via-[#b84612] to-[#7e2b09]",
    input:
      "### Retry Fix\n**Check** `429`! &lt;an**gry**&gt;Never drop Retry-After.&lt;/angry&gt; &lsqb;LAUGH&rsqb;\n```rust\nlet wait = 2;\n```\nIf x<b && y=1>, keep vector<int> & a || b. [YAWN]",
  },
  {
    id: "care",
    kicker: "Health · Elder Care",
    title: "Health & Elder Care",
    summary: "Handles clinic abbreviations, dosages, HTML tags, follow-up dates & gentle tone.",
    lang: "en-IN",
    speaker: "ritu_en_medical",
    loudness: 1.0,
    maxChars: 440,
    command: "cargo run --example prescription_care_voice",
    accent: "from-[#3f822f] via-[#2c661f] to-[#1a4212]",
    input:
      "<b>Morning Dose:</b> Dr. Iyer advised Telmisartan 40 mg and Metformin 500 mg after breakfast. BP 124/80, HbA1c 6.4%. Follow-up on 03/01/2027. [SIGH]",
  },
  {
    id: "story",
    kicker: "Audio · DSP",
    title: "Story & Podcast Master",
    summary: "Varanasi dawn narration with danda chunking, <whisper> carry & -16 LUFS Hann crossfade.",
    lang: "hi-IN",
    speaker: "roopa_hi_narration",
    loudness: 1.0,
    maxChars: 140,
    command: "cargo run --example story_podcast_master",
    accent: "from-[#6b4298] via-[#4c3485] to-[#2e2063]",
    input:
      "<whisper>सुबह की पहली किरण के साथ वाराणसी के दशाश्वमेध घाट पर कोहरा धीरे-धीरे छँटने लगा। दूर मंदिर से शंख की मधुर ध्वनि गूँज उठी।</whisper>\n<excited>नाविक ने चप्पू उठाया!</excited> [CHUCKLE]",
  },
  {
    id: "assamese",
    kicker: "Routing · Clipping",
    title: "Assamese & Loudness Guard",
    summary: "Raw as-IN fails HTTP 400. Guarded mode routes Guwahati ferry text via bn-IN and clamps 2.5 to 1.5.",
    lang: "as-IN",
    speaker: "kangkana_as_conversational",
    loudness: 2.5,
    maxChars: 440,
    command: "cargo run --example multilingual_router",
    accent: "from-[#b4432a] via-[#8f2e19] to-[#631c0e]",
    input:
      "গুৱাহাটীৰ ব্ৰহ্মপুত্ৰ পাৰৰ ফেৰী ঘাটত পুৱাৰ কুৱঁলীৰ মাজেৰে প্ৰথমখন নাও ওলাই গ'ল। দূৰৰ পাহাৰত ৰ'দ পৰিছে।",
  },
  {
    id: "stem",
    kicker: "Education · OCR",
    title: "Textbook OCR & STEM",
    summary: "Preserves [NCERT] citations while stripping HTML, degree entities & [YAWN] cues.",
    lang: "en-IN",
    speaker: "aparna_en_edtech",
    loudness: 1.0,
    maxChars: 440,
    command: "cargo run --example drishtibook",
    accent: "from-[#1d6f7a] via-[#175561] to-[#103942]",
    input:
      "<b>[NCERT] Ch. 6:</b> Water boils at 100&deg;C. [YAWN] Kinetic energy is KE = 1/2 mv^2, so doubling speed gives ≥ 4× energy.",
  },
];

interface PrismAnalysis {
  domain: string;
  domain_confidence: number;
  needs_stem_prob: number;
  hazard_level: number;
  recommended_speaker: string;
}

interface RefineNote {
  used_llm: boolean;
  mode: string;
  latency_ms: number;
  fallback_reason?: string | null;
  violations: Array<{ rule_id: string; detail: string }>;
}

export default function DemosPage() {
  const { authHeaders } = useTheme();
  const [activeId, setActiveId] = useState(SCENARIOS[0].id);
  const [draftInput, setDraftInput] = useState(SCENARIOS[0].input);
  const [sandbox, setSandbox] = useState<SandboxResponse | null>(null);
  const [sandboxError, setSandboxError] = useState("");
  const [copiedCmd, setCopiedCmd] = useState(false);

  const [prismLoading, setPrismLoading] = useState(false);
  const [prism, setPrism] = useState<PrismAnalysis | null>(null);
  const [prismError, setPrismError] = useState("");

  const [refineLoading, setRefineLoading] = useState(false);
  const [refineNote, setRefineNote] = useState<RefineNote | null>(null);
  const [refineError, setRefineError] = useState("");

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
  const prismAbortRef = useRef<AbortController | null>(null);
  const refineAbortRef = useRef<AbortController | null>(null);
  const rawAbortRef = useRef<AbortController | null>(null);
  const safeAbortRef = useRef<AbortController | null>(null);
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const scenario = SCENARIOS.find((s) => s.id === activeId) || SCENARIOS[0];
  const isEdited = draftInput !== scenario.input;

  const revokeRaw = () => {
    if (rawUrlRef.current) {
      URL.revokeObjectURL(rawUrlRef.current);
      rawUrlRef.current = null;
      setRawUrl(null);
    }
  };

  const revokeSafe = () => {
    if (safeUrlRef.current) {
      URL.revokeObjectURL(safeUrlRef.current);
      safeUrlRef.current = null;
      setSafeUrl(null);
    }
  };

  const abortAllRequests = () => {
    prismAbortRef.current?.abort();
    prismAbortRef.current = null;
    refineAbortRef.current?.abort();
    refineAbortRef.current = null;
    rawAbortRef.current?.abort();
    rawAbortRef.current = null;
    safeAbortRef.current?.abort();
    safeAbortRef.current = null;
  };

  useEffect(() => {
    return () => {
      abortAllRequests();
      if (copyTimerRef.current) clearTimeout(copyTimerRef.current);
      if (rawUrlRef.current) URL.revokeObjectURL(rawUrlRef.current);
      if (safeUrlRef.current) URL.revokeObjectURL(safeUrlRef.current);
    };
  }, []);

  // Reset input and in-flight / stale results whenever the scenario changes.
  useEffect(() => {
    abortAllRequests();
    setDraftInput(scenario.input);
    setCopiedCmd(false);
    setPrismLoading(false);
    setPrism(null);
    setPrismError("");
    setRefineLoading(false);
    setRefineNote(null);
    setRefineError("");
    setRawLoading(false);
    setRawRes(null);
    setRawError("");
    setSafeLoading(false);
    setSafeRes(null);
    setSafeError("");
    revokeRaw();
    revokeSafe();
  }, [scenario.id, scenario.input]);

  // Run Rust /api/sandbox debounced whenever draftInput or scenario config changes.
  useEffect(() => {
    if (!draftInput.trim()) {
      setSandbox(null);
      setSandboxError("Enter text to inspect sanitizer and chunker output.");
      return;
    }
    const controller = new AbortController();
    const timer = setTimeout(() => {
      fetch("/api/sandbox", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          text: draftInput,
          max_chars: scenario.maxChars,
          normalize_indic: true,
          normalize_textbook: true,
          carry_emotion: true,
          language_code: scenario.lang,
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
    }, 140);

    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  }, [draftInput, scenario.maxChars, scenario.lang]);

  const copyCommand = async () => {
    try {
      await navigator.clipboard.writeText(scenario.command);
      setCopiedCmd(true);
      if (copyTimerRef.current) clearTimeout(copyTimerRef.current);
      copyTimerRef.current = setTimeout(() => setCopiedCmd(false), 1600);
    } catch {
      // clipboard unavailable
    }
  };

  const runPrism = async () => {
    prismAbortRef.current?.abort();
    const controller = new AbortController();
    prismAbortRef.current = controller;

    setPrismLoading(true);
    setPrismError("");
    try {
      const res = await fetch("/api/prism-analyze", {
        method: "POST",
        headers: authHeaders(),
        body: JSON.stringify({
          text: draftInput,
          language_code: scenario.lang,
        }),
        signal: controller.signal,
      });
      const json = await parseJsonSafe<{
        ok: boolean;
        error?: string;
        analysis?: PrismAnalysis;
      }>(res);
      if (controller.signal.aborted) return;
      if (!res.ok || !json.ok || !json.analysis) {
        setPrism(null);
        setPrismError(json.error || `HTTP ${res.status}`);
        return;
      }
      setPrism(json.analysis);
    } catch (err) {
      if ((err as Error).name !== "AbortError") {
        setPrism(null);
        setPrismError((err as Error).message);
      }
    } finally {
      if (prismAbortRef.current === controller) {
        prismAbortRef.current = null;
        setPrismLoading(false);
      }
    }
  };

  const runNarrate = async (bulbulSafe: boolean) => {
    const abortRef = bulbulSafe ? safeAbortRef : rawAbortRef;
    abortRef.current?.abort();
    const controller = new AbortController();
    abortRef.current = controller;

    if (bulbulSafe) {
      setSafeLoading(true);
      setSafeError("");
      setSafeRes(null);
      revokeSafe();
    } else {
      setRawLoading(true);
      setRawError("");
      setRawRes(null);
      revokeRaw();
    }

    const activeSpeaker = prism?.recommended_speaker || scenario.speaker;

    try {
      const res = await fetch("/api/narrate", {
        method: "POST",
        headers: authHeaders(),
        body: JSON.stringify({
          text: draftInput,
          source_lang: scenario.lang,
          target_lang: scenario.lang,
          speaker: activeSpeaker,
          pace: 1.0,
          loudness: scenario.loudness,
          translate: false,
          normalize_textbook: true,
          translation_style: "formal",
          bulbul_safe: bulbulSafe,
        }),
        signal: controller.signal,
      });
      const json = await parseJsonSafe<NarrateResponse>(res);
      if (controller.signal.aborted) return;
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
      if ((err as Error).name !== "AbortError") {
        const msg = (err as Error).message;
        if (bulbulSafe) setSafeError(msg);
        else setRawError(msg);
      }
    } finally {
      if (abortRef.current === controller) {
        abortRef.current = null;
        if (bulbulSafe) setSafeLoading(false);
        else setRawLoading(false);
      }
    }
  };

  const runRefine = async () => {
    if (!draftInput.trim()) return;
    refineAbortRef.current?.abort();
    const controller = new AbortController();
    refineAbortRef.current = controller;

    setRefineLoading(true);
    setRefineError("");
    setRefineNote(null);
    try {
      const res = await fetch("/api/refine", {
        method: "POST",
        headers: authHeaders(),
        body: JSON.stringify({
          text: draftInput,
          language_code: scenario.lang,
          mode: "spoken",
          strict_numbers: true,
        }),
        signal: controller.signal,
      });
      const json = await parseJsonSafe<{
        ok: boolean;
        error?: string;
        used_llm?: boolean;
        mode?: string;
        latency_ms?: number;
        fallback_reason?: string | null;
        violations?: Array<{ rule_id: string; detail: string }>;
        refined_text?: string;
      }>(res);
      if (controller.signal.aborted) return;
      if (!res.ok || !json.ok || !json.refined_text) {
        setRefineError(json.error || `HTTP ${res.status}`);
        return;
      }
      setRefineNote({
        used_llm: Boolean(json.used_llm),
        mode: json.mode || "spoken",
        latency_ms: json.latency_ms || 0,
        fallback_reason: json.fallback_reason || null,
        violations: json.violations || [],
      });
      if (json.used_llm) {
        setDraftInput(json.refined_text);
      }
    } catch (err) {
      if ((err as Error).name !== "AbortError") {
        setRefineError((err as Error).message);
      }
    } finally {
      if (refineAbortRef.current === controller) {
        refineAbortRef.current = null;
        setRefineLoading(false);
      }
    }
  };

  const runBoth = () => {
    void runNarrate(false);
    void runNarrate(true);
  };

  const san = sandbox?.sanitized;
  const chunks = sandbox?.chunks || [];
  const rawPostClipped = rawRes?.clipping?.clipped_samples ?? 0;
  const safePostClipped = safeRes?.clipping?.clipped_samples ?? 0;
  const safeRawClipped = safeRes?.clipping?.raw_clipped_samples ?? 0;
  const rawDur = rawRes?.clipping?.duration_sec ?? 0;
  const safeDur = safeRes?.clipping?.duration_sec ?? 0;
  const speedupRatio =
    rawDur > 0 && safeDur > 0 && rawDur > safeDur * 1.15
      ? (rawDur / safeDur).toFixed(1)
      : null;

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
          Compare raw{" "}
          <code className="font-mono-code text-xs text-[var(--indigo)] whitespace-nowrap">
            bulbul:v4-pro
          </code>{" "}
          against guarded synthesis across 6 real Indian-language workloads —
          plus 10 runnable Rust &amp; Python examples in the repo.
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
          <div className="flex flex-wrap items-center gap-2">
            <SparkleMark className="h-3 w-3 text-[var(--saffron)]" aria-hidden="true" />
            <span className="text-sm font-semibold text-[var(--ink)]">
              {scenario.title}
            </span>
            <span className="font-mono-code text-[10.5px] rounded-full border border-[var(--border)] bg-[var(--surface)] px-2.5 py-0.5 text-[var(--muted)]">
              {prism?.recommended_speaker || scenario.speaker}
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
                <Check className="h-3 w-3 text-[var(--sage)]" aria-hidden="true" />
              ) : (
                <Copy className="h-3 w-3" aria-hidden="true" />
              )}
              <span>{copiedCmd ? "Copied" : "Copy"}</span>
            </button>
          </div>
        </div>

        <div className="grid grid-cols-1 lg:grid-cols-2">
          {/* Left: Offline Rust Pre-Flight */}
          <div className="flex flex-col gap-4 border-b border-[var(--border)] p-5 sm:p-7 lg:border-b-0 lg:border-r">
            <div>
              <div className="mb-1.5 flex items-center justify-between gap-2 text-xs">
                <label
                  htmlFor="demo-raw-input"
                  className="font-semibold text-[var(--ink-secondary)]"
                >
                  Raw input (sent if bulbul-safe OFF)
                </label>
                <div className="flex items-center gap-2">
                  {isEdited && (
                    <button
                      type="button"
                      onClick={() => setDraftInput(scenario.input)}
                      className="inline-flex items-center gap-1 rounded-full border border-[var(--border)] bg-[var(--surface)] px-2 py-0.5 text-[10.5px] font-medium text-[var(--ink)] hover:bg-[var(--surface-muted)] cursor-pointer"
                    >
                      <RotateCcw className="h-2.5 w-2.5" aria-hidden="true" />
                      <span>Reset</span>
                    </button>
                  )}
                  <span className="font-mono-code text-[var(--muted)]">
                    loudness {scenario.loudness.toFixed(1)}
                  </span>
                </div>
              </div>
              <textarea
                id="demo-raw-input"
                rows={4}
                value={draftInput}
                onChange={(e) => setDraftInput(e.target.value)}
                spellCheck={false}
                className="w-full resize-y rounded-2xl border border-[var(--border)] bg-[#14151c] p-4 font-mono-code text-xs leading-relaxed text-slate-100 focus:outline-none focus:ring-2 focus:ring-[var(--focus)]"
              />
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
                      title={ev.sample}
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

            {chunks.length > 1 && (
              <div className="border-t border-[var(--border)] pt-3">
                <div className="mb-2 text-xs font-medium text-[var(--muted)]">
                  Chunks sent ({chunks.length} · max {scenario.maxChars} chars)
                </div>
                <div
                  tabIndex={0}
                  className="flex max-h-48 flex-col gap-1.5 overflow-y-auto pr-0.5"
                >
                  {chunks.map((ch) => (
                    <div
                      key={ch.index}
                      className="rounded-xl border border-[var(--border)] bg-[var(--surface-prose)] px-3 py-2 text-xs"
                    >
                      <div className="mb-0.5 flex justify-between font-mono-code text-[10px] text-[var(--muted)]">
                        <span>
                          Chunk {ch.index + 1} · {ch.chars}/{scenario.maxChars}
                        </span>
                        <span>
                          {ch.boundary} · {ch.emotion}
                        </span>
                      </div>
                      <p className="m-0 break-words leading-relaxed text-[var(--ink)]">
                        {ch.text}
                      </p>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>

          {/* Right: Live Prism + Raw vs Guarded Audio A/B */}
          <div className="flex flex-col gap-4 p-5 sm:p-7">
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                disabled={rawLoading || safeLoading || !draftInput.trim()}
                onClick={runBoth}
                className="btn-primary-pill inline-flex items-center gap-1.5 rounded-full px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-55"
              >
                <Play className="h-3.5 w-3.5" aria-hidden="true" />
                <span>
                  {rawLoading || safeLoading ? "Running A/B..." : "Run A/B"}
                </span>
              </button>
              <button
                type="button"
                disabled={prismLoading || !draftInput.trim()}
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
                disabled={refineLoading || !draftInput.trim()}
                onClick={runRefine}
                className="btn-secondary-pill inline-flex items-center gap-1.5 rounded-full px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-55"
              >
                <ShieldCheck className="h-3.5 w-3.5" aria-hidden="true" />
                <span>
                  {refineLoading ? "Refining..." : "Refine (LLM)"}
                </span>
              </button>
              <button
                type="button"
                disabled={rawLoading || !draftInput.trim()}
                onClick={() => runNarrate(false)}
                className="inline-flex items-center gap-1.5 rounded-full border border-[var(--err-line)] bg-[var(--err-soft)] px-3.5 py-2 text-xs font-semibold text-[var(--err)] cursor-pointer disabled:opacity-55"
              >
                <ShieldOff className="h-3.5 w-3.5" aria-hidden="true" />
                <span>{rawLoading ? "Calling..." : "Test Raw API (OFF)"}</span>
              </button>
              <button
                type="button"
                disabled={safeLoading || !draftInput.trim()}
                onClick={() => runNarrate(true)}
                className="btn-secondary-pill inline-flex items-center gap-1.5 rounded-full px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-55"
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

            {refineError && (
              <div
                role="alert"
                className="rounded-xl border border-[var(--err-line)] bg-[var(--err-soft)] px-3.5 py-2.5 text-xs text-[var(--err)]"
              >
                {refineError}
              </div>
            )}

            {refineNote && (
              <div
                className={`rounded-xl border px-3.5 py-2 font-mono-code text-[11px] ${
                  refineNote.used_llm
                    ? "border-[var(--sage-line)] bg-[var(--sage-soft)] text-[var(--sage)]"
                    : "border-[var(--saffron-line)] bg-[var(--saffron-soft)] text-[var(--saffron)]"
                }`}
              >
                {refineNote.used_llm
                  ? `LLM Refine (${refineNote.mode}): accepted · ${refineNote.latency_ms} ms · 0 violations`
                  : `LLM Refine (${refineNote.mode}): fallback (${refineNote.latency_ms} ms) — ${refineNote.fallback_reason}${refineNote.violations.length ? ` [${refineNote.violations.map((v) => v.rule_id).join(", ")}]` : ""}`}
              </div>
            )}

            {speedupRatio && !rawError && !safeError && (
              <div className="flex items-center justify-between rounded-xl border border-[var(--sage-line)] bg-[var(--sage-soft)] px-3.5 py-2 font-mono-code text-[11px] text-[var(--sage)]">
                <span>
                  A/B duration: {rawDur}s raw vs {safeDur}s guarded
                </span>
                <span className="font-bold">{speedupRatio}x shorter</span>
              </div>
            )}

            {/* Raw A/B slot */}
            <div className="rounded-2xl border border-[var(--border)] border-l-[3px] border-l-[var(--err)] bg-[var(--surface-prose)] p-4">
              <div className="mb-2 flex flex-wrap items-center justify-between gap-2 text-xs">
                <span className="font-semibold text-[var(--ink)]">
                  Raw API (bulbul-safe OFF)
                </span>
                {rawError ? (
                  <span className="rounded-full border border-[var(--err-line)] bg-[var(--err-soft)] px-2 py-0.5 font-mono-code text-[10px] font-semibold text-[var(--err)]">
                    Expected Raw API Failure
                  </span>
                ) : (
                  rawRes?.clipping && (
                    <span className="font-mono-code text-[11px] text-[var(--err)]">
                      {rawRes.clipping.duration_sec}s · {rawPostClipped} clipped
                    </span>
                  )
                )}
              </div>
              {rawError ? (
                <div className="space-y-1.5">
                  <p className="m-0 text-xs text-[var(--muted)]">
                    Direct <code className="font-mono-code">POST /text-to-speech</code> failed without guards; run Guarded (ON) to see <code className="font-mono-code">bulbul-safe</code> recover.
                  </p>
                  <p className="m-0 break-words rounded-xl border border-[var(--err-line)] bg-[var(--err-soft)] px-3 py-2 font-mono-code text-[11px] text-[var(--err)]">
                    {rawError}
                  </p>
                </div>
              ) : rawUrl ? (
                <audio controls src={rawUrl} className="w-full" />
              ) : (
                <p className="m-0 text-xs text-[var(--muted)]">
                  Click &ldquo;Test Raw API (OFF)&rdquo; or &ldquo;Run A/B&rdquo; to hit{" "}
                  <code className="font-mono-code">/text-to-speech</code>{" "}
                  directly with no guards.
                </p>
              )}
              {!rawError && rawRes?.request_ids?.[0] && (
                <div className="mt-2 font-mono-code text-[10px] text-[var(--muted)] break-all">
                  req {rawRes.request_ids[0]}
                </div>
              )}
            </div>

            {/* Guarded A/B slot */}
            <div className="rounded-2xl border border-[var(--border)] border-l-[3px] border-l-[var(--sage)] bg-[var(--surface-prose)] p-4">
              <div className="mb-2 flex flex-wrap items-center justify-between gap-2 text-xs">
                <span className="font-semibold text-[var(--ink)]">
                  Guarded (bulbul-safe ON)
                </span>
                {!safeError && safeRes?.clipping && (
                  <span className="font-mono-code text-[11px] text-[var(--sage)]">
                    {safeRes.clipping.duration_sec}s · {safePostClipped} clipped
                    {safeRawClipped > 0
                      ? ` (attenuated ${safeRawClipped} raw)`
                      : ""}
                    {typeof safeRes.clipping.lufs === "number"
                      ? ` · ${safeRes.clipping.lufs.toFixed(1)} LUFS`
                      : ""}
                    {typeof safeRes.clipping.true_peak_dbtp === "number"
                      ? ` / ${safeRes.clipping.true_peak_dbtp.toFixed(1)} dBTP`
                      : ""}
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
                  Click &ldquo;Test Guarded (ON)&rdquo; or &ldquo;Run A/B&rdquo; to run sanitization,
                  routing, chunking, and loudness guards.
                </p>
              )}
              {!safeError && (safeRes?.repairs || []).length > 0 && (
                <div className="mt-2.5 flex flex-wrap gap-1">
                  {safeRes!.repairs!.slice(0, 6).map((r, i) => (
                    <span
                      key={i}
                      className="rounded-full border border-[var(--saffron-line)] bg-[var(--saffron-soft)] px-2 py-0.5 font-mono-code text-[10px] text-[var(--saffron)]"
                    >
                      {r}
                    </span>
                  ))}
                </div>
              )}
              {!safeError && safeRes?.request_ids?.[0] && (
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
            Run{" "}
            <code className="font-mono-code text-[var(--indigo)]">
              cargo run --example ci_eval_gate
            </code>{" "}
            to inspect WER/CER, Modified Z-score duration anomalies, repetition
            loops, and JUnit XML output.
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
              Try{" "}
              <code className="font-mono-code text-[var(--indigo)]">
                python sdk/python/examples/voice_agent_quickstart.py
              </code>{" "}
              or{" "}
              <code className="font-mono-code text-[var(--indigo)]">
                batch_upi_alerts.py
              </code>
              .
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
