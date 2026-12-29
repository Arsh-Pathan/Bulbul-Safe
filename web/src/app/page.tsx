"use client";

import React, { useCallback, useEffect, useRef, useState } from "react";
import Link from "next/link";
import { motion } from "framer-motion";
import {
  ArrowRight,
  Check,
  ChevronDown,
  Copy,
  Download,
  FileUp,
  Mic,
  ShieldCheck,
  ShieldOff,
  Sparkles,
  Square,
  Volume2,
} from "lucide-react";
import { IndianFlourish } from "@/components/Icons";
import { useTheme } from "@/components/ThemeContext";
import {
  b64ToBlobUrl,
  NarrateChunk,
  NarrateResponse,
  parseJsonSafe,
  VoiceItem,
} from "@/lib/api";

const MAX_CHARS = 12000;
const MAX_UPLOAD_BYTES = 10 * 1024 * 1024;

const SAMPLES = [
  {
    label: "JEE Physics",
    lang: "en-IN",
    targetLang: "hi-IN",
    style: "hinglish",
    text: "When a constant force F moves a body through displacement d, work done is W = F × d. Kinetic energy depends on mass m and velocity v: KE = 1/2 mv^2, so doubling speed makes kinetic energy ≥ 4× higher.\n\nExam Tip: Near Earth's surface (g = 9.8 m/s^2), a ball dropped from height h hits the ground at v = √(2gh). Heating 1 kg of water from 25°C to 100°C absorbs 313.95 kJ.",
  },
  {
    label: "Startup Pitch",
    lang: "hi-IN",
    targetLang: "hi-IN",
    style: "hinglish",
    text: "आज हम एक simple problem solve कर रहे हैं: India के tier-2 towns में छोटे दुकानदार और किसान रोज़ सुबह mandi rates और UPI billing check करने के लिए 4 अलग apps खोलते हैं।\n\nहमारा voice-first assistant सिर्फ़ एक WhatsApp voice note सुनकर आज का भाव बताता है, Hindi या regional language में bill बनाता है, और हर evening daily profit summary पढ़कर सुनाता है।",
  },
  {
    label: "Monsoon Story",
    lang: "hi-IN",
    targetLang: "hi-IN",
    style: "colloquial",
    text: "जुलाई की उस रात कोंकण रेलवे की खिड़की पर बारिश की बूँदें किसी तबले की ताल की तरह बज रही थीं। डिब्बे की मद्धम पीली रोशनी में दादाजी ने अपना पुराना पीतल का रेडियो खोला और धीरे से वॉल्यूम घुमाया।\n\nबाहर काली पहाड़ियों के बीच जब बिजली चमकी, तो गीली मिट्टी की सोंधी खुशबू पूरे डिब्बे में फैल गई।",
  },
  {
    label: "Assamese",
    lang: "as-IN",
    targetLang: "as-IN",
    style: "formal",
    text: "সন্ধিয়া ব্ৰহ্মপুত্ৰৰ পাৰত যেতিয়া ৰঙা বেলিটো লাহে লাহে ডুবিবলৈ ধৰে, তেতিয়া দূৰৰ নাৱৰীয়াৰ বিহুগীত বতাহত ভাঁহি আহে। গাঁৱৰ বুঢ়া আঁহত গছজোপাৰ তলত ল'ৰা-ছোৱালীবোৰে আইতাৰ মুখৰ পৰা সাধু শুনিবলৈ গোট খায়।",
  },
  {
    label: "HTML & Tags A/B",
    lang: "en-IN",
    targetLang: "en-IN",
    style: "formal",
    text: "<b>Exam Tip:</b> Water boils at 100&deg;C. [YAWN] (whispering) Always strip tags like <break time=\"1s\"/> and unknown cues like [SNEEZE] before synthesis.",
  },
  {
    label: "Messy OCR Table",
    lang: "en-IN",
    targetLang: "en-IN",
    style: "formal",
    text: "| Item | Price | Note |\n|---|---|---|\n| Solar Pump | ₹48,500 | 12.5% subsidy |\n| Drip Kit | ₹14,200 | [NCERT] ref |",
  },
];

const LANG_NAMES: Record<string, string> = {
  hi: "Hindi",
  en: "English",
  enhi: "Hinglish",
  mr: "Marathi",
  ta: "Tamil",
  te: "Telugu",
  kn: "Kannada",
  bn: "Bengali",
  gu: "Gujarati",
  pa: "Punjabi",
  as: "Assamese",
};

function titleCase(s: string) {
  return s
    .split(/[_\s]+/)
    .filter(Boolean)
    .map((w) => w.charAt(0).toUpperCase() + w.slice(1))
    .join(" ");
}

function escapeHtml(s: string) {
  return String(s ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

type ReaderTab = "listen" | "doubt" | "notes";

export default function ReaderPage() {
  const { languages, authHeaders } = useTheme();
  const [tab, setTab] = useState<ReaderTab>("listen");
  const [text, setText] = useState(SAMPLES[0].text);
  const [activeSample, setActiveSample] = useState(SAMPLES[0].label);
  const [sourceLang, setSourceLang] = useState("en-IN");
  const [targetLang, setTargetLang] = useState("hi-IN");
  const [style, setStyle] = useState("hinglish");
  const [voices, setVoices] = useState<VoiceItem[]>([]);
  const [voiceCount, setVoiceCount] = useState(0);
  const [voiceQuery, setVoiceQuery] = useState("");
  const [speaker, setSpeaker] = useState("");
  const [pace, setPace] = useState(1.0);
  const [loudness, setLoudness] = useState(1.0);
  const [translate, setTranslate] = useState(true);
  const [stem, setStem] = useState(true);
  const [safeMode, setSafeMode] = useState(true);
  const [dragOver, setDragOver] = useState(false);

  const [status, setStatus] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [previewLoading, setPreviewLoading] = useState(false);
  const [narration, setNarration] = useState<NarrateResponse | null>(null);
  const [masterUrl, setMasterUrl] = useState<string | null>(null);
  const [chunks, setChunks] = useState<Array<NarrateChunk & { url: string | null }>>([]);
  const [chunkIdx, setChunkIdx] = useState(0);
  const [lastTarget, setLastTarget] = useState<"master" | "chunk">("master");
  const [copiedReport, setCopiedReport] = useState(false);

  const [doubtInput, setDoubtInput] = useState("");
  const [doubtStatus, setDoubtStatus] = useState("");
  const [doubtLoading, setDoubtLoading] = useState(false);
  const [doubtAnswer, setDoubtAnswer] = useState<{
    q: string;
    a: string;
    url: string;
    retrievalModel?: string | null;
    topScore?: number | null;
    passageCount?: number;
  } | null>(null);
  const [recording, setRecording] = useState(false);

  const [dictating, setDictating] = useState(false);
  const [prismLoading, setPrismLoading] = useState(false);
  const [prismNote, setPrismNote] = useState<{
    domain: string;
    confidence: number;
    stemProb: number;
    hazard: number;
    speaker: string;
  } | null>(null);
  const [refineLoading, setRefineLoading] = useState(false);
  const [refineMode, setRefineMode] = useState<"clean-ocr" | "spoken" | "hinglish" | "table-to-prose">("spoken");
  const [refineNote, setRefineNote] = useState<{
    usedLlm: boolean;
    mode: string;
    latencyMs: number;
    fallbackReason?: string | null;
    violations: Array<{ rule_id: string; detail: string }>;
  } | null>(null);
  const dictateRecRef = useRef<MediaRecorder | null>(null);
  const dictateChunksRef = useRef<Blob[]>([]);

  const [studyAid, setStudyAid] = useState<{
    summary: string[];
    flashcards: Array<{ q: string; a: string }>;
  } | null>(null);
  const [aidLoading, setAidLoading] = useState(false);

  const masterAudioRef = useRef<HTMLAudioElement>(null);
  const chunkAudioRef = useRef<HTMLAudioElement>(null);
  const previewAudioRef = useRef<HTMLAudioElement>(null);
  const previewUrlRef = useRef<string | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const recorderRef = useRef<MediaRecorder | null>(null);
  const micChunksRef = useRef<Blob[]>([]);
  const mountedRef = useRef(true);
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (copyTimerRef.current) clearTimeout(copyTimerRef.current);
      try {
        if (recorderRef.current && recorderRef.current.state === "recording") {
          recorderRef.current.onstop = null;
          recorderRef.current.stream?.getTracks().forEach((t) => t.stop());
          recorderRef.current.stop();
        }
      } catch {
        // ignore recorder teardown errors
      }
      try {
        if (dictateRecRef.current && dictateRecRef.current.state === "recording") {
          dictateRecRef.current.onstop = null;
          dictateRecRef.current.stream?.getTracks().forEach((t) => t.stop());
          dictateRecRef.current.stop();
        }
      } catch {
        // ignore recorder teardown errors
      }
    };
  }, []);

  const loadVoices = useCallback(
    async (lang: string, q: string, st: string, signal?: AbortSignal) => {
      try {
        const params = new URLSearchParams();
        if (q.trim()) {
          params.set("q", q.trim());
        } else if (lang) {
          const match = languages.find((l) => l.code === lang);
          if (!match || match.native_pro_voices) params.set("lang", lang);
        }
        const res = await fetch(`/api/voices?${params.toString()}`, { signal });
        const data = await parseJsonSafe<{
          ok?: boolean;
          count?: number;
          recommended_reader?: string | null;
          recommended_hinglish_reader?: string | null;
          voices?: VoiceItem[];
        }>(res);
        if (!res.ok || !data.ok || signal?.aborted) return;
        const list = data.voices || [];
        setVoices(list);
        setVoiceCount(data.count || 0);
        const rec =
          !q.trim() && lang === "hi-IN" && st === "hinglish" && data.recommended_hinglish_reader
            ? data.recommended_hinglish_reader
            : data.recommended_reader;
        if (rec && list.some((v) => v.id === rec)) setSpeaker(rec);
        else if (list.length) setSpeaker(list[0].id);
      } catch (err) {
        if ((err as Error).name === "AbortError") return;
        // leave current voice list
      }
    },
    [languages]
  );

  const loadedVoiceKeyRef = useRef("");
  useEffect(() => {
    const match = languages.find((l) => l.code === targetLang);
    const effectiveLang = voiceQuery.trim()
      ? ""
      : !match || match.native_pro_voices
        ? targetLang
        : "";
    const fetchKey = `${effectiveLang}|${voiceQuery.trim()}|${style}`;
    if (loadedVoiceKeyRef.current === fetchKey) return;
    loadedVoiceKeyRef.current = fetchKey;
    const controller = new AbortController();
    loadVoices(targetLang, voiceQuery, style, controller.signal);
    return () => controller.abort();
  }, [targetLang, voiceQuery, style, languages, loadVoices]);

  useEffect(() => {
    return () => {
      if (masterUrl) URL.revokeObjectURL(masterUrl);
      chunks.forEach((c) => c.url && URL.revokeObjectURL(c.url));
    };
  }, [masterUrl, chunks]);

  useEffect(() => {
    return () => {
      if (doubtAnswer?.url) URL.revokeObjectURL(doubtAnswer.url);
    };
  }, [doubtAnswer?.url]);

  useEffect(() => {
    return () => {
      if (previewUrlRef.current) URL.revokeObjectURL(previewUrlRef.current);
    };
  }, []);

  const playChunkAt = useCallback(
    (idx: number) => {
      if (!chunks.length) return;
      const clamped = Math.max(0, Math.min(chunks.length - 1, idx));
      setChunkIdx(clamped);
      const ch = chunks[clamped];
      if (masterAudioRef.current && !masterAudioRef.current.paused) masterAudioRef.current.pause();
      if (chunkAudioRef.current && ch.url) {
        setLastTarget("chunk");
        chunkAudioRef.current.src = ch.url;
        chunkAudioRef.current.play().catch(() => {});
      }
    },
    [chunks]
  );

  const toggleMic = useCallback(async () => {
    if (recorderRef.current && recorderRef.current.state === "recording") {
      recorderRef.current.stop();
      setRecording(false);
      return;
    }
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      micChunksRef.current = [];
      const candidates = ["audio/webm;codecs=opus", "audio/webm", "audio/mp4"];
      const mime = candidates.find(
        (m) => typeof MediaRecorder !== "undefined" && MediaRecorder.isTypeSupported?.(m)
      );
      const rec = mime ? new MediaRecorder(stream, { mimeType: mime }) : new MediaRecorder(stream);
      recorderRef.current = rec;
      const actualMime = rec.mimeType || mime || "audio/webm";
      rec.ondataavailable = (e) => {
        if (e.data.size > 0) micChunksRef.current.push(e.data);
      };
      rec.onstop = async () => {
        stream.getTracks().forEach((t) => t.stop());
        if (!mountedRef.current) return;
        const blob = new Blob(micChunksRef.current, { type: actualMime });
        const reader = new FileReader();
        reader.onloadend = async () => {
          if (!mountedRef.current) return;
          const b64 = String(reader.result || "").split(",")[1];
          setDoubtStatus("Transcribing via saaras:v3...");
          try {
            const res = await fetch("/api/doubt", {
              method: "POST",
              headers: authHeaders(),
              body: JSON.stringify({
                chapter: text,
                audio_base64: b64,
                audio_mime: actualMime,
                language_code: targetLang,
                speaker: speaker || null,
                translation_style: style,
              }),
            });
            const data = await parseJsonSafe<{
              ok: boolean;
              error?: string;
              question?: string;
              answer?: string;
              audio_base64?: string;
              mime_type?: string;
              retrieval_model?: string | null;
              retrieved_passages?: Array<{ index: number; score: number; snippet: string }>;
            }>(res);
            if (!mountedRef.current) return;
            if (!data.ok) {
              setDoubtStatus(data.error || "Voice doubt failed.");
              return;
            }
            const url = b64ToBlobUrl(data.audio_base64 || "", data.mime_type || "audio/wav");
            const passages = data.retrieved_passages || [];
            setDoubtAnswer({
              q: data.question || "",
              a: data.answer || "",
              url,
              retrievalModel: data.retrieval_model || null,
              topScore: passages.length ? passages[0].score : null,
              passageCount: passages.length,
            });
            setDoubtStatus("Ready.");
          } catch (err) {
            if (mountedRef.current) setDoubtStatus((err as Error).message);
          }
        };
        reader.readAsDataURL(blob);
      };
      rec.start();
      setRecording(true);
      setDoubtStatus("Listening...");
    } catch (err) {
      setDoubtStatus(`Mic unavailable: ${(err as Error).message}`);
    }
  }, [authHeaders, speaker, style, targetLang, text]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.repeat || e.ctrlKey || e.metaKey || e.altKey) return;
      if (document.querySelector("dialog[open]")) return;
      const active = document.activeElement as HTMLElement | null;
      const tag = active?.tagName;
      if (
        active?.isContentEditable ||
        ["TEXTAREA", "INPUT", "SELECT", "BUTTON", "SUMMARY", "A", "AUDIO"].includes(tag || "")
      ) {
        return;
      }
      if (e.code === "Space") {
        e.preventDefault();
        const el =
          lastTarget === "chunk" && chunkAudioRef.current?.src
            ? chunkAudioRef.current
            : masterAudioRef.current;
        if (el) {
          if (el.paused) el.play().catch(() => {});
          else el.pause();
        }
      } else if (e.key.toLowerCase() === "j") {
        playChunkAt(chunkIdx - 1);
      } else if (e.key.toLowerCase() === "l") {
        playChunkAt(chunkIdx + 1);
      } else if (e.key.toLowerCase() === "m") {
        if (dictating) return;
        setTab("doubt");
        toggleMic();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [chunkIdx, dictating, lastTarget, playChunkAt, toggleMic]);

  const handleUpload = async (file?: File | null) => {
    if (!file) return;
    if (file.size > MAX_UPLOAD_BYTES) {
      setStatus("File exceeds 10 MB limit.");
      return;
    }
    const lower = file.name.toLowerCase();
    const isDoc =
      file.type === "application/pdf" ||
      file.type.startsWith("image/") ||
      /\.(pdf|png|jpg|jpeg|webp)$/.test(lower);
    if (!isDoc) {
      const content = await file.text();
      setText(content);
      setActiveSample("");
      setStatus(`Loaded ${file.name}`);
      return;
    }
    setStatus("Extracting via Document AI...");
    try {
      const dataUrl = await new Promise<string>((resolve, reject) => {
        const r = new FileReader();
        r.onload = () => resolve(String(r.result || ""));
        r.onerror = () => reject(new Error("Could not read file"));
        r.readAsDataURL(file);
      });
      const b64 = dataUrl.split(",")[1] || "";
      const mime =
        file.type ||
        (lower.endsWith(".pdf")
          ? "application/pdf"
          : lower.endsWith(".png")
            ? "image/png"
            : lower.endsWith(".webp")
              ? "image/webp"
              : "image/jpeg");
      const res = await fetch("/api/parse-document", {
        method: "POST",
        headers: authHeaders(),
        body: JSON.stringify({
          file_base64: b64,
          filename: file.name,
          mime_type: mime,
          language: sourceLang,
        }),
      });
      const parsed = await parseJsonSafe<{
        ok: boolean;
        error?: string;
        text?: string;
        blocks_count?: number;
        pages_processed?: number;
      }>(res);
      if (!parsed.ok) {
        setStatus(parsed.error || "Document AI failed.");
        return;
      }
      setText(parsed.text || "");
      setActiveSample("");
      setStatus(`Extracted ${parsed.blocks_count} blocks (${parsed.pages_processed} page).`);
    } catch (err) {
      setStatus((err as Error).message);
    }
  };

  const previewVoice = async () => {
    if (!speaker) return;
    setPreviewLoading(true);
    try {
      const res = await fetch("/api/preview-voice", {
        method: "POST",
        headers: authHeaders(),
        body: JSON.stringify({ speaker, language_code: targetLang }),
      });
      const data = await parseJsonSafe<{
        ok: boolean;
        error?: string;
        audio_base64?: string;
        mime_type?: string;
        total_ms?: number;
      }>(res);
      if (!data.ok || !data.audio_base64) {
        setStatus(data.error || "Preview failed.");
        return;
      }
      const url = b64ToBlobUrl(data.audio_base64, data.mime_type || "audio/wav");
      if (previewUrlRef.current) URL.revokeObjectURL(previewUrlRef.current);
      previewUrlRef.current = url;
      if (previewAudioRef.current) {
        previewAudioRef.current.src = url;
        previewAudioRef.current.play().catch(() => {});
      }
      setStatus(`Previewed ${speaker} (${data.total_ms} ms)`);
    } catch (err) {
      setStatus((err as Error).message);
    } finally {
      setPreviewLoading(false);
    }
  };

  const narrate = async (override?: {
    text?: string;
    sourceLang?: string;
    targetLang?: string;
    speaker?: string | null;
    style?: string;
    safe?: boolean;
  }) => {
    const bodyText = (override?.text ?? text).trim();
    if (!bodyText) {
      setStatus("Paste text or choose a sample first.");
      return;
    }
    const useSafe = override?.safe ?? safeMode;
    setLoading(true);
    setError("");
    setStatus(useSafe ? "Preparing guarded audio..." : "Sending raw request...");
    setTab("listen");

    try {
      const res = await fetch("/api/narrate", {
        method: "POST",
        headers: authHeaders(),
        body: JSON.stringify({
          text: bodyText,
          source_lang: override?.sourceLang ?? sourceLang,
          target_lang: override?.targetLang ?? targetLang,
          speaker: override && "speaker" in override ? override.speaker : (speaker || null),
          pace,
          loudness,
          translate,
          normalize_textbook: stem,
          translation_style: override?.style ?? style,
          bulbul_safe: useSafe,
        }),
      });
      const data = await parseJsonSafe<NarrateResponse>(res);
      if (!data.ok || !data.audio_base64) {
        setNarration(null);
        setMasterUrl(null);
        setChunks([]);
        setChunkIdx(0);
        setError(data.error || "Synthesis failed.");
        setStatus("");
        return;
      }
      const nextMaster = b64ToBlobUrl(data.audio_base64, data.mime_type || "audio/wav");
      const nextChunks = (data.chunks || []).map((c) => ({
        ...c,
        url: c.audio_base64 ? b64ToBlobUrl(c.audio_base64, "audio/wav") : null,
      }));
      setNarration(data);
      setMasterUrl(nextMaster);
      setChunks(nextChunks);
      setChunkIdx(0);
      setLastTarget("master");
      setStatus(`Ready in ${data.total_ms} ms`);
    } catch (err) {
      setNarration(null);
      setMasterUrl(null);
      setChunks([]);
      setChunkIdx(0);
      setError((err as Error).message);
      setStatus("");
    } finally {
      setLoading(false);
    }
  };

  const askDoubt = async () => {
    if (doubtLoading) return;
    const q = doubtInput.trim();
    if (!q || !text.trim()) {
      setDoubtStatus("Add chapter text and a question first.");
      return;
    }
    setDoubtLoading(true);
    setDoubtStatus("Answering via sarvam-105b-conversations...");
    try {
      const res = await fetch("/api/doubt", {
        method: "POST",
        headers: authHeaders(),
        body: JSON.stringify({
          chapter: text,
          question: q,
          language_code: targetLang,
          speaker: speaker || null,
          translation_style: style,
        }),
      });
      const data = await parseJsonSafe<{
        ok: boolean;
        error?: string;
        question?: string;
        answer?: string;
        audio_base64?: string;
        mime_type?: string;
        retrieval_model?: string | null;
        retrieved_passages?: Array<{ index: number; score: number; snippet: string }>;
      }>(res);
      if (!data.ok) {
        setDoubtStatus(data.error || "Question failed.");
        return;
      }
      const url = b64ToBlobUrl(data.audio_base64 || "", data.mime_type || "audio/wav");
      const passages = data.retrieved_passages || [];
      setDoubtAnswer({
        q: data.question || q,
        a: data.answer || "",
        url,
        retrievalModel: data.retrieval_model || null,
        topScore: passages.length ? passages[0].score : null,
        passageCount: passages.length,
      });
      setDoubtStatus("Ready.");
    } catch (err) {
      setDoubtStatus((err as Error).message);
    } finally {
      setDoubtLoading(false);
    }
  };

  const generateAid = async () => {
    if (!text.trim()) {
      setStatus("Add chapter text before generating notes.");
      return;
    }
    setAidLoading(true);
    try {
      const res = await fetch("/api/study-aid", {
        method: "POST",
        headers: authHeaders(),
        body: JSON.stringify({
          text,
          language_code: targetLang,
          translation_style: style,
        }),
      });
      const data = await parseJsonSafe<{
        ok: boolean;
        error?: string;
        aid?: { summary?: string[]; flashcards?: Array<{ q: string; a: string }> };
      }>(res);
      if (!data.ok) {
        setStatus(data.error || "Study aid failed.");
        return;
      }
      setStudyAid({
        summary: Array.isArray(data.aid?.summary) ? data.aid!.summary : [],
        flashcards: Array.isArray(data.aid?.flashcards) ? data.aid!.flashcards : [],
      });
    } catch (err) {
      setStatus((err as Error).message);
    } finally {
      setAidLoading(false);
    }
  };

  const runPrismDirector = async () => {
    const bodyText = text.trim();
    if (!bodyText) {
      setStatus("Paste text or pick a sample first.");
      return;
    }
    setPrismLoading(true);
    setStatus("Routing via Sarvam Prism...");
    try {
      const res = await fetch("/api/prism-analyze", {
        method: "POST",
        headers: authHeaders(),
        body: JSON.stringify({ text: bodyText, language_code: targetLang }),
      });
      const data = await parseJsonSafe<{
        ok: boolean;
        error?: string;
        analysis?: {
          domain: string;
          domain_confidence: number;
          needs_stem_prob: number;
          hazard_level: number;
          recommended_speaker: string;
        };
      }>(res);
      if (!data.ok || !data.analysis) {
        setStatus(data.error || "Prism analysis failed.");
        return;
      }
      const a = data.analysis;
      setPrismNote({
        domain: a.domain,
        confidence: Math.round(a.domain_confidence * 100),
        stemProb: Math.round(a.needs_stem_prob * 100),
        hazard: a.hazard_level,
        speaker: a.recommended_speaker,
      });
      if (a.recommended_speaker) {
        setSpeaker(a.recommended_speaker);
      }
      setStem(a.needs_stem_prob >= 0.5);
      setStatus(`Prism set ${a.domain} voice (${a.recommended_speaker}).`);
    } catch (err) {
      setStatus((err as Error).message);
    } finally {
      setPrismLoading(false);
    }
  };

  const runRefine = async () => {
    const bodyText = text.trim();
    if (!bodyText) {
      setStatus("Paste text or pick a sample first.");
      return;
    }
    setRefineLoading(true);
    setStatus(`Refining via sarvam-105b (${refineMode})...`);
    try {
      const res = await fetch("/api/refine", {
        method: "POST",
        headers: authHeaders(),
        body: JSON.stringify({
          text: bodyText,
          language_code: sourceLang,
          mode: refineMode,
          strict_numbers: true,
        }),
      });
      const data = await parseJsonSafe<{
        ok: boolean;
        error?: string;
        used_llm?: boolean;
        mode?: string;
        latency_ms?: number;
        fallback_reason?: string | null;
        violations?: Array<{ rule_id: string; detail: string }>;
        refined_text?: string;
      }>(res);
      if (!data.ok || !data.refined_text) {
        setStatus(data.error || "Refinement failed.");
        return;
      }
      setRefineNote({
        usedLlm: Boolean(data.used_llm),
        mode: data.mode || refineMode,
        latencyMs: data.latency_ms || 0,
        fallbackReason: data.fallback_reason || null,
        violations: data.violations || [],
      });
      if (data.used_llm) {
        setText(data.refined_text);
        setActiveSample("");
        setStatus(`Refined via sarvam-105b in ${data.latency_ms || 0} ms.`);
      } else {
        setStatus(`Guardrail fallback: ${data.fallback_reason || "deterministic sanitizer used"}.`);
      }
    } catch (err) {
      setStatus((err as Error).message);
    } finally {
      setRefineLoading(false);
    }
  };

  const toggleDictate = async () => {
    if (dictateRecRef.current && dictateRecRef.current.state === "recording") {
      dictateRecRef.current.stop();
      setDictating(false);
      return;
    }
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      dictateChunksRef.current = [];
      const candidates = ["audio/webm;codecs=opus", "audio/webm", "audio/mp4"];
      const mime = candidates.find(
        (m) => typeof MediaRecorder !== "undefined" && MediaRecorder.isTypeSupported?.(m)
      );
      const rec = mime ? new MediaRecorder(stream, { mimeType: mime }) : new MediaRecorder(stream);
      dictateRecRef.current = rec;
      const actualMime = rec.mimeType || mime || "audio/webm";
      rec.ondataavailable = (e) => {
        if (e.data.size > 0) dictateChunksRef.current.push(e.data);
      };
      rec.onstop = async () => {
        stream.getTracks().forEach((t) => t.stop());
        if (!mountedRef.current) return;
        const blob = new Blob(dictateChunksRef.current, { type: actualMime });
        const reader = new FileReader();
        reader.onloadend = async () => {
          if (!mountedRef.current) return;
          const b64 = String(reader.result || "").split(",")[1];
          setStatus("Cleaning speech via dictate-v1...");
          try {
            const res = await fetch("/api/dictate", {
              method: "POST",
              headers: authHeaders(),
              body: JSON.stringify({
                audio_base64: b64,
                audio_mime: actualMime,
                language_code: sourceLang,
                context: text.slice(-400),
              }),
            });
            const data = await parseJsonSafe<{
              ok: boolean;
              error?: string;
              text?: string;
              transcript?: string;
              corrections?: Array<unknown>;
            }>(res);
            if (!mountedRef.current) return;
            if (!data.ok) {
              setStatus(data.error || "Dictate failed.");
              return;
            }
            const rawTx = (data.transcript || "").trim();
            const clean = (data.text || rawTx).trim();
            if (!clean) {
              setStatus("No speech detected.");
              return;
            }
            setText((prev) => (prev.trim() ? `${prev.trimEnd()} ${clean}` : clean));
            setActiveSample("");
            const corrCount = Array.isArray(data.corrections) ? data.corrections.length : 0;
            if (corrCount > 0 || (rawTx && rawTx !== clean)) {
              setStatus(`Dictated via dictate-v1 (${corrCount || 1} cleanup fix(es) applied).`);
            } else {
              setStatus("Dictated via dictate-v1.");
            }
          } catch (err) {
            if (mountedRef.current) setStatus((err as Error).message);
          }
        };
        reader.readAsDataURL(blob);
      };
      rec.start();
      setDictating(true);
      setTab("listen");
      setStatus("Dictating... click Stop to insert.");
    } catch (err) {
      setStatus(`Mic unavailable: ${(err as Error).message}`);
    }
  };

  const exportPack = () => {
    if (!narration?.audio_base64) return;
    const safeB64 = narration.audio_base64.replace(/[^A-Za-z0-9+/=]/g, "");
    const html = `<!doctype html><html lang="${escapeHtml(targetLang)}"><head><meta charset="utf-8"/><meta name="viewport" content="width=device-width,initial-scale=1"/><title>DrishtiBook Study Pack</title><style>body{font-family:system-ui,sans-serif;max-width:760px;margin:0 auto;padding:24px;line-height:1.6;color:#14151c}audio{width:100%}</style></head><body><h1>DrishtiBook Offline Pack</h1><audio controls src="data:${escapeHtml(narration.mime_type || "audio/wav")};base64,${safeB64}"></audio><p>${escapeHtml(narration.sanitized_text || "").replace(/\n/g, "<br>")}</p></body></html>`;
    const url = URL.createObjectURL(new Blob([html], { type: "text/html;charset=utf-8" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = `drishtibook-${targetLang}.html`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  };

  const copyReport = async () => {
    if (!narration) return;
    const c = narration.clipping;
    const md = [
      `### bulbul-safe QA Report`,
      `- Lang / Voice: ${targetLang} / ${speaker}`,
      `- Request IDs: ${(narration.request_ids || []).join(", ") || "n/a"}`,
      `- Clipping: ${c ? `duration=${c.duration_sec}s raw_clipped=${c.raw_clipped_samples} peak=${c.peak}` : "n/a"}`,
      `- Repairs: ${JSON.stringify(narration.repairs || [])}`,
      `- Warnings: ${JSON.stringify(narration.warnings || [])}`,
    ].join("\n");
    try {
      await navigator.clipboard.writeText(md);
      setCopiedReport(true);
      if (copyTimerRef.current) clearTimeout(copyTimerRef.current);
      copyTimerRef.current = setTimeout(() => setCopiedReport(false), 1800);
    } catch {
      setStatus("Clipboard copy unavailable.");
    }
  };

  const charCount = Array.from(text).length;
  const activeChunk = chunks[chunkIdx];
  const rawClipped = narration?.clipping?.raw_clipped_samples ?? narration?.clipping?.clipped_samples ?? 0;
  const postClipped = narration?.clipping?.clipped_samples ?? 0;

  const selectSample = (s: (typeof SAMPLES)[number], opts?: { forceSafe?: boolean }) => {
    setText(s.text);
    setSourceLang(s.lang);
    setTargetLang(s.targetLang);
    setStyle(s.style);
    setVoiceQuery("");
    setActiveSample(s.label);
    if (opts?.forceSafe) setSafeMode(true);
    setPrismNote(null);
    setRefineNote(null);
    setError("");
    setNarration(null);
    setMasterUrl(null);
    setChunks([]);
    setChunkIdx(0);
    setStudyAid(null);
    setDoubtAnswer(null);
    setStatus("");
    setTab("listen");
  };

  return (
    <div className="mx-auto max-w-5xl px-4 pb-16 pt-6 sm:px-6 sm:pt-10">
      <motion.div
        initial={false}
        animate={{ opacity: 1, y: 0 }}
        className="flex flex-col items-center text-center"
      >
        <IndianFlourish className="mb-2 h-6 w-36 text-[#2b3158]/60 [body.high-contrast_&]:text-[#facc15] [body.high-contrast_&]:opacity-100" />
        <h1 className="font-serif-display m-0 text-[clamp(2rem,4vw,3rem)] font-normal leading-[1.08] tracking-[-0.025em] text-[var(--ink)]">
          Make Sarvam <span className="font-mono-code text-[0.82em] text-[var(--indigo)] whitespace-nowrap">bulbul:v4-pro</span> production-safe
        </h1>
        <p className="mt-2.5 max-w-2xl text-[0.95rem] text-[var(--muted)]">
          Rust reliability SDK, language-aware Indic normalizer, AIMD concurrency limiter, and BS.1770-4 DSP stitcher — demonstrated live inside DrishtiBook below.
        </p>
        <div className="mt-4 flex flex-wrap items-center justify-center gap-2.5">
          <Link
            href="/demos/"
            className="btn-primary-pill inline-flex items-center gap-1.5 rounded-full px-4 py-1.5 text-xs font-medium no-underline"
          >
            <span>Try Raw OFF vs Guarded ON</span>
            <ArrowRight className="h-3.5 w-3.5" aria-hidden="true" />
          </Link>
          <button
            type="button"
            onClick={() => selectSample(SAMPLES[4], { forceSafe: true })}
            className="btn-secondary-pill rounded-full px-4 py-1.5 text-xs font-medium cursor-pointer"
          >
            Load HTML &amp; Tags Test
          </button>
        </div>
      </motion.div>

      <motion.section
        initial={false}
        animate={{ opacity: 1, y: 0 }}
        className="studio-card mt-8 overflow-hidden rounded-3xl"
        aria-label="DrishtiBook studio"
      >
        {/* Minimal top bar inside studio */}
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border)] bg-[var(--surface-muted)]/60 px-5 py-3 sm:px-7">
          <div role="tablist" aria-label="Workspace" className="flex items-center gap-1 rounded-full bg-[var(--surface)] p-1 border border-[var(--border)]">
            {([
              ["listen", "Listen"],
              ["doubt", "Ask Doubt"],
              ["notes", "Notes & QA"],
            ] as const).map(([id, label]) => {
              const active = tab === id;
              return (
                <button
                  key={id}
                  id={`reader-tab-${id}`}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  aria-controls={`reader-panel-${id}`}
                  onClick={() => setTab(id)}
                  className={`relative rounded-full px-3.5 py-1.5 text-xs font-medium cursor-pointer transition-colors ${
                    active
                      ? "text-[var(--ink)] [body.high-contrast_&]:text-black"
                      : "text-[var(--muted)] hover:text-[var(--ink)]"
                  }`}
                >
                  {active && (
                    <motion.span
                      layoutId="reader-tab"
                      transition={{ type: "spring", stiffness: 450, damping: 36 }}
                      className="absolute inset-0 rounded-full bg-[var(--surface-muted)] border border-[var(--border)] [body.high-contrast_&]:bg-[#facc15] [body.high-contrast_&]:border-[#facc15]"
                      aria-hidden="true"
                    />
                  )}
                  <span className="relative z-10">{label}</span>
                </button>
              );
            })}
          </div>

          <div className="flex flex-wrap items-center gap-2.5">
            <input
              ref={fileRef}
              type="file"
              accept=".pdf,.png,.jpg,.jpeg,.webp,.txt,.md,.html,.htm"
              hidden
              onChange={(e) => {
                handleUpload(e.target.files?.[0]);
                e.target.value = "";
              }}
            />
            <button
              type="button"
              onClick={toggleDictate}
              aria-pressed={dictating}
              className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1.5 text-xs font-medium border cursor-pointer transition-colors ${
                dictating
                  ? "bg-[var(--err)] border-[var(--err)] text-white"
                  : "btn-secondary-pill"
              }`}
            >
              {dictating ? (
                <Square className="h-3.5 w-3.5" aria-hidden="true" />
              ) : (
                <Mic className="h-3.5 w-3.5" aria-hidden="true" />
              )}
              <span>{dictating ? "Stop" : "Dictate"}</span>
            </button>
            <button
              type="button"
              onClick={runPrismDirector}
              disabled={prismLoading}
              className="btn-secondary-pill inline-flex items-center gap-1.5 rounded-full px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <Sparkles className="h-3.5 w-3.5" aria-hidden="true" />
              <span>{prismLoading ? "Routing..." : "Auto-Director"}</span>
            </button>
            <button
              type="button"
              onClick={runRefine}
              disabled={refineLoading}
              className="btn-secondary-pill inline-flex items-center gap-1.5 rounded-full px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <ShieldCheck className="h-3.5 w-3.5" aria-hidden="true" />
              <span>{refineLoading ? "Refining..." : "Refine (LLM)"}</span>
            </button>
            <button
              type="button"
              onClick={() => fileRef.current?.click()}
              className="btn-secondary-pill inline-flex items-center gap-1.5 rounded-full px-3.5 py-1.5 text-xs font-medium cursor-pointer"
            >
              <FileUp className="h-3.5 w-3.5" aria-hidden="true" />
              <span>Upload PDF / Photo</span>
            </button>
          </div>
          {status && (
            <div
              className="w-full border-t border-[var(--border)]/60 pt-2 text-xs text-[var(--muted)]"
              role="status"
              aria-live="polite"
            >
              {status}
            </div>
          )}
        </div>

          {tab === "listen" && (
            <motion.div
              key="listen"
              id="reader-panel-listen"
              role="tabpanel"
              aria-labelledby="reader-tab-listen"
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              transition={{ duration: 0.16 }}
              className="grid grid-cols-1 lg:grid-cols-[1.08fr_0.92fr]"
            >
              {/* Left input column */}
              <div className="flex flex-col gap-4 border-b border-[var(--border)] p-5 sm:p-7 lg:border-b-0 lg:border-r">
                <div className="flex flex-wrap gap-1.5" role="group" aria-label="Sample chapters">
                  {SAMPLES.map((s) => {
                    const active = activeSample === s.label;
                    return (
                      <button
                        key={s.label}
                        type="button"
                        aria-pressed={active}
                        onClick={() => selectSample(s)}
                        className={`rounded-full px-3 py-1 text-xs font-medium border cursor-pointer transition-colors ${
                          active
                            ? "bg-[var(--indigo-soft)] border-[var(--indigo-line)] text-[var(--indigo)]"
                            : "bg-transparent border-[var(--border)] text-[var(--muted)] hover:text-[var(--ink)] hover:border-[var(--border-strong)]"
                        }`}
                      >
                        {s.label}
                      </button>
                    );
                  })}
                </div>

                <div
                  onDragOver={(e) => {
                    e.preventDefault();
                    setDragOver(true);
                  }}
                  onDragLeave={() => setDragOver(false)}
                  onDrop={(e) => {
                    e.preventDefault();
                    setDragOver(false);
                    handleUpload(e.dataTransfer.files?.[0]);
                  }}
                  className="relative"
                >
                  <label htmlFor="chapter-editor" className="sr-only">
                    Chapter text
                  </label>
                  <textarea
                    id="chapter-editor"
                    rows={7}
                    value={text}
                    aria-invalid={charCount > MAX_CHARS}
                    onChange={(e) => {
                      setText(e.target.value);
                      setActiveSample("");
                    }}
                    placeholder="Paste text, Markdown, or HTML — or drop a PDF/photo here..."
                    className={`input-surface w-full resize-y rounded-2xl bg-[var(--surface-prose)] p-4 text-[1.02rem] leading-[1.7] ${
                      dragOver ? "border-dashed border-[var(--indigo)] bg-[var(--indigo-soft)]" : ""
                    }`}
                    style={{ fontFamily: "var(--font-serif)" }}
                  />
                  <div className="mt-1.5 flex items-center justify-between text-[11px] text-[var(--muted)] font-mono-code">
                    <span>Drop PDF, image, or .txt (max 10 MB)</span>
                    <span className={charCount > MAX_CHARS ? "text-[var(--err)] font-semibold" : ""}>
                      {charCount.toLocaleString()} / {MAX_CHARS.toLocaleString()}
                    </span>
                  </div>
                </div>

                <div className="grid grid-cols-1 gap-3 sm:grid-cols-[0.85fr_1.15fr]">
                  <div>
                    <label htmlFor="tgt-lang" className="mb-1 block text-xs font-medium text-[var(--ink-secondary)]">
                      Output language
                    </label>
                    <select
                      id="tgt-lang"
                      value={targetLang}
                      onChange={(e) => setTargetLang(e.target.value)}
                      className="input-surface w-full rounded-xl px-3 py-2 text-sm"
                    >
                      {(languages.length
                        ? languages
                        : [
                            { code: "hi-IN", name: "Hindi", native: "हिन्दी", native_pro_voices: true },
                            { code: "en-IN", name: "English", native: "English", native_pro_voices: true },
                            { code: "as-IN", name: "Assamese", native: "অসমীয়া", native_pro_voices: true },
                          ]
                      ).map((l) => (
                        <option key={l.code} value={l.code}>
                          {l.code === "en-IN" ? "English" : `${l.name} (${l.native})`}
                        </option>
                      ))}
                    </select>
                  </div>
                  <div>
                    <label htmlFor="voice-sel" className="mb-1 block text-xs font-medium text-[var(--ink-secondary)]">
                      Voice
                    </label>
                    <div className="flex gap-2">
                      <select
                        id="voice-sel"
                        value={speaker}
                        onChange={(e) => setSpeaker(e.target.value)}
                        className="input-surface min-w-0 flex-1 truncate rounded-xl px-3 py-2 text-sm"
                      >
                        {voices.map((v) => (
                          <option key={v.id} value={v.id}>
                            {titleCase(v.name)} · {titleCase(v.style)} · {LANG_NAMES[v.lang_tag] || v.lang_tag}
                          </option>
                        ))}
                      </select>
                      <button
                        type="button"
                        onClick={previewVoice}
                        disabled={previewLoading}
                        aria-label="Hear sample audio"
                        title="Preview voice"
                        className="btn-secondary-pill shrink-0 rounded-xl px-3 py-2 text-xs font-medium inline-flex items-center gap-1 cursor-pointer disabled:opacity-50"
                      >
                        <Volume2 className="h-3.5 w-3.5" aria-hidden="true" />
                      </button>
                    </div>
                    <audio ref={previewAudioRef} hidden />
                  </div>
                </div>

                {prismNote && (
                  <div
                    className={`flex flex-wrap items-center justify-between gap-2 rounded-xl border px-3 py-2 font-mono-code text-[11px] ${
                      prismNote.hazard >= 2
                        ? "border-[var(--err)]/40 bg-[var(--err)]/10 text-[var(--err)]"
                        : prismNote.hazard === 1
                          ? "border-[var(--saffron-line)] bg-[var(--saffron-soft)] text-[var(--saffron)]"
                          : "border-[var(--indigo-line)] bg-[var(--indigo-soft)] text-[var(--indigo)]"
                    }`}
                  >
                    <span>
                      Prism Risk: {prismNote.hazard >= 2 ? "High" : prismNote.hazard === 1 ? "Medium" : "Low"} ({prismNote.hazard}/2) · {prismNote.domain} ({prismNote.confidence}%) · STEM {prismNote.stemProb}% · Voice {prismNote.speaker}
                    </span>
                    {prismNote.hazard >= 2 && (
                      <button
                        type="button"
                        onClick={runRefine}
                        disabled={refineLoading}
                        className="rounded-full border border-current px-2.5 py-0.5 text-[10px] font-semibold cursor-pointer hover:opacity-80 disabled:opacity-50"
                      >
                        {refineLoading ? "Refining..." : "Run Guarded Refine"}
                      </button>
                    )}
                  </div>
                )}

                {refineNote && (
                  <div
                    className={`rounded-xl border px-3 py-2 font-mono-code text-[11px] ${
                      refineNote.usedLlm
                        ? "border-[var(--sage-line)] bg-[var(--sage-soft)] text-[var(--sage)]"
                        : "border-[var(--saffron-line)] bg-[var(--saffron-soft)] text-[var(--saffron)]"
                    }`}
                  >
                    {refineNote.usedLlm ? (
                      <>LLM Refine ({refineNote.mode}): accepted · {refineNote.latencyMs} ms · 0 guardrail violations</>
                    ) : (
                      <>
                        LLM Refine ({refineNote.mode}): fallback to sanitizer ({refineNote.latencyMs} ms) — {refineNote.fallbackReason}
                        {refineNote.violations.length > 0
                          ? ` [${refineNote.violations.map((v) => v.rule_id).join(", ")}]`
                          : ""}
                      </>
                    )}
                  </div>
                )}

                {/* Clean single-line guard switch */}
                <div className="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-[var(--border)] bg-[var(--surface-muted)]/70 px-3.5 py-2.5">
                  <button
                    type="button"
                    aria-pressed={safeMode}
                    onClick={() => setSafeMode((v) => !v)}
                    className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1 font-mono-code text-xs font-semibold border cursor-pointer transition-colors ${
                      safeMode
                        ? "bg-[var(--sage-soft)] border-[var(--sage-line)] text-[var(--sage)]"
                        : "bg-red-50 border-red-400 text-red-700 [body.high-contrast_&]:bg-[#3b0000] [body.high-contrast_&]:border-[#f87171] [body.high-contrast_&]:text-[#f87171]"
                    }`}
                  >
                    {safeMode ? (
                      <ShieldCheck className="h-3.5 w-3.5" aria-hidden="true" />
                    ) : (
                      <ShieldOff className="h-3.5 w-3.5" aria-hidden="true" />
                    )}
                    <span>bulbul-safe: {safeMode ? "ON" : "OFF"}</span>
                  </button>
                  <span className="text-xs text-[var(--muted)]">
                    {safeMode ? "Sanitizes markup, chunks & checks clipping" : "Raw API bypass for A/B comparison"}
                  </span>
                </div>

                <details className="rounded-2xl border border-[var(--border)] bg-[var(--surface-muted)]/40">
                  <summary className="flex cursor-pointer items-center justify-between px-4 py-2.5 text-xs font-medium text-[var(--ink-secondary)] list-none [&::-webkit-details-marker]:hidden">
                    <span>More settings</span>
                    <ChevronDown className="h-3.5 w-3.5 text-[var(--muted)]" aria-hidden="true" />
                  </summary>
                  <div className="grid grid-cols-1 gap-3 border-t border-[var(--border)] p-4 sm:grid-cols-2">
                    <div>
                      <label htmlFor="tone-sel" className="mb-1 block text-xs text-[var(--muted)]">Tone</label>
                      <select
                        id="tone-sel"
                        value={style}
                        onChange={(e) => setStyle(e.target.value)}
                        className="input-surface w-full rounded-lg px-2.5 py-1.5 text-xs"
                      >
                        <option value="hinglish">Everyday Hinglish</option>
                        <option value="colloquial">Casual Spoken</option>
                        <option value="formal">Formal Textbook</option>
                      </select>
                    </div>
                    <div>
                      <label htmlFor="refine-mode-sel" className="mb-1 block text-xs text-[var(--muted)]">LLM Refine mode</label>
                      <select
                        id="refine-mode-sel"
                        value={refineMode}
                        onChange={(e) => setRefineMode(e.target.value as "clean-ocr" | "spoken" | "hinglish" | "table-to-prose")}
                        className="input-surface w-full rounded-lg px-2.5 py-1.5 text-xs"
                      >
                        <option value="clean-ocr">Clean OCR</option>
                        <option value="spoken">Spoken prose</option>
                        <option value="hinglish">Hinglish rewrite</option>
                        <option value="table-to-prose">Table to prose</option>
                      </select>
                    </div>
                    <div>
                      <label htmlFor="src-lang" className="mb-1 block text-xs text-[var(--muted)]">Source language</label>
                      <select
                        id="src-lang"
                        value={sourceLang}
                        onChange={(e) => setSourceLang(e.target.value)}
                        className="input-surface w-full rounded-lg px-2.5 py-1.5 text-xs"
                      >
                        {(languages.length
                          ? languages
                          : [
                              { code: "en-IN", name: "English", native: "English", native_pro_voices: true },
                              { code: "hi-IN", name: "Hindi", native: "हिन्दी", native_pro_voices: true },
                              { code: "as-IN", name: "Assamese", native: "অসমীয়া", native_pro_voices: true },
                            ]
                        ).map((l) => (
                          <option key={l.code} value={l.code}>{l.name}</option>
                        ))}
                      </select>
                    </div>
                    <div className="sm:col-span-2">
                      <label htmlFor="voice-search" className="mb-1 block text-xs text-[var(--muted)]">
                        Showing {voiceCount} voices (search all 224)
                      </label>
                      <input
                        id="voice-search"
                        type="search"
                        value={voiceQuery}
                        onChange={(e) => setVoiceQuery(e.target.value)}
                        placeholder="Search edtech, gu, audiobook..."
                        className="input-surface w-full rounded-lg px-2.5 py-1.5 text-xs"
                      />
                    </div>
                    <div>
                      <label htmlFor="pace-range" className="mb-1 flex justify-between text-xs text-[var(--muted)]">
                        <span>Speed</span>
                        <span className="font-mono-code text-[var(--ink)]">{pace.toFixed(2)}x</span>
                      </label>
                      <input
                        id="pace-range"
                        type="range"
                        min={0.7}
                        max={1.5}
                        step={0.05}
                        value={pace}
                        onChange={(e) => setPace(Number(e.target.value))}
                        className="w-full"
                      />
                    </div>
                    <div>
                      <label htmlFor="loud-range" className="mb-1 flex justify-between text-xs text-[var(--muted)]">
                        <span>Loudness</span>
                        <span className="font-mono-code text-[var(--ink)]">
                          {loudness.toFixed(1)} {safeMode ? "(<=1.5)" : "(raw)"}
                        </span>
                      </label>
                      <input
                        id="loud-range"
                        type="range"
                        min={0.5}
                        max={2.5}
                        step={0.1}
                        value={loudness}
                        onChange={(e) => setLoudness(Number(e.target.value))}
                        className="w-full"
                      />
                    </div>
                    <label className="flex items-center gap-2 text-xs text-[var(--ink-secondary)] cursor-pointer">
                      <input
                        type="checkbox"
                        checked={translate}
                        onChange={(e) => setTranslate(e.target.checked)}
                      />
                      Auto-translate
                    </label>
                    <label className="flex items-center gap-2 text-xs text-[var(--ink-secondary)] cursor-pointer">
                      <input
                        type="checkbox"
                        checked={stem}
                        onChange={(e) => setStem(e.target.checked)}
                      />
                      Expand STEM, INR &amp; dates
                    </label>
                  </div>
                </details>

                <div className="flex flex-wrap items-center gap-3 pt-1">
                  <button
                    type="button"
                    disabled={loading}
                    onClick={() => narrate()}
                    className="btn-primary-pill inline-flex items-center gap-2 rounded-full px-6 py-2.5 text-sm font-medium cursor-pointer disabled:opacity-55"
                  >
                    <span>{loading ? "Preparing..." : safeMode ? "Listen" : "Send Raw"}</span>
                    <ArrowRight className="h-4 w-4" aria-hidden="true" />
                  </button>
                </div>
              </div>

              {/* Right calm reader column */}
              <div className="flex flex-col justify-center p-5 sm:p-7">
                {!narration && !loading && !error && (
                  <div className="flex flex-col items-center justify-center rounded-2xl border border-dashed border-[var(--border-strong)] bg-[var(--surface-prose)] px-6 py-16 text-center">
                    <p className="font-serif-display m-0 text-2xl font-normal text-[var(--ink)]">
                      Ready to read aloud
                    </p>
                    <p className="mt-1.5 max-w-xs text-sm text-[var(--muted)]">
                      Pick a sample or paste text, then listen with side-by-side safety metrics.
                    </p>
                    <button
                      type="button"
                      onClick={() => {
                        selectSample(SAMPLES[0]);
                        narrate({
                          text: SAMPLES[0].text,
                          sourceLang: SAMPLES[0].lang,
                          targetLang: SAMPLES[0].targetLang,
                          speaker: null,
                          style: SAMPLES[0].style,
                        });
                      }}
                      className="btn-secondary-pill mt-5 inline-flex items-center gap-1.5 rounded-full px-4 py-2 text-xs font-medium cursor-pointer"
                    >
                      <span>Try JEE Physics</span>
                      <ArrowRight className="h-3.5 w-3.5" aria-hidden="true" />
                    </button>
                  </div>
                )}

                {loading && (
                  <div className="flex flex-col items-center justify-center rounded-2xl border border-[var(--border)] bg-[var(--surface-prose)] px-6 py-16 text-center">
                    <div className="h-1 w-40 overflow-hidden rounded-full bg-[var(--border)]">
                      <motion.div
                        initial={{ x: "-100%" }}
                        animate={{ x: "100%" }}
                        transition={{ repeat: Infinity, duration: 1.2, ease: "easeInOut" }}
                        className="h-full w-1/2 rounded-full bg-[var(--saffron-bright)]"
                      />
                    </div>
                    <p className="mt-4 text-sm text-[var(--muted)]">
                      Synthesizing with bulbul:v4-pro...
                    </p>
                  </div>
                )}

                {error && !loading && (
                  <div
                    role="alert"
                    className="rounded-2xl border border-[var(--err-line)] bg-[var(--err-soft)] p-5 text-sm text-[var(--err)]"
                  >
                    <p className="font-semibold m-0">
                      {!safeMode ? "Raw bulbul:v4-pro Error (bulbul-safe OFF)" : "Request failed"}
                    </p>
                    <p className="mt-1 m-0 break-words">{error}</p>
                    {!safeMode && (
                      <>
                        <p className="mt-2 m-0 text-xs text-[var(--muted)]">
                          Raw mode sent unsanitized text directly to{" "}
                          <code className="font-mono-code">POST /text-to-speech</code> without chunking, concurrency limits, or loudness clamping.
                        </p>
                        <button
                          type="button"
                          onClick={() => {
                            setSafeMode(true);
                            narrate({ safe: true });
                          }}
                          className="btn-primary-pill mt-4 rounded-full px-4 py-1.5 text-xs font-medium cursor-pointer"
                        >
                          Re-run with bulbul-safe ON
                        </button>
                      </>
                    )}
                  </div>
                )}

                {narration && !loading && !error && (
                  <div className="flex flex-col gap-4">
                    <div className="rounded-2xl border border-[var(--indigo-line)] border-l-[3px] border-l-[var(--saffron-bright)] bg-[var(--surface-prose)] p-5">
                      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
                        <span className="font-mono-code text-[11px] font-semibold uppercase tracking-wider text-[var(--indigo)]">
                          Page {chunkIdx + 1} / {Math.max(1, chunks.length)}
                        </span>
                        <span
                          className={`rounded-full px-2.5 py-0.5 font-mono-code text-[11px] font-medium border ${
                            narration.bulbul_safe === false
                              ? "bg-[var(--err-soft)] border-[var(--err-line)] text-[var(--err)]"
                              : postClipped > 0
                                ? "bg-[var(--saffron-soft)] border-[var(--saffron-line)] text-[var(--saffron)]"
                                : "bg-[var(--sage-soft)] border-[var(--sage-line)] text-[var(--sage)]"
                          }`}
                        >
                          {narration.clipping
                            ? narration.bulbul_safe === false
                              ? `${narration.clipping.duration_sec}s · clipped ${postClipped}`
                              : rawClipped > 0
                                ? `${narration.clipping.duration_sec}s · ${postClipped} clipped · fixed ${rawClipped} raw`
                                : `${narration.clipping.duration_sec}s · ${postClipped} clipped`
                            : `${narration.total_ms} ms`}
                        </span>
                      </div>
                      <p
                        className="m-0 text-[1.1rem] leading-[1.8] text-[var(--ink)] whitespace-pre-wrap"
                        style={{ fontFamily: "var(--font-serif)" }}
                      >
                        {activeChunk?.text || narration.sanitized_text}
                      </p>
                      <div className="mt-4 h-[3px] overflow-hidden rounded-full bg-[var(--border)]">
                        <div
                          className="h-full bg-[var(--saffron-bright)] transition-all duration-300"
                          style={{ width: `${((chunkIdx + 1) / Math.max(1, chunks.length)) * 100}%` }}
                        />
                      </div>
                    </div>

                    {masterUrl && (
                      <audio
                        ref={masterAudioRef}
                        controls
                        src={masterUrl}
                        onPlay={() => {
                          setLastTarget("master");
                          if (chunkAudioRef.current && !chunkAudioRef.current.paused) {
                            chunkAudioRef.current.pause();
                          }
                        }}
                        className="w-full"
                      />
                    )}
                    <audio
                      ref={chunkAudioRef}
                      hidden
                      onEnded={() => {
                        if (chunkIdx + 1 < chunks.length) playChunkAt(chunkIdx + 1);
                      }}
                    />

                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex gap-2">
                        <button
                          type="button"
                          disabled={chunkIdx <= 0}
                          onClick={() => playChunkAt(chunkIdx - 1)}
                          className="btn-secondary-pill rounded-full px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed"
                        >
                          Prev (J)
                        </button>
                        <button
                          type="button"
                          disabled={chunkIdx >= Math.max(0, chunks.length - 1)}
                          onClick={() => playChunkAt(chunkIdx + 1)}
                          className="btn-secondary-pill rounded-full px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed"
                        >
                          Next (L)
                        </button>
                      </div>
                      <div className="flex gap-2">
                        <button
                          type="button"
                          onClick={exportPack}
                          className="btn-secondary-pill rounded-full px-3 py-1.5 text-xs font-medium cursor-pointer"
                        >
                          Offline Pack
                        </button>
                        {masterUrl && (
                          <a
                            href={masterUrl}
                            download="drishtibook-chapter.wav"
                            className="btn-secondary-pill inline-flex items-center gap-1 rounded-full px-3 py-1.5 text-xs font-medium no-underline"
                          >
                            <Download className="h-3.5 w-3.5" aria-hidden="true" />
                            WAV
                          </a>
                        )}
                      </div>
                    </div>

                    {/* Compact Bulbul Safe Guard Summary directly in Listen tab */}
                    <div className="rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3.5 py-3 text-xs">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="font-mono-code text-[11px] font-semibold text-[var(--ink)]">
                          {narration.bulbul_safe === false ? "Raw Mode (No Guards)" : "Bulbul Safe Guard Summary"}
                        </span>
                        {narration.clipping && (
                          <span className="font-mono-code text-[11px] text-[var(--muted)]">
                            {[
                              narration.clipping.lufs != null ? `${narration.clipping.lufs.toFixed(1)} LUFS` : "",
                              narration.clipping.true_peak_dbtp != null ? `${narration.clipping.true_peak_dbtp.toFixed(1)} dBTP` : "",
                              `clipped ${postClipped}${rawClipped > 0 && rawClipped !== postClipped ? ` (raw ${rawClipped})` : ""}`,
                            ]
                              .filter(Boolean)
                              .join(" · ")}
                          </span>
                        )}
                      </div>
                      {(narration.repairs?.length ?? 0) > 0 && (
                        <div className="mt-2 flex flex-wrap gap-1">
                          {narration.repairs!.slice(0, 6).map((r, i) => (
                            <span
                              key={i}
                              className="rounded-full border border-[var(--indigo-line)] bg-[var(--indigo-soft)] px-2 py-0.5 font-mono-code text-[10px] text-[var(--indigo)]"
                            >
                              {r}
                            </span>
                          ))}
                        </div>
                      )}
                      {narration.sanitized_text && (
                        <details className="mt-2">
                          <summary className="cursor-pointer text-[11px] text-[var(--muted)] hover:text-[var(--ink)]">
                            {narration.bulbul_safe === false
                              ? "View raw text sent to bulbul:v4-pro"
                              : "View sanitized text sent to bulbul:v4-pro"}
                          </summary>
                          <div className="mt-1.5 whitespace-pre-wrap break-words rounded-lg border border-[var(--border)] bg-[var(--surface-prose)] p-2.5 font-mono-code text-[11px] text-[var(--ink)]">
                            {narration.sanitized_text}
                          </div>
                        </details>
                      )}
                    </div>

                    {chunks.length > 1 && (
                      <details className="rounded-xl border border-[var(--border)] bg-[var(--surface-muted)]/40">
                        <summary className="cursor-pointer px-3.5 py-2 text-xs font-medium text-[var(--ink-secondary)]">
                          All pages ({chunks.length})
                        </summary>
                        <div className="flex max-h-52 flex-col gap-1.5 overflow-y-auto p-3 pt-1">
                          {chunks.map((c, i) => (
                            <button
                              key={c.index}
                              type="button"
                              onClick={() => playChunkAt(i)}
                              className={`rounded-lg border p-2.5 text-left text-xs cursor-pointer transition-colors ${
                                i === chunkIdx
                                  ? "border-[var(--saffron-bright)] bg-[var(--saffron-soft)]"
                                  : "border-[var(--border)] bg-[var(--surface)] hover:border-[var(--border-strong)]"
                              }`}
                            >
                              <div className="mb-0.5 font-mono-code text-[10px] text-[var(--muted)]">
                                Page {i + 1} · {c.chars} chars · {c.latency_ms} ms
                              </div>
                              <div className="line-clamp-2 text-[var(--ink)]">{c.text}</div>
                            </button>
                          ))}
                        </div>
                      </details>
                    )}
                  </div>
                )}
              </div>
            </motion.div>
          )}

          {tab === "doubt" && (
            <motion.div
              key="doubt"
              id="reader-panel-doubt"
              role="tabpanel"
              aria-labelledby="reader-tab-doubt"
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              transition={{ duration: 0.16 }}
              className="mx-auto flex max-w-2xl flex-col gap-4 px-5 py-10 sm:px-8"
            >
              <div>
                <h2 className="font-serif-display m-0 text-2xl font-normal text-[var(--ink)]">
                  Ask about this chapter
                </h2>
                <p className="mt-1 m-0 text-sm text-[var(--muted)]">
                  Answers stay grounded in the active text ({charCount.toLocaleString()} chars) and play back aloud.
                </p>
              </div>
              <div className="flex gap-2">
                <label htmlFor="doubt-input" className="sr-only">
                  Ask a question about this chapter
                </label>
                <input
                  id="doubt-input"
                  type="text"
                  value={doubtInput}
                  onChange={(e) => setDoubtInput(e.target.value)}
                  onKeyDown={(e) => e.key === "Enter" && askDoubt()}
                  placeholder="e.g. Kinetic energy formula kya hai?"
                  className="input-surface min-w-0 flex-1 rounded-full px-4 py-2.5 text-sm"
                />
                <button
                  type="button"
                  disabled={doubtLoading}
                  onClick={askDoubt}
                  className="btn-primary-pill rounded-full px-5 py-2.5 text-sm font-medium cursor-pointer disabled:opacity-55"
                >
                  {doubtLoading ? "Asking..." : "Ask"}
                </button>
              </div>
              <div className="flex items-center gap-3">
                <button
                  type="button"
                  onClick={toggleMic}
                  aria-pressed={recording}
                  className={`inline-flex items-center gap-1.5 rounded-full px-4 py-1.5 text-xs font-medium border cursor-pointer ${
                    recording
                      ? "bg-[var(--err)] border-[var(--err)] text-white"
                      : "btn-secondary-pill"
                  }`}
                >
                  {recording ? (
                    <Square className="h-3.5 w-3.5" aria-hidden="true" />
                  ) : (
                    <Mic className="h-3.5 w-3.5" aria-hidden="true" />
                  )}
                  <span>{recording ? "Stop & Ask" : "Speak Doubt (M)"}</span>
                </button>
                {doubtStatus && (
                  <span role="status" aria-live="polite" className="text-xs text-[var(--muted)]">
                    {doubtStatus}
                  </span>
                )}
              </div>
              {doubtAnswer && (
                <div className="rounded-2xl border border-[var(--border)] bg-[var(--surface-prose)] p-5">
                  <p className="m-0 text-xs text-[var(--muted)]">
                    <strong className="text-[var(--ink)]">Asked:</strong> {doubtAnswer.q}
                  </p>
                  <p className="mt-2 mb-3 text-sm leading-relaxed text-[var(--ink)]">{doubtAnswer.a}</p>
                  <audio controls src={doubtAnswer.url} className="w-full" />
                  {doubtAnswer.retrievalModel && (
                    <p className="mt-2.5 m-0 font-mono-code text-[10.5px] text-[var(--muted)]">
                      Grounded via Token Factory {doubtAnswer.retrievalModel}
                      {typeof doubtAnswer.topScore === "number" ? ` · top match ${doubtAnswer.topScore.toFixed(2)}` : ""}
                      {doubtAnswer.passageCount ? ` (${doubtAnswer.passageCount} passages)` : ""}
                    </p>
                  )}
                </div>
              )}
            </motion.div>
          )}

          {tab === "notes" && (
            <motion.div
              key="notes"
              id="reader-panel-notes"
              role="tabpanel"
              aria-labelledby="reader-tab-notes"
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              transition={{ duration: 0.16 }}
              className="grid grid-cols-1 md:grid-cols-2"
            >
              <div className="border-b border-[var(--border)] p-5 sm:p-7 md:border-b-0 md:border-r">
                <div className="flex items-center justify-between gap-2">
                  <h2 className="font-serif-display m-0 text-xl font-normal text-[var(--ink)]">
                    Summary &amp; Flashcards
                  </h2>
                  <button
                    type="button"
                    disabled={aidLoading}
                    onClick={generateAid}
                    className="btn-primary-pill rounded-full px-4 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                  >
                    {aidLoading ? "Generating..." : "Generate"}
                  </button>
                </div>
                {!studyAid ? (
                  <p className="mt-3 text-sm text-[var(--muted)]">
                    Create concise bullets and flashcards via{" "}
                    <code className="font-mono-code text-xs text-[var(--indigo)] whitespace-nowrap">sarvam-105b-conversations</code>.
                  </p>
                ) : (
                  <div className="mt-4 flex flex-col gap-3">
                    <ul className="m-0 list-disc space-y-1 pl-5 text-sm text-[var(--ink-secondary)]">
                      {studyAid.summary.map((b, i) => (
                        <li key={i}>{b}</li>
                      ))}
                    </ul>
                    {studyAid.flashcards.map((fc, i) => (
                      <details
                        key={i}
                        className="rounded-xl border border-[var(--border)] bg-[var(--surface-prose)] px-3.5 py-2.5 text-sm"
                      >
                        <summary className="cursor-pointer font-medium text-[var(--ink)]">{fc.q}</summary>
                        <p className="mt-2 m-0 text-[var(--ink-secondary)]">{fc.a}</p>
                      </details>
                    ))}
                  </div>
                )}
              </div>

              <div className="p-5 sm:p-7">
                <div className="flex items-center justify-between gap-2">
                  <h2 className="font-serif-display m-0 text-xl font-normal text-[var(--ink)]">
                    bulbul-safe Report
                  </h2>
                  {narration && (
                    <button
                      type="button"
                      onClick={copyReport}
                      className="btn-secondary-pill inline-flex items-center gap-1 rounded-full px-3 py-1.5 text-xs font-medium cursor-pointer"
                    >
                      {copiedReport ? <Check className="h-3.5 w-3.5" aria-hidden="true" /> : <Copy className="h-3.5 w-3.5" aria-hidden="true" />}
                      <span>{copiedReport ? "Copied" : "Copy"}</span>
                    </button>
                  )}
                </div>
                {!narration && error ? (
                  <div
                    role="alert"
                    className="mt-4 rounded-2xl border border-[var(--err-line)] bg-[var(--err-soft)] p-5 text-sm text-[var(--err)]"
                  >
                    <p className="font-semibold m-0">
                      {!safeMode ? "Raw bulbul:v4-pro Error (bulbul-safe OFF)" : "Request failed"}
                    </p>
                    <p className="mt-1 m-0 break-words">{error}</p>
                    {!safeMode && (
                      <>
                        <p className="mt-2 m-0 text-xs text-[var(--muted)]">
                          Raw mode sent unsanitized text directly to{" "}
                          <code className="font-mono-code">POST /text-to-speech</code> without chunking, concurrency limits, or loudness clamping.
                        </p>
                        <button
                          type="button"
                          onClick={() => {
                            setSafeMode(true);
                            narrate({ safe: true });
                          }}
                          className="btn-primary-pill mt-4 rounded-full px-4 py-1.5 text-xs font-medium cursor-pointer"
                        >
                          Re-run with bulbul-safe ON
                        </button>
                      </>
                    )}
                  </div>
                ) : !narration ? (
                  <p className="mt-3 text-sm text-[var(--muted)]">
                    Run narration first to inspect clipping metrics, repairs, retries, and Sarvam request IDs.
                  </p>
                ) : (
                  <div className="mt-4 flex flex-col gap-3">
                    <div className="flex flex-wrap gap-1.5 font-mono-code text-[11px]">
                      <span className="rounded-full border border-[var(--border)] bg-[var(--surface-muted)] px-2.5 py-0.5">
                        {narration.bulbul_safe === false ? "RAW" : "SAFE"}
                      </span>
                      {narration.clipping && (
                        <span className="rounded-full border border-[var(--border)] bg-[var(--surface-muted)] px-2.5 py-0.5">
                          raw clipped {rawClipped} · peak {narration.clipping.peak}
                        </span>
                      )}
                      {narration.telemetry && (
                        <span className="rounded-full border border-[var(--border)] bg-[var(--surface-muted)] px-2.5 py-0.5">
                          retries {narration.telemetry.total_retries}
                        </span>
                      )}
                    </div>
                    {(narration.repairs || []).length > 0 && (
                      <ul className="m-0 list-disc space-y-1 pl-5 text-xs text-[var(--saffron)]">
                        {narration.repairs!.map((r, i) => (
                          <li key={i}>{r}</li>
                        ))}
                      </ul>
                    )}
                    <p className="m-0 break-all font-mono-code text-[11px] text-[var(--muted)]">
                      Request IDs: {(narration.request_ids || []).join(", ") || "n/a"}
                    </p>
                  </div>
                )}
              </div>
            </motion.div>
          )}
      </motion.section>
    </div>
  );
}
