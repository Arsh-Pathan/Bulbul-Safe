export async function parseJsonSafe<T = Record<string, unknown>>(
  res: Response
): Promise<T> {
  const ct = res.headers.get("content-type") || "";
  if (ct.includes("application/json")) {
    return (await res.json()) as T;
  }
  const text = await res.text();
  return {
    ok: false,
    error: text.trim() || `HTTP ${res.status}`,
  } as T;
}

export interface LanguageInfo {
  code: string;
  name: string;
  native: string;
  native_pro_voices: boolean;
}

export interface VoiceItem {
  id: string;
  name: string;
  lang_tag: string;
  style: string;
  routed_via?: string | null;
}

export interface ClippingReport {
  sample_rate: number;
  num_channels: number;
  duration_sec: number;
  peak: number;
  rms_db: number;
  clipped_samples: number;
  clip_pct: number;
  raw_peak: number;
  raw_clipped_samples: number;
  lufs?: number;
  true_peak_dbtp?: number;
}

export interface TelemetrySummary {
  total_chars: number;
  total_chunks: number;
  total_retries: number;
  avg_chunk_ms: number;
  headroom_applied: boolean;
}

export interface NarrateChunk {
  index: number;
  text: string;
  chars: number;
  latency_ms: number;
  audio_base64?: string;
}

export interface NarrateResponse {
  ok: boolean;
  error?: string;
  bulbul_safe?: boolean;
  mime_type?: string;
  audio_base64?: string;
  audio_bytes?: number;
  sanitized_text?: string;
  translated_text?: string | null;
  repairs?: string[];
  warnings?: string[];
  request_ids?: string[];
  clipping?: ClippingReport | null;
  telemetry?: TelemetrySummary | null;
  total_ms?: number;
  chunks?: NarrateChunk[];
}

export interface SanitizeEvent {
  rule_id: string;
  count: number;
  sample: string;
}

export interface SandboxChunk {
  index: number;
  text: string;
  chars: number;
  emotion: string;
  boundary: string;
}

export interface SandboxResponse {
  ok: boolean;
  error?: string;
  sanitized?: {
    text: string;
    events: SanitizeEvent[];
    char_count: number;
    has_speakable_text: boolean;
  };
  chunks?: SandboxChunk[];
}

export interface AuditEvidence {
  model?: string;
  probe_count?: number;
  timestamp_unix?: number;
  checks?: Array<Record<string, unknown> & { probe: string }>;
}

export function b64ToBlobUrl(b64: string, mime: string): string {
  const safeMime = mime && mime.startsWith("audio/") ? mime : "audio/wav";
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return URL.createObjectURL(new Blob([bytes], { type: safeMime }));
}

export function collectRequestIds(
  obj: unknown,
  out: Set<string> = new Set()
): string[] {
  if (!obj || typeof obj !== "object") return Array.from(out);
  if (Array.isArray(obj)) {
    for (const item of obj) collectRequestIds(item, out);
    return Array.from(out);
  }
  for (const [k, v] of Object.entries(obj as Record<string, unknown>)) {
    if (k.includes("request_id") && typeof v === "string" && v.trim()) {
      out.add(v.trim());
    } else if (v && typeof v === "object") {
      collectRequestIds(v, out);
    }
  }
  return Array.from(out);
}
