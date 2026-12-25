const STORAGE_KEY = "drishtibook_sarvam_key";
const STATE_KEY = "drishtibook_reader_state_v2";

const SAMPLES = [
  {
    label: "NCERT Science",
    lang: "en-IN",
    text: "## Chapter 10: Light — Reflection and Refraction\n\nWhen a ray of light travels from air into glass, it bends toward the normal. The mirror formula connects object distance u, image distance v, and focal length f: 1/v + 1/u = 1/f.\n\n**Key Law:** The angle of incidence is always equal to the angle of reflection. For a spherical mirror, if the radius of curvature is 20 cm, then f = 10 cm. Notice also that water freezes at 0°C and boils at 100°C, and kinetic energy grows as v^2 (so doubling speed makes energy ≥ 4× higher).",
  },
  {
    label: "Hinglish Notes",
    lang: "hi-IN",
    text: "आज के chapter में हम Light और Reflection का simple concept समझते हैं। जब light की एक ray air से glass में travel करती है, तो वह normal की तरफ bend होती है।\n\nMirror formula याद रखना बहुत easy है: 1/v + 1/u = 1/f. अगर radius of curvature 20 cm है, तो focal length f = 10 cm होगी।",
  },
  {
    label: "History 1857",
    lang: "en-IN",
    text: "On 10 May 1857, sepoys in Meerut rose in rebellion and marched overnight to Delhi. Within weeks, uprisings spread across Kanpur, Lucknow, Jhansi, and Arrah.\n\nRani Lakshmibai of Jhansi, Kunwar Singh of Bihar, and Begum Hazrat Mahal of Awadh became enduring symbols of courage. Although the revolt was eventually suppressed in 1858, it ended the rule of the East India Company and reshaped India's struggle for freedom.",
  },
  {
    label: "HTML Stress-Test",
    lang: "en-IN",
    text: "<b>Concurrency &amp; Rate Limits:</b> When calling a production speech API with a limit of 4 in-flight requests, firing 5 requests in parallel causes HTTP 429 errors! [YAWN] (whispering) That is why a semaphore bounding concurrency to ≤ 4 with exponential backoff keeps audio pipelines reliable.\n\nAlways sanitize unsupported HTML tags like <break time='1s'/> before synthesis so screen readers never speak raw markup aloud.",
  },
  {
    label: "Hindi",
    lang: "hi-IN",
    text: "सुबह की हल्की धूप में जब हम वाराणसी के पुराने घाटों की ओर निकले, तो चारों तरफ़ मंदिरों की घंटियों और नदी की शांत लहरों की आवाज़ गूँज रही थी। किनारे पर बैठे नाविक अपनी नाव तैयार कर रहे थे।\n\nहमने गरम कुल्हड़ वाली चाय पी और दशाश्वमेध घाट की सीढ़ियों पर बैठकर सूरज को गंगा के पानी पर सुनहरी चमक बिखेरते देखा। उस पल शहर की सारी भागदौड़ थम सी गई थी।",
  },
];

const el = (id) => document.getElementById(id);

let envHasKey = false;
let allVoices = [];
let languages = [];
let scale = 1.0;
let activeChunks = [];
let activeChunkIndex = -1;
let masterAudioEl = null;
let chunkAudioEl = null;
let lastPlayedTarget = "master";
let currentMasterUrl = null;
let currentPreviewUrl = null;
let currentDoubtUrl = null;
let mediaRecorder = null;
let micChunks = [];
let lastNarration = null;
let lastStudyAid = null;
let bulbulSafeEnabled = true;
let currentStyleText = "";
let loadTimer = null;

const LANG_TAG_NAMES = {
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

function titleCase(s) {
  return String(s || "")
    .split(/[_\s]+/)
    .filter(Boolean)
    .map((w) => w.charAt(0).toUpperCase() + w.slice(1))
    .join(" ");
}

function prettyVoice(v, recommended) {
  const lang = LANG_TAG_NAMES[v.lang_tag] || v.lang_tag;
  return `${titleCase(v.name)} · ${titleCase(v.style)} · ${lang}${recommended ? "  (recommended)" : ""}`;
}

function currentStyleLabel() {
  const v = el("styleSelect").value;
  return v === "hinglish" ? "Everyday Hinglish" : v === "colloquial" ? "Casual Spoken" : "Formal";
}

function startLoading(styleLabel) {
  setActiveTab("read");
  const exportsBar = el("readExports");
  if (exportsBar) exportsBar.style.display = "none";
  const translating = el("translateCheck").checked && el("sourceLang").value !== el("targetLang").value;
  const steps = bulbulSafeEnabled
    ? [
        "Cleaning text and formulas",
        translating ? `Translating to ${styleLabel}` : null,
        "Narrating with bulbul:v4-pro",
        "Stitching and checking audio",
      ].filter(Boolean)
    : ["Sending raw text to bulbul:v4-pro"];
  el("playerArea").className = "empty-box book-empty is-loading";
  el("playerArea").innerHTML = `
    <p class="book-empty-title">Preparing your chapter</p>
    <ol class="load-steps">${steps.map((s, i) => `<li${i === 0 ? ' class="active"' : ""}>${escapeHtml(s)}</li>`).join("")}</ol>
    <div class="load-bar" aria-hidden="true"><span></span></div>
  `;
  let idx = 0;
  clearInterval(loadTimer);
  loadTimer = setInterval(() => {
    const items = el("playerArea").querySelectorAll(".load-steps li");
    if (!items.length || idx >= items.length - 1) return;
    items[idx].className = "done";
    idx += 1;
    items[idx].className = "active";
  }, 2600);
}

function stopLoading() {
  clearInterval(loadTimer);
  loadTimer = null;
}

function showReaderError(msg) {
  el("playerArea").className = "empty-box book-empty";
  el("playerArea").innerHTML = `
    <p class="book-empty-title">Could not prepare this chapter</p>
    <p class="empty-copy">${escapeHtml(msg)}</p>
  `;
}

function setActiveTab(name) {
  const map = {
    read: ["tabRead", "panelRead"],
    doubt: ["tabDoubt", "panelDoubt"],
    notes: ["tabNotes", "panelNotes"],
  };
  Object.entries(map).forEach(([key, [tabId, panelId]]) => {
    const active = key === name;
    const t = el(tabId);
    const p = el(panelId);
    if (t) t.setAttribute("aria-selected", String(active));
    if (p) p.hidden = !active;
  });
}

function updateNotesBadge(text) {
  const badge = el("notesBadge");
  if (!badge) return;
  if (text) {
    badge.textContent = text;
    badge.style.display = "inline-flex";
  } else {
    badge.style.display = "none";
  }
}

function updateSafeToggleUI() {
  const btn = el("safeToggleBtn");
  const banner = el("rawModeBanner");
  const note = el("loudnessNote");
  const narrateBtn = el("narrateBtn");
  if (!btn) return;
  if (bulbulSafeEnabled) {
    btn.textContent = "bulbul-safe: ON";
    btn.classList.add("is-on");
    btn.classList.remove("is-off");
    btn.setAttribute("aria-pressed", "true");
    if (banner) banner.style.display = "none";
    if (note) note.textContent = "(clamped ≤ 1.5)";
    if (narrateBtn) narrateBtn.textContent = "Listen to Chapter →";
  } else {
    btn.textContent = "bulbul-safe: OFF (Raw)";
    btn.classList.remove("is-on");
    btn.classList.add("is-off");
    btn.setAttribute("aria-pressed", "false");
    if (banner) banner.style.display = "block";
    if (note) note.textContent = "(RAW unclamped!)";
    if (narrateBtn) narrateBtn.textContent = "Send Raw to bulbul:v4-pro →";
  }
}

function announce(msg) {
  el("ariaLive").textContent = msg;
}

function escapeHtml(s) {
  return String(s ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function getHeaders() {
  const h = { "Content-Type": "application/json" };
  const k = sessionStorage.getItem(STORAGE_KEY) || "";
  if (k) h["x-sarvam-api-key"] = k;
  return h;
}

function revokeUrl(url) {
  if (url && typeof url === "string" && url.startsWith("blob:")) {
    try {
      URL.revokeObjectURL(url);
    } catch {
      // ignore
    }
  }
}

function revokeChunkUrls() {
  activeChunks.forEach((c) => revokeUrl(c && c.url));
}

function b64ToBlobUrl(b64, mime) {
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return URL.createObjectURL(new Blob([bytes], { type: mime }));
}

function loadSavedState() {
  try {
    return JSON.parse(localStorage.getItem(STATE_KEY) || "{}");
  } catch {
    return {};
  }
}

function saveState() {
  try {
    localStorage.setItem(
      STATE_KEY,
      JSON.stringify({
        chapter: el("chapterInput").value,
        sourceLang: el("sourceLang").value,
        targetLang: el("targetLang").value,
        translationStyle: el("styleSelect").value,
        bulbulSafe: bulbulSafeEnabled,
        paperPages: document.body.classList.contains("paper-pages"),
        scale,
        highContrast: document.body.classList.contains("high-contrast"),
        activeChunkIndex,
      })
    );
  } catch {
    // Ignore storage quota errors
  }
}

function updateKeyUI() {
  const pill = el("keyStatus");
  if (sessionStorage.getItem(STORAGE_KEY)) {
    pill.textContent = "Session key";
    pill.className = "key-dot ok";
  } else if (envHasKey) {
    pill.textContent = "Key ready";
    pill.className = "key-dot ok";
  } else {
    pill.textContent = "No key";
    pill.className = "key-dot missing";
  }
}

async function loadVoices(preferredLang, query = "") {
  const params = new URLSearchParams();
  if (query.trim()) {
    params.set("q", query.trim());
  } else if (preferredLang) {
    const langObj = languages.find((l) => l.code === preferredLang);
    if (langObj && langObj.native_pro_voices) {
      params.set("lang", preferredLang);
    }
  }
  const res = await fetch(`/api/voices?${params.toString()}`);
  const data = await res.json();
  allVoices = data.voices || [];
  el("voiceCount").textContent = String(data.count || 0);

  const sel = el("voiceSelect");
  sel.innerHTML = "";
  const useHinglishRec =
    !query.trim() &&
    preferredLang === "hi-IN" &&
    el("styleSelect").value === "hinglish" &&
    data.recommended_hinglish_reader;
  const rec = useHinglishRec ? data.recommended_hinglish_reader : data.recommended_reader;
  allVoices.forEach((v) => {
    const opt = document.createElement("option");
    opt.value = v.id;
    opt.textContent = prettyVoice(v, rec && v.id === rec);
    opt.title = v.id;
    if (rec && v.id === rec) opt.selected = true;
    sel.appendChild(opt);
  });
}

async function previewVoice() {
  const btn = el("previewVoiceBtn");
  const speaker = el("voiceSelect").value;
  const language_code = el("targetLang").value;
  if (!speaker) return;
  btn.disabled = true;
  const prevLabel = btn.textContent;
  btn.textContent = "Loading...";
  try {
    const res = await fetch("/api/preview-voice", {
      method: "POST",
      headers: getHeaders(),
      body: JSON.stringify({ speaker, language_code }),
    });
    const data = await res.json();
    if (!data.ok) {
      el("narrateStatus").textContent = `Preview failed: ${data.error}`;
      return;
    }
    revokeUrl(currentPreviewUrl);
    currentPreviewUrl = b64ToBlobUrl(data.audio_base64, data.mime_type);
    const p = el("previewAudio");
    p.src = currentPreviewUrl;
    p.play().catch(() => {});
    el("narrateStatus").textContent = `Previewed ${speaker} (${data.total_ms} ms)`;
    announce(`Previewing voice ${speaker}`);
  } catch (err) {
    el("narrateStatus").textContent = `Preview error: ${err.message}`;
  } finally {
    btn.disabled = false;
    btn.textContent = prevLabel;
  }
}

function playChunkAt(index) {
  if (!activeChunks.length) return;
  const clamped = Math.max(0, Math.min(activeChunks.length - 1, index));
  activeChunkIndex = clamped;
  saveState();
  const ch = activeChunks[clamped];

  if (masterAudioEl && !masterAudioEl.paused) masterAudioEl.pause();
  if (chunkAudioEl && ch.url) {
    lastPlayedTarget = "chunk";
    chunkAudioEl.src = ch.url;
    chunkAudioEl.play().catch(() => {});
  }
  const folio = el("activePageFolio");
  const textEl = el("activePageText");
  if (folio) folio.textContent = `PAGE ${clamped + 1} OF ${activeChunks.length} · ${currentStyleText}`;
  const fill = el("pageProgressFill");
  if (fill) fill.style.width = `${((clamped + 1) / activeChunks.length) * 100}%`;
  if (textEl) textEl.textContent = ch.text;

  document.querySelectorAll(".chunk-btn").forEach((b, i) => {
    b.classList.toggle("active", i === clamped);
    if (i === clamped) b.scrollIntoView({ block: "nearest", behavior: "smooth" });
  });
  announce(`Page ${clamped + 1} of ${activeChunks.length}`);
}

function exportOfflineStudyPack() {
  if (!lastNarration) return;
  const aid = lastStudyAid || {};
  const bullets = Array.isArray(aid.summary) ? aid.summary : [];
  const cards = Array.isArray(aid.flashcards) ? aid.flashcards : [];
  const html = `<!doctype html>
<html lang="${escapeHtml(el("targetLang").value)}">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width,initial-scale=1.0" />
  <title>DrishtiBook Offline Study Pack</title>
  <style>
    body{font-family:"Plus Jakarta Sans",system-ui,sans-serif;max-width:820px;margin:0 auto;padding:24px;line-height:1.6;background:#fcfcfc;color:#1f1f1f}
    h1,h2{color:#212191}
    audio{width:100%;margin:12px 0}
    .card{background:#ffffff;border:1px solid #e6e6e6;border-radius:16px;padding:18px;margin:16px 0;box-shadow:0 0 28px rgba(0,0,0,0.045)}
    details{border-top:1px solid #f0f0f0;padding:8px 0}
    summary{cursor:pointer;font-weight:600}
  </style>
</head>
<body>
  <h1>DrishtiBook Offline Study Pack</h1>
  <p>Generated with <strong>bulbul-safe (Rust)</strong> · Language: ${escapeHtml(el("targetLang").value)} · Voice: ${escapeHtml(el("voiceSelect").value)}</p>
  <div class="card">
    <h2>Offline Audio</h2>
    <audio controls src="data:${escapeHtml(lastNarration.mime_type)};base64,${lastNarration.audio_base64}"></audio>
  </div>
  <div class="card">
    <h2>Chapter Text (Sanitized for Speech)</h2>
    <p>${escapeHtml(lastNarration.sanitized_text).replace(/\n/g, "<br>")}</p>
  </div>
  ${
    bullets.length || cards.length
      ? `<div class="card">
          <h2>Summary &amp; Active-Recall Flashcards</h2>
          <ul>${bullets.map((b) => `<li>${escapeHtml(b)}</li>`).join("")}</ul>
          ${cards.map((c) => `<details><summary>${escapeHtml(c.q)}</summary><p>${escapeHtml(c.a)}</p></details>`).join("")}
        </div>`
      : ""
  }
</body>
</html>`;
  const blob = new Blob([html], { type: "text/html;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = `drishtibook-study-pack-${el("targetLang").value}.html`;
  a.click();
  URL.revokeObjectURL(url);
  announce("Offline study pack exported.");
}

async function copyBugReport() {
  if (!lastNarration) return;
  const clip = lastNarration.clipping;
  const tel = lastNarration.telemetry;
  const md = [
    `### Bulbul v4 Pro Issue / QA Report (via bulbul-safe)`,
    `- **Language / Voice:** \`${el("targetLang").value}\` / \`${el("voiceSelect").value}\``,
    `- **Request IDs:** \`${(lastNarration.request_ids || []).join(", ") || "n/a"}\``,
    `- **Audio QA:** ${clip ? `duration=${clip.duration_sec}s, peak=${clip.peak}, rms=${clip.rms_db} dB, clipped=${clip.clipped_samples}` : "n/a"}`,
    `- **Telemetry:** ${tel ? `chars=${tel.total_chars}, chunks=${tel.total_chunks}, retries=${tel.total_retries}, headroom_applied=${tel.headroom_applied}` : "n/a"}`,
    `- **API Warnings:** ${JSON.stringify(lastNarration.warnings || [])}`,
    `- **bulbul-safe Repairs:** ${JSON.stringify(lastNarration.repairs || [])}`,
    `- **Observed Issue:** [describe what you heard]`,
  ].join("\n");
  await navigator.clipboard.writeText(md);
  el("narrateStatus").textContent = "Copied bug report Markdown to clipboard!";
}

async function narrateChapter() {
  const text = el("chapterInput").value.trim();
  if (!text) return;
  saveState();

  const btn = el("narrateBtn");
  const status = el("narrateStatus");
  btn.disabled = true;
  startLoading(currentStyleLabel());
  status.textContent = bulbulSafeEnabled
    ? "Sanitizing, chunking & narrating via bulbul-safe (Rust)..."
    : "Sending RAW unprotected request directly to bulbul:v4-pro...";
  announce(
    bulbulSafeEnabled
      ? "Converting chapter to accessible audio with bulbul-safe enabled."
      : "Sending raw unprotected request to bulbul v4 pro."
  );

  try {
    const res = await fetch("/api/narrate", {
      method: "POST",
      headers: getHeaders(),
      body: JSON.stringify({
        text,
        source_lang: el("sourceLang").value,
        target_lang: el("targetLang").value,
        speaker: el("voiceSelect").value || null,
        pace: Number(el("paceRange").value),
        loudness: Number(el("loudnessRange").value),
        translate: el("translateCheck").checked,
        normalize_textbook: el("stemCheck").checked,
        translation_style: el("styleSelect").value,
        bulbul_safe: bulbulSafeEnabled,
      }),
    });
    const data = await res.json();
    if (!data.ok) {
      status.textContent = `Error: ${data.error}`;
      announce(`Error: ${data.error}`);
      stopLoading();
      showReaderError(data.error);
      if (data.bulbul_safe === false) {
        updateNotesBadge("!");
        setActiveTab("notes");
        el("guardLogArea").innerHTML = `
          <div class="card">
            <div class="row-between">
              <h4>Raw bulbul:v4-pro Error (bulbul-safe OFF)</h4>
              <button id="rerunSafeBtn" class="btn btn-primary btn-compact" type="button">Re-run with bulbul-safe ON</button>
            </div>
            <p style="margin:8px 0 0;font-size:0.88em;color:var(--err);">${escapeHtml(data.error)}</p>
            <p class="muted" style="margin:6px 0 0;">This is the exact failure mode <code>bulbul-safe</code> guards against automatically.</p>
          </div>
        `;
        el("rerunSafeBtn").onclick = () => {
          bulbulSafeEnabled = true;
          updateSafeToggleUI();
          saveState();
          narrateChapter();
        };
      }
      btn.disabled = false;
      return;
    }

    stopLoading();
    lastNarration = data;
    const exportsBar = el("readExports");
    if (exportsBar) exportsBar.style.display = "flex";
    revokeUrl(currentMasterUrl);
    revokeChunkUrls();
    const dl = el("downloadMaster");
    currentMasterUrl = b64ToBlobUrl(data.audio_base64, data.mime_type);
    dl.href = currentMasterUrl;
    const masterUrl = currentMasterUrl;

    activeChunks = (data.chunks || []).map((c) => ({
      ...c,
      url: c.audio_base64 ? b64ToBlobUrl(c.audio_base64, "audio/wav") : null,
    }));
    activeChunkIndex = -1;
    lastPlayedTarget = "master";

    const clip = data.clipping;
    const tel = data.telemetry;
    const firstChunk = activeChunks[0] || { text: data.sanitized_text || "", chars: 0 };
    const styleLabel =
      el("styleSelect").value === "hinglish"
        ? "Everyday Hinglish"
        : el("styleSelect").value === "colloquial"
          ? "Casual Spoken"
          : "Formal";
    currentStyleText = styleLabel;
    const clipSummary = clip
      ? clip.raw_clipped_samples > 0
        ? `${clip.duration_sec}s · raw clipped ${clip.raw_clipped_samples} (scaled ${clip.peak})`
        : `${clip.duration_sec}s · clipped 0`
      : `${data.total_ms} ms`;
    const clipPillCls =
      data.bulbul_safe === false
        ? "err"
        : clip && clip.raw_clipped_samples > 0
          ? "warn"
          : "ok";
    el("playerArea").className = "audio-box";
    el("playerArea").innerHTML = `
      <div class="book-prose" aria-live="polite">
        <div class="row-between" style="margin-bottom:8px;">
          <span id="activePageFolio" class="book-prose-folio" style="margin:0;">PAGE 1 OF ${Math.max(1, activeChunks.length)} · ${styleLabel}</span>
          <span class="pill ${clipPillCls}">${clipSummary}</span>
        </div>
        <p id="activePageText" class="book-prose-text">${escapeHtml(firstChunk.text)}</p>
        <div class="page-progress" aria-hidden="true"><span id="pageProgressFill" style="width:${100 / Math.max(1, activeChunks.length)}%"></span></div>
      </div>
      <audio id="masterAudio" controls autoplay src="${masterUrl}"></audio>
      <div class="page-turn-bar">
        <button id="prevSecBtn" class="btn btn-secondary btn-compact" type="button">Prev Page (J)</button>
        <span class="muted">${(data.audio_bytes / 1024).toFixed(0)} KB · ${data.total_ms} ms</span>
        <button id="nextSecBtn" class="btn btn-secondary btn-compact" type="button">Next Page (L)</button>
        <audio id="chunkAudio" style="display:none;"></audio>
      </div>
      <details class="pages-drawer">
        <summary>All Pages (${activeChunks.length})</summary>
        <div class="chunk-list" id="chunkList" role="list" aria-label="Book pages"></div>
      </details>
    `;

    masterAudioEl = el("masterAudio");
    chunkAudioEl = el("chunkAudio");
    masterAudioEl.addEventListener("play", () => {
      lastPlayedTarget = "master";
      if (chunkAudioEl && !chunkAudioEl.paused) chunkAudioEl.pause();
    });
    chunkAudioEl.onended = () => {
      if (activeChunkIndex + 1 < activeChunks.length) playChunkAt(activeChunkIndex + 1);
    };
    el("prevSecBtn").onclick = () => playChunkAt(activeChunkIndex <= 0 ? 0 : activeChunkIndex - 1);
    el("nextSecBtn").onclick = () => playChunkAt(activeChunkIndex + 1);

    const list = el("chunkList");
    activeChunks.forEach((ch, idx) => {
      const b = document.createElement("button");
      b.type = "button";
      b.className = idx === 0 ? "chunk-btn active" : "chunk-btn";
      b.innerHTML = `<div class="chunk-meta">Page ${idx + 1} · ${ch.chars} chars · ${ch.latency_ms} ms</div><div>${escapeHtml(ch.text)}</div>`;
      b.onclick = () => playChunkAt(idx);
      list.appendChild(b);
    });
    activeChunkIndex = 0;

    const repairs = data.repairs || [];
    const warns = data.warnings || [];
    const isSafe = data.bulbul_safe !== false;
    el("guardLogArea").innerHTML = `
      <div class="card">
        <div class="row-between">
          <h4>${isSafe ? "bulbul-safe Protection Log" : "Raw Unprotected Run (bulbul-safe OFF)"}</h4>
          <div class="row" style="margin:0;gap:6px;">
            ${!isSafe ? `<button id="rerunSafeBtn" class="btn btn-primary btn-compact" type="button">Re-run with bulbul-safe ON</button>` : ""}
            <button id="copyBugBtn" class="btn btn-ghost" type="button" style="padding:4px 8px;font-size:0.8em;">Copy Bug Report</button>
          </div>
        </div>
        <div class="row" style="margin-top:8px;">
          <span class="pill ${isSafe ? "ok" : "err"}">${isSafe ? "bulbul-safe: ON" : "RAW UNPROTECTED"}</span>
          ${clip ? `<span class="pill ${clip.raw_clipped_samples === 0 ? "ok" : "warn"}">raw clipped ${clip.raw_clipped_samples ?? clip.clipped_samples} · out peak ${clip.peak}</span>` : ""}
          ${tel ? `<span class="pill">chars ${tel.total_chars}</span><span class="pill">avg ${tel.avg_chunk_ms}ms</span><span class="pill">retries ${tel.total_retries}</span><span class="pill ${tel.headroom_applied ? "ok" : ""}">ceiling ${tel.headroom_applied ? "ON" : isSafe ? "idle" : "OFF"}</span>` : ""}
          <span class="pill">repairs ${repairs.length}</span>
          <span class="pill ${warns.length ? "warn" : "ok"}">warnings ${warns.length}</span>
        </div>
        ${
          !isSafe
            ? `<p class="muted" style="margin:8px 0 0;">Sent raw unsanitized text in a single request with unclamped loudness and no headroom limiter.</p>`
            : repairs.length
              ? `<ul class="repair-list">${repairs.map((r) => `<li>${escapeHtml(r)}</li>`).join("")}</ul>`
              : `<p class="muted" style="margin:6px 0 0;">Input clean — zero repairs required. Bounded by max_in_flight=4 semaphore.</p>`
        }
        ${
          warns.length
            ? `<p class="muted" style="margin:6px 0 0;color:var(--warn);">API warnings: ${escapeHtml(warns.join(" | "))}</p>`
            : ""
        }
        <p class="muted" style="margin:6px 0 0;font-size:0.78em;">Request IDs: <code>${escapeHtml((data.request_ids || []).join(", "))}</code></p>
      </div>
    `;
    el("copyBugBtn").onclick = copyBugReport;
    updateNotesBadge(!isSafe ? "RAW" : repairs.length ? String(repairs.length) : "");
    setActiveTab("read");
    if (!isSafe && el("rerunSafeBtn")) {
      el("rerunSafeBtn").onclick = () => {
        bulbulSafeEnabled = true;
        updateSafeToggleUI();
        saveState();
        narrateChapter();
      };
    }

    status.textContent = `Ready in ${data.total_ms} ms`;
    announce(`Audio ready. ${data.chunks.length} sections generated.`);
  } catch (err) {
    stopLoading();
    showReaderError(`Network error: ${err.message}`);
    status.textContent = `Network error: ${err.message}`;
  } finally {
    stopLoading();
    btn.disabled = false;
  }
}

async function generateStudyAid() {
  const text = el("chapterInput").value.trim();
  if (!text) return;
  const btn = el("studyAidBtn");
  const status = el("narrateStatus");
  btn.disabled = true;
  setActiveTab("notes");
  el("studyAidOut").innerHTML = `<p class="muted" style="margin:8px 0 0;">Generating summary and flashcards via sarvam-105b...</p>`;
  status.textContent = "Generating summary...";

  try {
    const res = await fetch("/api/study-aid", {
      method: "POST",
      headers: getHeaders(),
      body: JSON.stringify({
        text,
        language_code: el("targetLang").value,
        translation_style: el("styleSelect").value,
      }),
    });
    const data = await res.json();
    if (!data.ok) {
      status.textContent = `Study aid error: ${data.error}`;
      return;
    }
    lastStudyAid = data.aid || {};
    const bullets = Array.isArray(lastStudyAid.summary) ? lastStudyAid.summary : [];
    const cards = Array.isArray(lastStudyAid.flashcards) ? lastStudyAid.flashcards : [];
    el("studyAidOut").innerHTML = `
      <div class="card">
        <h4>Chapter Summary &amp; Active-Recall Flashcards</h4>
        <ul style="margin:6px 0;padding-left:18px;font-size:0.9em;">
          ${bullets.map((b) => `<li>${escapeHtml(b)}</li>`).join("")}
        </ul>
        ${cards
          .map(
            (c) => `<details class="flashcard"><summary>${escapeHtml(c.q)}</summary><p>${escapeHtml(c.a)}</p></details>`
          )
          .join("")}
      </div>
    `;
    status.textContent = "Summary & flashcards ready.";
    announce("Summary and flashcards ready.");
  } catch (err) {
    status.textContent = `Error: ${err.message}`;
  } finally {
    btn.disabled = false;
  }
}

async function submitDoubt({ question = null, audio_base64 = null, audio_mime = null }) {
  const chapter = el("chapterInput").value.trim();
  if (!chapter) return;
  const status = el("doubtStatus");
  status.textContent = audio_base64
    ? "Transcribing via saaras:v3 & answering via sarvam-105b + bulbul:v4-pro..."
    : "Answering via sarvam-105b & speaking via bulbul:v4-pro...";

  try {
    const res = await fetch("/api/doubt", {
      method: "POST",
      headers: getHeaders(),
      body: JSON.stringify({
        chapter,
        question,
        audio_base64,
        audio_mime,
        language_code: el("targetLang").value,
        speaker: el("voiceSelect").value || null,
        translation_style: el("styleSelect").value,
      }),
    });
    const data = await res.json();
    if (!data.ok) {
      status.textContent = `Error: ${data.error}`;
      return;
    }
    revokeUrl(currentDoubtUrl);
    currentDoubtUrl = b64ToBlobUrl(data.audio_base64, data.mime_type);
    el("doubtOut").innerHTML = `
      <div class="card">
        <div class="muted"><strong>You asked:</strong> ${escapeHtml(data.question)}</div>
        <p style="margin:6px 0;">${escapeHtml(data.answer)}</p>
        <audio controls autoplay src="${currentDoubtUrl}"></audio>
      </div>
    `;
    status.textContent = "Spoken explanation ready.";
    announce(`Answer: ${data.answer}`);
  } catch (err) {
    status.textContent = `Error: ${err.message}`;
  }
}

async function toggleMic() {
  const btn = el("micBtn");
  if (mediaRecorder && mediaRecorder.state === "recording") {
    mediaRecorder.stop();
    btn.classList.remove("recording");
    btn.setAttribute("aria-pressed", "false");
    btn.textContent = "Speak Doubt (M)";
    return;
  }
  try {
    const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
    micChunks = [];
    const candidates = ["audio/webm;codecs=opus", "audio/webm", "audio/mp4"];
    const pickedMime = candidates.find((m) => MediaRecorder.isTypeSupported && MediaRecorder.isTypeSupported(m));
    mediaRecorder = pickedMime
      ? new MediaRecorder(stream, { mimeType: pickedMime })
      : new MediaRecorder(stream);
    const actualMime = mediaRecorder.mimeType || pickedMime || "audio/webm";
    mediaRecorder.ondataavailable = (e) => {
      if (e.data.size > 0) micChunks.push(e.data);
    };
    mediaRecorder.onstop = async () => {
      stream.getTracks().forEach((t) => t.stop());
      const blob = new Blob(micChunks, { type: actualMime });
      const reader = new FileReader();
      reader.onloadend = () => {
        const b64 = String(reader.result || "").split(",")[1];
        submitDoubt({ audio_base64: b64, audio_mime: actualMime });
      };
      reader.readAsDataURL(blob);
    };
    mediaRecorder.start();
    btn.classList.add("recording");
    btn.setAttribute("aria-pressed", "true");
    btn.textContent = "Stop & Ask";
    el("doubtStatus").textContent = "Listening... speak your question then click Stop.";
    announce("Recording your voice doubt.");
  } catch (err) {
    el("doubtStatus").textContent = `Mic unavailable: ${err.message} (you can type instead)`;
  }
}

async function init() {
  const saved = loadSavedState();

  const chips = el("sampleChips");
  SAMPLES.forEach((s, idx) => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "chip";
    b.textContent = s.label;
    b.onclick = () => {
      el("chapterInput").value = s.text;
      el("sourceLang").value = s.lang;
      if (el("voiceSearch")) el("voiceSearch").value = "";
      if (s.lang === "hi-IN") {
        el("targetLang").value = "hi-IN";
        loadVoices("hi-IN");
      }
      saveState();
      announce(`Loaded sample: ${s.label}`);
    };
    chips.appendChild(b);
    if (idx === 0 && !saved.chapter) el("chapterInput").value = s.text;
  });

  if (saved.chapter) el("chapterInput").value = saved.chapter;
  el("chapterInput").oninput = saveState;

  el("fileUpload").onchange = async (e) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const lower = (file.name || "").toLowerCase();
    const isDoc =
      file.type === "application/pdf" ||
      file.type.startsWith("image/") ||
      /\.(pdf|png|jpg|jpeg|webp)$/.test(lower);
    if (isDoc) {
      el("narrateStatus").textContent = "Extracting textbook text via Sarvam Document AI...";
      announce("Extracting text from document using Sarvam Document AI.");
      try {
        const dataUrl = await new Promise((resolve, reject) => {
          const reader = new FileReader();
          reader.onload = () => resolve(String(reader.result || ""));
          reader.onerror = () => reject(new Error("Could not read uploaded file"));
          reader.readAsDataURL(file);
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
          headers: getHeaders(),
          body: JSON.stringify({
            file_base64: b64,
            filename: file.name,
            mime_type: mime,
            language: el("sourceLang").value,
          }),
        });
        const parsed = await res.json();
        if (!parsed.ok) {
          el("narrateStatus").textContent = `Document AI error: ${parsed.error}`;
          announce(`Document extraction failed: ${parsed.error}`);
          return;
        }
        el("chapterInput").value = parsed.text || "";
        saveState();
        const msg = `Extracted ${parsed.blocks_count} blocks from ${parsed.pages_processed} page(s) via Document AI (job ${parsed.job_id})`;
        el("narrateStatus").textContent = msg;
        announce(msg);
      } catch (err) {
        el("narrateStatus").textContent = `Document upload error: ${err.message}`;
      }
      e.target.value = "";
      return;
    }
    el("chapterInput").value = await file.text();
    saveState();
    announce(`Loaded file ${file.name}`);
    e.target.value = "";
  };

  const setScale = (s) => {
    scale = Math.max(0.85, Math.min(1.45, s));
    document.documentElement.style.setProperty("--scale", String(scale));
    saveState();
  };
  if (typeof saved.scale === "number") setScale(saved.scale);
  if (typeof saved.bulbulSafe === "boolean") bulbulSafeEnabled = saved.bulbulSafe;
  updateSafeToggleUI();
  if (saved.translationStyle) el("styleSelect").value = saved.translationStyle;
  if (saved.paperPages) {
    document.body.classList.add("paper-pages");
    el("paperModeBtn").setAttribute("aria-pressed", "true");
  }
  if (saved.highContrast) {
    document.body.classList.add("high-contrast");
    el("contrastBtn").setAttribute("aria-pressed", "true");
  }

  el("fontDownBtn").onclick = () => setScale(scale - 0.1);
  el("fontUpBtn").onclick = () => setScale(scale + 0.1);
  el("safeToggleBtn").onclick = () => {
    bulbulSafeEnabled = !bulbulSafeEnabled;
    updateSafeToggleUI();
    saveState();
    announce(
      bulbulSafeEnabled
        ? "bulbul-safe protections enabled"
        : "bulbul-safe disabled: raw unprotected bulbul v4 pro mode"
    );
  };
  el("paperModeBtn").onclick = () => {
    const on = document.body.classList.toggle("paper-pages");
    el("paperModeBtn").setAttribute("aria-pressed", String(on));
    saveState();
    announce(on ? "Warm paper book pages enabled" : "Sarvam light book pages enabled");
  };
  el("contrastBtn").onclick = () => {
    const on = document.body.classList.toggle("high-contrast");
    el("contrastBtn").setAttribute("aria-pressed", String(on));
    saveState();
    announce(on ? "High contrast enabled" : "High contrast disabled");
  };

  el("paceRange").oninput = () => (el("paceVal").textContent = `${Number(el("paceRange").value).toFixed(2)}×`);
  el("loudnessRange").oninput = () => (el("loudnessVal").textContent = el("loudnessRange").value);

  el("previewVoiceBtn").onclick = previewVoice;
  el("exportPackBtn").onclick = exportOfflineStudyPack;
  el("narrateBtn").onclick = narrateChapter;
  el("studyAidBtn").onclick = generateStudyAid;
  el("micBtn").onclick = toggleMic;

  const tabOrder = ["read", "doubt", "notes"];
  tabOrder.forEach((name, idx) => {
    const id = name === "read" ? "tabRead" : name === "doubt" ? "tabDoubt" : "tabNotes";
    const tabBtn = el(id);
    if (!tabBtn) return;
    tabBtn.onclick = () => setActiveTab(name);
    tabBtn.onkeydown = (e) => {
      if (e.key === "ArrowRight") {
        e.preventDefault();
        const next = tabOrder[(idx + 1) % tabOrder.length];
        setActiveTab(next);
        el(next === "read" ? "tabRead" : next === "doubt" ? "tabDoubt" : "tabNotes").focus();
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        const prev = tabOrder[(idx - 1 + tabOrder.length) % tabOrder.length];
        setActiveTab(prev);
        el(prev === "read" ? "tabRead" : prev === "doubt" ? "tabDoubt" : "tabNotes").focus();
      }
    };
  });

  const topbar = el("siteTopbar");
  if (topbar) {
    const onScroll = () => topbar.classList.toggle("is-scrolled", window.scrollY > 12);
    onScroll();
    window.addEventListener("scroll", onScroll, { passive: true });
  }

  const displayMenu = el("displayMenu");
  if (displayMenu) {
    document.addEventListener("click", (e) => {
      if (displayMenu.open && !displayMenu.contains(e.target)) displayMenu.open = false;
    });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && displayMenu.open) displayMenu.open = false;
    });
  }
  el("askDoubtBtn").onclick = () => {
    const q = el("doubtInput").value.trim();
    if (q) submitDoubt({ question: q });
  };
  el("doubtInput").onkeydown = (e) => {
    if (e.key === "Enter") el("askDoubtBtn").click();
  };

  document.addEventListener("keydown", (e) => {
    const tag = document.activeElement?.tagName;
    if (tag === "TEXTAREA" || tag === "INPUT" || tag === "SELECT") return;
    if (e.code === "Space") {
      e.preventDefault();
      const activeEl =
        lastPlayedTarget === "chunk" && chunkAudioEl && chunkAudioEl.src
          ? chunkAudioEl
          : masterAudioEl;
      if (activeEl) activeEl.paused ? activeEl.play() : activeEl.pause();
    } else if (e.key.toLowerCase() === "j") {
      playChunkAt(activeChunkIndex <= 0 ? 0 : activeChunkIndex - 1);
    } else if (e.key.toLowerCase() === "l") {
      playChunkAt(activeChunkIndex + 1);
    } else if (e.key.toLowerCase() === "m") {
      setActiveTab("doubt");
      toggleMic();
    } else if (e.key.toLowerCase() === "h") {
      el("contrastBtn").click();
    }
  });

  const modal = el("keyModal");
  if (!("closedBy" in HTMLDialogElement.prototype)) {
    const isOutside = (e) => {
      const r = modal.getBoundingClientRect();
      return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
    };
    let pressedOutside = false;
    modal.addEventListener("pointerdown", (e) => {
      pressedOutside = isOutside(e);
    });
    modal.addEventListener("pointerup", (e) => {
      if (pressedOutside && isOutside(e)) modal.close();
    });
  }
  el("openKeyModal").onclick = () => {
    el("apiKeyInput").value = sessionStorage.getItem(STORAGE_KEY) || "";
    modal.showModal();
  };
  el("cancelKeyBtn").onclick = () => modal.close();
  el("saveKeyBtn").onclick = () => {
    const v = el("apiKeyInput").value.trim();
    if (v) sessionStorage.setItem(STORAGE_KEY, v);
    else sessionStorage.removeItem(STORAGE_KEY);
    modal.close();
    updateKeyUI();
  };
  el("clearKeyBtn").onclick = () => {
    sessionStorage.removeItem(STORAGE_KEY);
    modal.close();
    updateKeyUI();
  };

  const health = await fetch("/api/health").then((r) => r.json());
  envHasKey = Boolean(health.has_env_key);
  languages = health.languages || [];
  updateKeyUI();

  const initSrc = saved.sourceLang || "en-IN";
  const initTgt = saved.targetLang || "hi-IN";
  ["sourceLang", "targetLang"].forEach((id) => {
    const sel = el(id);
    languages.forEach((l) => {
      const opt = document.createElement("option");
      opt.value = l.code;
      const base = l.code === "en-IN" ? "English" : `${l.name} · ${l.native}`;
      opt.textContent = `${base}${l.native_pro_voices ? "" : " (shared voice)"}`;
      if (id === "sourceLang" && l.code === initSrc) opt.selected = true;
      if (id === "targetLang" && l.code === initTgt) opt.selected = true;
      sel.appendChild(opt);
    });
  });

  el("sourceLang").onchange = saveState;
  el("targetLang").onchange = () => {
    saveState();
    loadVoices(el("targetLang").value, el("voiceSearch").value);
  };
  el("styleSelect").onchange = () => {
    saveState();
    loadVoices(el("targetLang").value, el("voiceSearch").value);
  };
  el("voiceSearch").oninput = () => loadVoices(el("targetLang").value, el("voiceSearch").value);

  await loadVoices(initTgt);
}

init();
