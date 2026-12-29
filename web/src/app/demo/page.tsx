"use client";

import React, { useState } from "react";
import Link from "next/link";
import { motion } from "framer-motion";
import { ArrowRight, Download, ExternalLink } from "lucide-react";
import { IndianFlourish } from "@/components/Icons";

const YOUTUBE_ID = "OGd7jzOX5xQ";
const YOUTUBE_URL = `https://youtu.be/${YOUTUBE_ID}`;
const VIDEO_URL =
  "https://github.com/Arsh-Pathan/Bulbul-Safe/releases/download/v0.4.0/bulbul-safe-demo.mp4";

const CHAPTERS = [
  { time: 0, label: "0:00", title: "Why raw TTS breaks" },
  { time: 18, label: "0:18", title: "13.79s vs 3.89s A/B" },
  { time: 45, label: "0:45", title: "Inside bulbul-safe" },
  { time: 70, label: "1:10", title: "DrishtiBook app" },
];

export default function DemoPage() {
  const [active, setActive] = useState(0);
  const [autoPlay, setAutoPlay] = useState(false);
  const [seekNonce, setSeekNonce] = useState(0);

  const seek = (sec: number) => {
    setActive(sec);
    setAutoPlay(true);
    setSeekNonce((n) => n + 1);
  };

  const embedSrc = `https://www.youtube-nocookie.com/embed/${YOUTUBE_ID}?rel=0&start=${active}${autoPlay ? "&autoplay=1" : ""}`;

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
          Raw vs guarded, side by side
        </h1>
        <p className="mt-2 max-w-lg text-sm text-[var(--muted)]">
          97-second 1080p walkthrough with real <code className="font-mono-code text-xs text-[var(--indigo)] whitespace-nowrap">bulbul:v4-pro</code> audio.
        </p>
      </motion.div>

      <motion.section
        initial={{ opacity: 0, y: 16 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ duration: 0.38, delay: 0.05 }}
        className="mt-8 flex flex-col gap-5"
      >
        <div className="relative z-0 overflow-hidden rounded-3xl border border-[#26293d] bg-[#0d0f18] shadow-xl">
          <iframe
            key={`${active}-${autoPlay}-${seekNonce}`}
            src={embedSrc}
            title="Bulbul Safe 97-second walkthrough with live bulbul:v4-pro audio"
            referrerPolicy="strict-origin-when-cross-origin"
            allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; web-share"
            allowFullScreen
            className="block aspect-video w-full border-0 bg-[#0d0f18]"
          />
        </div>

        {/* Calm chapter strip + download */}
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap gap-1.5" role="group" aria-label="Video chapters">
            {CHAPTERS.map((c) => {
              const isAct = active === c.time;
              return (
                <button
                  key={c.time}
                  type="button"
                  aria-pressed={isAct}
                  onClick={() => seek(c.time)}
                  className={`inline-flex items-center gap-1.5 rounded-full border px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors ${
                    isAct
                      ? "bg-[var(--indigo-soft)] border-[var(--indigo-line)] text-[var(--indigo)]"
                      : "bg-[var(--surface)] border-[var(--border)] text-[var(--ink-secondary)] hover:border-[var(--border-strong)]"
                  }`}
                >
                  <span className="font-mono-code font-semibold">{c.label}</span>
                  <span>{c.title}</span>
                </button>
              );
            })}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <a
              href={YOUTUBE_URL}
              target="_blank"
              rel="noopener noreferrer"
              className="btn-secondary-pill inline-flex items-center gap-1.5 rounded-full px-3.5 py-1.5 text-xs font-medium no-underline"
            >
              <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
              Watch on YouTube
            </a>
            <a
              href={VIDEO_URL}
              target="_blank"
              rel="noopener noreferrer"
              className="btn-secondary-pill inline-flex items-center gap-1.5 rounded-full px-3.5 py-1.5 text-xs font-medium no-underline"
            >
              <Download className="h-3.5 w-3.5" aria-hidden="true" />
              Download MP4 (1080p)
            </a>
          </div>
        </div>

        {/* Minimal 4-metric bar */}
        <div className="studio-card grid grid-cols-2 gap-px bg-[var(--border)] sm:grid-cols-4 rounded-2xl overflow-hidden">
          {[
            ["13.79s → 3.89s", "Textbook A/B (3.5x)"],
            ["216 ms", "Cold stream TTFB"],
            ["224", "Validated Pro voices"],
            ["10 Probes", "Full request IDs"],
          ].map(([val, label]) => (
            <div key={label} className="bg-[var(--surface)] px-5 py-4 text-center">
              <div className="font-mono-code text-base font-bold text-[var(--ink)]">{val}</div>
              <div className="mt-0.5 text-[11px] text-[var(--muted)]">{label}</div>
            </div>
          ))}
        </div>

        <details className="rounded-2xl border border-[var(--border)] bg-[var(--surface)]">
          <summary className="cursor-pointer px-5 py-3 text-xs font-medium text-[var(--ink-secondary)]">
            Text transcript &amp; audio description summary
          </summary>
          <div className="space-y-2 border-t border-[var(--border)] px-5 py-4 text-xs leading-relaxed text-[var(--ink-secondary)]">
            <p className="m-0">
              <strong className="text-[var(--ink)]">0:00 — Why raw TTS breaks:</strong> HTML/SSML markup read aloud, unknown bracket cues spoken literally, hard PCM clipping on <code>&lt;shout&gt;</code>, and the 4 in-flight cap.
            </p>
            <p className="m-0">
              <strong className="text-[var(--ink)]">0:18 — Textbook A/B:</strong> Same input <code>&lt;b&gt;Exam Tip:&lt;/b&gt; Water boils at 100&amp;deg;C. [YAWN]</code> on <code>aparna_en_companion</code>. Raw: 13.79s (prefix <code>20261225_63e73175</code>); guarded: 3.89s (prefix <code>20261225_adaefd29</code>, 0 clipped).
            </p>
            <p className="m-0">
              <strong className="text-[var(--ink)]">0:45 — Inside bulbul-safe:</strong> Sanitizer, Indic normalizer, Unicode chunker, AIMD limiter (max 4), 224-voice catalog, Assamese routing via <code>bn-IN</code>.
            </p>
            <p className="m-0">
              <strong className="text-[var(--ink)]">1:10 — DrishtiBook demo:</strong> PDF/photo OCR via Document AI, Hinglish narration via <code>mayura:v1</code>, Q&amp;A via <code>sarvam-105b-conversations</code>, voice doubts via <code>saaras:v3</code>.
            </p>
          </div>
        </details>

        <div className="flex flex-wrap justify-center gap-3 pt-2">
          <Link
            href="/sandbox/"
            className="btn-primary-pill inline-flex items-center gap-1.5 rounded-full px-5 py-2 text-sm font-medium no-underline"
          >
            <span>Try Live Sandbox</span>
            <ArrowRight className="h-4 w-4" aria-hidden="true" />
          </Link>
          <Link
            href="/docs/"
            className="btn-secondary-pill rounded-full px-5 py-2 text-sm font-medium no-underline"
          >
            Read Docs
          </Link>
        </div>
      </motion.section>
    </div>
  );
}
