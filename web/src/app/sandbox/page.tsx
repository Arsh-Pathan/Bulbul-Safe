"use client";

import React, { useCallback, useEffect, useState } from "react";
import { motion } from "framer-motion";
import { IndianFlourish } from "@/components/Icons";
import { parseJsonSafe, SandboxResponse } from "@/lib/api";

const PRESETS = [
  {
    label: "HTML + STEM",
    lang: "en-IN",
    maxChars: 440,
    text: "<b>Exam Tip:</b> At 100&deg;C, water boils and KE = 1/2 mv^2 ≥ 4× [YAWN] (whispering) while &lt;angry&gt; is escaped.",
  },
  {
    label: "UPI & IFSC",
    lang: "en-IN",
    maxChars: 440,
    text: "Alert: Dr. Rao paid ₹1,25,000 on 14/08/2026 via SBIN0001234. OTP 482910 at 45 km/hr, 12.5% cashback. RS232 ok.",
  },
  {
    label: "Code & Math",
    lang: "en-IN",
    maxChars: 440,
    text: "In C++, write `if (a<b && b>c)` using vector<int> with a || b [sic] and keep [NCERT] note. <!-- hidden -->",
  },
  {
    label: "Hindi TN & Split",
    lang: "hi-IN",
    maxChars: 180,
    text: "डॉ. वर्मा ने 14/08/2026 को ₹2,40,000 का भुगतान किया और 12.5% छूट मिली। कोंकण रेलवे की खिड़की पर बारिश की बूँदें बज रही थीं। डिब्बे की मद्धम रोशनी में दादाजी ने पुराना पीतल का रेडियो खोला और बाहर पहाड़ियों में बिजली चमकी।",
  },
  {
    label: "Tamil Passthrough",
    lang: "ta-IN",
    maxChars: 180,
    text: "அறிவிப்பு: சென்னையில் ₹1,250 மின்கட்டணம் செலுத்தப்பட்டது. OTP 482910. தமிழ் உரை ஆங்கிலச் சொற்கள் இன்றி பாதுகாப்பாக வாசிக்கப்படும்.",
  },
  {
    label: "Emotion Carry",
    lang: "en-IN",
    maxChars: 120,
    text: "<whisper>Walk quietly past the old station gate before midnight. Listen closely for the distant Konkan express whistle in the fog.</whisper> Then open the lantern door.",
  },
];

export default function SandboxPage() {
  const [text, setText] = useState(PRESETS[0].text);
  const [activePreset, setActivePreset] = useState(PRESETS[0].label);
  const [lang, setLang] = useState("en-IN");
  const [maxChars, setMaxChars] = useState(440);
  const [normalizeIndic, setNormalizeIndic] = useState(true);
  const [normalizeTextbook, setNormalizeTextbook] = useState(true);
  const [carryEmotion, setCarryEmotion] = useState(true);
  const [data, setData] = useState<SandboxResponse | null>(null);
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);

  const run = useCallback(
    async (
      payload: {
        text: string;
        max_chars: number;
        normalize_indic: boolean;
        normalize_textbook: boolean;
        carry_emotion: boolean;
        language_code: string;
      },
      signal?: AbortSignal
    ) => {
      setPending(true);
      try {
        const res = await fetch("/api/sandbox", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(payload),
          signal,
        });
        const json = await parseJsonSafe<SandboxResponse>(res);
        if (signal?.aborted) return;
        if (!res.ok || !json.ok) {
          setData(null);
          setError(json.error || `HTTP ${res.status}`);
          return;
        }
        setError("");
        setData(json);
      } catch (err) {
        if ((err as Error).name === "AbortError") return;
        setData(null);
        setError((err as Error).message);
      } finally {
        if (!signal?.aborted) setPending(false);
      }
    },
    []
  );

  useEffect(() => {
    const controller = new AbortController();
    const id = setTimeout(() => {
      run(
        {
          text,
          max_chars: maxChars,
          normalize_indic: normalizeIndic,
          normalize_textbook: normalizeTextbook,
          carry_emotion: carryEmotion,
          language_code: lang,
        },
        controller.signal
      );
    }, 140);
    return () => {
      clearTimeout(id);
      controller.abort();
    };
  }, [text, maxChars, normalizeIndic, normalizeTextbook, carryEmotion, lang, run]);

  const san = data?.sanitized;
  const chunks = data?.chunks || [];

  return (
    <div className="mx-auto max-w-5xl px-4 pb-16 pt-6 sm:px-6 sm:pt-10">
      <motion.div
        initial={{ opacity: 0, y: 12 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ duration: 0.3 }}
        className="flex flex-col items-center text-center"
      >
        <IndianFlourish className="mb-2 h-6 w-36 text-[#2b3158]/60 [body.high-contrast_&]:text-[#facc15] [body.high-contrast_&]:opacity-100" />
        <h1 className="font-serif-display m-0 text-[clamp(2rem,4vw,2.85rem)] font-normal leading-[1.08] tracking-[-0.025em] text-[var(--ink)]">
          Live Sanitizer &amp; Chunker
        </h1>
        <p className="mt-2 max-w-lg text-sm text-[var(--muted)]">
          Runs the compiled Rust crate directly via{" "}
          <code className="font-mono-code text-xs text-[var(--indigo)]">POST /api/sandbox</code>. No API key needed.
        </p>
      </motion.div>

      <motion.section
        initial={{ opacity: 0, y: 16 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ duration: 0.35, delay: 0.05 }}
        className="studio-card mt-8 overflow-hidden rounded-3xl"
      >
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)] bg-[var(--surface-muted)]/60 px-5 py-3.5 sm:px-7">
          <div className="flex flex-wrap gap-1.5" role="group" aria-label="Sandbox presets">
            {PRESETS.map((p) => {
              const active = activePreset === p.label;
              return (
                <button
                  key={p.label}
                  type="button"
                  aria-pressed={active}
                  onClick={() => {
                    setActivePreset(p.label);
                    setText(p.text);
                    setLang(p.lang);
                    setMaxChars(p.maxChars);
                  }}
                  className={`rounded-full border px-3 py-1 text-xs font-medium cursor-pointer transition-colors ${
                    active
                      ? "bg-[var(--indigo-soft)] border-[var(--indigo-line)] text-[var(--indigo)]"
                      : "bg-[var(--surface)] border-[var(--border)] text-[var(--muted)] hover:text-[var(--ink)]"
                  }`}
                >
                  {p.label}
                </button>
              );
            })}
          </div>

          <div className="flex flex-wrap items-center gap-3 text-xs text-[var(--ink-secondary)]">
            <select
              aria-label="Maximum characters per chunk"
              value={maxChars}
              onChange={(e) => setMaxChars(Number(e.target.value))}
              className="input-surface rounded-lg px-2.5 py-1 text-xs font-mono-code"
            >
              <option value={440}>440 (v4-pro)</option>
              <option value={2450}>2450 (v4-flash)</option>
              <option value={180}>180 (split)</option>
              <option value={120}>120 (tight)</option>
            </select>
            <select
              aria-label="Normalization language"
              value={lang}
              onChange={(e) => setLang(e.target.value)}
              className="input-surface rounded-full px-2.5 py-1 text-xs"
            >
              <option value="en-IN">en-IN</option>
              <option value="hi-IN">hi-IN</option>
              <option value="ta-IN">ta-IN</option>
              <option value="te-IN">te-IN</option>
              <option value="bn-IN">bn-IN</option>
              <option value="mr-IN">mr-IN</option>
              <option value="gu-IN">gu-IN</option>
              <option value="kn-IN">kn-IN</option>
              <option value="ml-IN">ml-IN</option>
              <option value="pa-IN">pa-IN</option>
              <option value="as-IN">as-IN</option>
              <option value="od-IN">od-IN</option>
            </select>
            <label className="inline-flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" checked={normalizeIndic} onChange={(e) => setNormalizeIndic(e.target.checked)} />
              Indic TN (en/hi)
            </label>
            <label className="inline-flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" checked={normalizeTextbook} onChange={(e) => setNormalizeTextbook(e.target.checked)} />
              STEM (en/hi)
            </label>
            <label
              className="inline-flex items-center gap-1.5 cursor-pointer"
              title="Carry active <whisper>/<happy> tags across chunk boundaries when split"
            >
              <input type="checkbox" checked={carryEmotion} onChange={(e) => setCarryEmotion(e.target.checked)} />
              Carry emotion
            </label>
            {!lang.startsWith("en") && !lang.startsWith("hi") && (
              <span className="w-full text-[11px] text-[var(--muted)]">
                Regional passthrough ({lang}): preserves native script without injecting English words.
              </span>
            )}
          </div>
        </div>

        <div className="grid grid-cols-1 lg:grid-cols-2">
          <div className="flex flex-col gap-4 border-b border-[var(--border)] p-5 sm:p-7 lg:border-b-0 lg:border-r">
            <label htmlFor="sb-input" className="text-xs font-semibold text-[var(--ink-secondary)]">
              Raw input
            </label>
            <textarea
              id="sb-input"
              rows={8}
              value={text}
              onChange={(e) => {
                setText(e.target.value);
                setActivePreset("");
              }}
              className="input-surface w-full resize-y rounded-2xl bg-[var(--surface-prose)] p-4 text-[1rem] leading-[1.7]"
              style={{ fontFamily: "var(--font-serif)" }}
            />

            <div>
              <div className="mb-2 text-xs font-medium text-[var(--muted)]">Applied rules</div>
              <div className="flex flex-wrap gap-1.5">
                {san && san.events.length > 0 ? (
                  san.events.map((ev) => (
                    <span
                      key={ev.rule_id}
                      title={`Sample: ${ev.sample}`}
                      className="rounded-full border border-[var(--indigo-line)] bg-[var(--indigo-soft)] px-2.5 py-0.5 font-mono-code text-[11px] text-[var(--indigo)]"
                    >
                      {ev.rule_id} ×{ev.count}
                    </span>
                  ))
                ) : (
                  <span className="text-xs text-[var(--muted)]">No changes applied</span>
                )}
              </div>
            </div>
          </div>

          <div className="flex flex-col gap-4 p-5 sm:p-7">
            <div className="flex items-center justify-between text-xs">
              <span className="font-semibold text-[var(--ink-secondary)]">Sanitized output</span>
              <span aria-live="polite" className="font-mono-code text-[var(--muted)]">
                {pending ? "Updating..." : error ? "Error" : `${san?.char_count ?? 0} chars`}
              </span>
            </div>

            <div
              aria-busy={pending}
              className="min-h-[112px] rounded-2xl border border-[var(--border)] bg-[var(--surface-prose)] p-4 font-mono-code text-xs leading-relaxed text-[var(--ink)] whitespace-pre-wrap break-words"
            >
              {error ? (
                <span role="alert" className="text-[var(--err)]">{error}</span>
              ) : (
                san?.text || "(empty after sanitization)"
              )}
            </div>

            <div className="flex items-center justify-between text-xs">
              <span className="font-semibold text-[var(--ink-secondary)]">Chunks</span>
              <span className="font-mono-code text-[var(--muted)]">
                {chunks.length} chunk{chunks.length === 1 ? "" : "s"}
              </span>
            </div>

            <div
              tabIndex={0}
              className="flex max-h-64 flex-col gap-2 overflow-y-auto pr-0.5"
            >
              {chunks.map((ch) => {
                const pct = Math.min(100, Math.round((ch.chars / maxChars) * 100));
                return (
                  <div
                    key={ch.index}
                    className="rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3"
                  >
                    <div className="mb-1 flex justify-between font-mono-code text-[10px] text-[var(--muted)]">
                      <span>Chunk {ch.index + 1} · {ch.chars}/{maxChars}</span>
                      <span>{ch.boundary} · {ch.emotion}</span>
                    </div>
                    <p className="m-0 text-xs leading-relaxed text-[var(--ink)] break-words">
                      {ch.text}
                    </p>
                    <div className="mt-2 h-[3px] overflow-hidden rounded-full bg-[var(--surface-muted)]">
                      <div
                        className="h-full bg-gradient-to-r from-[#556adc] to-[#d96326]"
                        style={{ width: `${pct}%` }}
                      />
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      </motion.section>
    </div>
  );
}
