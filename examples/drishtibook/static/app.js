const STORAGE_KEY = "drishtibook_sarvam_key";
const STATE_KEY = "drishtibook_reader_state_v3";
const MAX_CHAPTER_CHARS = 12000;
const MAX_UPLOAD_BYTES = 10 * 1024 * 1024;

const SAMPLES = [
  {
    label: "JEE Physics",
    lang: "en-IN",
    targetLang: "hi-IN",
    style: "hinglish",
    text: "## Work, Energy & Power — Quick Revision\n\nWhen a constant force F moves a body through displacement d, work done is W = F × d. Kinetic energy depends on mass m and velocity v: KE = 1/2 mv^2, so doubling speed makes kinetic energy ≥ 4× higher.\n\n**Exam Tip:** Near Earth's surface (g = 9.8 m/s^2), a ball dropped from height h hits the ground at v = √(2gh). Notice also that heating 1 kg of water from 25°C to 100°C absorbs 313.95 kJ of thermal energy.",
  },
  {
    label: "Startup Pitch (Hinglish)",
    lang: "hi-IN",
    targetLang: "hi-IN",
    style: "hinglish",
    text: "आज हम एक simple problem solve कर रहे हैं: India के tier-2 towns में छोटे दुकानदार और किसान रोज़ सुबह mandi rates और UPI billing check करने के लिए 4 अलग apps खोलते हैं।\n\nहमारा voice-first assistant सिर्फ़ एक WhatsApp voice note सुनकर आज का भाव बताता है, Hindi या regional language में bill बनाता है, और हर evening daily profit summary पढ़कर सुनाता है।",
  },
  {
    label: "Monsoon Story (Hindi)",
    lang: "hi-IN",
    targetLang: "hi-IN",
    style: "colloquial",
    text: "जुलाई की उस रात कोंकण रेलवे की खिड़की पर बारिश की बूँदें किसी तबले की ताल की तरह बज रही थीं। डिब्बे की मद्धम पीली रोशनी में दादाजी ने अपना पुराना पीतल का रेडियो खोला और धीरे से वॉल्यूम घुमाया।\n\nबाहर काली पहाड़ियों के बीच जब बिजली चमकी, तो गीली मिट्टी की सोंधी खुशबू पूरे डिब्बे में फैल गई। उसी पल उन्होंने कहा—असली कहानियाँ किताबों के पन्नों से नहीं, सफ़र की खामोशी से जन्म लेती हैं।",
  },
  {
    label: "Assamese Folktale",
    lang: "as-IN",
    targetLang: "as-IN",
    style: "formal",
    text: "সন্ধিয়া ব্ৰহ্মপুত্ৰৰ পাৰত যেতিয়া ৰঙা বেলিটো লাহে লাহে ডুবিবলৈ ধৰে, তেতিয়া দূৰৰ নাৱৰীয়াৰ বিহুগীত বতাহত ভাঁহি আহে। গাঁৱৰ বুঢ়া আঁহত গছজোপাৰ তলত ল'ৰা-ছোৱালীবোৰে আইতাৰ মুখৰ পৰা সাধু শুনিবলৈ গোট খায়।\n\nনদীৰ শান্ত ঢৌ আৰু জোনাকী পৰুৱাৰ পোহৰত প্ৰতিটো কাহিনীয়ে নতুন জীৱন পায়। এনেকৈয়ে আমাৰ ভাষা আৰু লোককথা প্ৰজন্মৰ পাছত প্ৰজন্ম জীয়াই থাকে।",
  },
  {
    label: "Messy HTML & Tags (A/B)",
    lang: "en-IN",
    targetLang: "en-IN",
    style: "formal",
    text: "<h2>Quarterly Reliability Note &amp; Audio QA</h2>\n\n<b>Status:</b> Live pipelines hit HTTP 429 when firing > 4 parallel calls. [YAWN] (whispering) Always strip tags like <break time=\"1s\"/> and unknown cues like [CHUCKLE] before synthesis, and decode entities like 100&deg;C cleanly.\n\n```\nsemaphore.acquire(4)\n```\n\nSee docs at https://bulbul-safe.code-host.online/docs for automated clipping checks and tag sanitization.",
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

function updateCharCount() {
  const text = el("chapterInput")?.value || "";
  const count = Array.from(text).length;
  const counter = el("charCount");
  if (counter) {
    counter.textContent = `${count.toLocaleString()} / ${MAX_CHAPTER_CHARS.toLocaleString()} chars`;
    counter.classList.toggle("is-over", count > MAX_CHAPTER_CHARS);
  }
  const ctx = el("doubtContextInfo");
  if (ctx) {
    const langSel = el("targetLang");
    const langLabel = langSel?.selectedOptions?.[0]?.textContent || langSel?.value || "";
    ctx.textContent = langLabel
      ? `Active chapter: ${count.toLocaleString()} chars · ${langLabel}`
      : `Active chapter: ${count.toLocaleString()} chars`;
  }
}

function setActiveSampleChip(label) {
  document.querySelectorAll("#sampleChips .chip").forEach((btn) => {
    btn.setAttribute("aria-pressed", String(btn.textContent === label));
  });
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
  const activeTab = el(map[name]?.[0]);
  if (activeTab && typeof activeTab.scrollIntoView === "function") {
    activeTab.scrollIntoView({ block: "nearest", inline: "nearest" });
  }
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
  const hint = el("safeHint");
  const banner = el("rawModeBanner");
  const note = el("loudnessNote");
  const narrateBtn = el("narrateBtn");
  if (!btn) return;
  if (bulbulSafeEnabled) {
    btn.textContent = "bulbul-safe: ON";
    btn.classList.add("is-on");
    btn.classList.remove("is-off");
    btn.setAttribute("aria-pressed", "true");
    if (hint) hint.textContent = "Cleans HTML/tags, chunks <500 chars & checks clipping";
    if (banner) banner.style.display = "none";
    if (note) note.textContent = "(clamped <= 1.5)";
    if (narrateBtn) narrateBtn.textContent = "Listen to Chapter \u2192";
  } else {
    btn.textContent = "bulbul-safe: OFF (Raw)";
    btn.classList.remove("is-on");
    btn.classList.add("is-off");
    btn.setAttribute("aria-pressed", "false");
    if (hint) hint.textContent = "Raw API bypass — compare unprotected errors & clipping live";
    if (banner) banner.style.display = "block";
    if (note) note.textContent = "(RAW unclamped)";
    if (narrateBtn) narrateBtn.textContent = "Send Raw to bulbul:v4-pro \u2192";
  }
}

function announce(msg) {
  el("ariaLive").textContent = msg;
}

async function parseJsonSafe(res) {
  const ct = res.headers.get("content-type") || "";
  if (ct.includes("application/json")) {
    return await res.json();
  }
  const text = await res.text();
  return { ok: false, error: text.trim() || `HTTP ${res.status}` };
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
  try {
    const res = await fetch(`/api/voices?${params.toString()}`);
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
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
  } catch (err) {
    el("narrateStatus").textContent = `Could not load voices (${err.message}).`;
  }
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
    const data = await parseJsonSafe(res);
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
          <h2>Summary &amp; Study Flashcards</h2>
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
    `- **Audio QA:** ${
      clip
        ? `duration=${clip.duration_sec}s, raw_peak=${clip.raw_peak ?? clip.peak}, raw_clipped=${clip.raw_clipped_samples ?? clip.clipped_samples}, out_peak=${clip.peak}, out_clipped=${clip.clipped_samples}, rms=${clip.rms_db} dB`
        : "n/a"
    }`,
    `- **Telemetry:** ${tel ? `chars=${tel.total_chars}, chunks=${tel.total_chunks}, retries=${tel.total_retries}, headroom_applied=${tel.headroom_applied}` : "n/a"}`,
    `- **API Warnings:** ${JSON.stringify(lastNarration.warnings || [])}`,
    `- **bulbul-safe Repairs:** ${JSON.stringify(lastNarration.repairs || [])}`,
    `- **Observed Issue:** [describe what you heard]`,
  ].join("\n");
  try {
    await navigator.clipboard.writeText(md);
    el("narrateStatus").textContent = "Copied bug report Markdown to clipboard.";
  } catch (err) {
    el("narrateStatus").textContent = `Could not copy to clipboard: ${err.message}`;
  }
}

async function handleUploadedFile(file) {
  if (!file) return;
  if (file.size > MAX_UPLOAD_BYTES) {
    const msg = `File exceeds 10 MB limit (${(file.size / (1024 * 1024)).toFixed(1)} MB).`;
    el("narrateStatus").textContent = msg;
    announce(msg);
    return;
  }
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
      const parsed = await parseJsonSafe(res);
      if (!parsed.ok) {
        el("narrateStatus").textContent = `Document AI error: ${parsed.error}`;
        announce(`Document extraction failed: ${parsed.error}`);
        return;
      }
      el("chapterInput").value = parsed.text || "";
      setActiveSampleChip("");
      updateCharCount();
      saveState();
      const msg = `Extracted ${parsed.blocks_count} blocks from ${parsed.pages_processed} page(s) via Document AI (job ${parsed.job_id})`;
      el("narrateStatus").textContent = msg;
      announce(msg);
    } catch (err) {
      el("narrateStatus").textContent = `Document upload error: ${err.message}`;
    }
    return;
  }
  el("chapterInput").value = await file.text();
  setActiveSampleChip("");
  updateCharCount();
  saveState();
  el("narrateStatus").textContent = `Loaded ${file.name}`;
  announce(`Loaded file ${file.name}`);
}

async function narrateChapter() {
  const text = el("chapterInput").value.trim();
  if (!text) {
    el("narrateStatus").textContent = "Paste chapter text or pick a sample first.";
    el("chapterInput").focus();
    return;
  }
  saveState();

  const btn = el("narrateBtn");
  const status = el("narrateStatus");
  btn.disabled = true;
  startLoading(currentStyleLabel());
  status.textContent = bulbulSafeEnabled
    ? "Sanitizing, chunking & narrating via bulbul-safe..."
    : "Sending raw unprotected request to bulbul:v4-pro...";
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
    const data = await parseJsonSafe(res);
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
            <p class="muted" style="margin:6px 0 0;">Raw mode sent unsanitized text directly to <code>POST /text-to-speech</code> without chunking, concurrency limits, or loudness clamping.</p>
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
    const styleLabel = currentStyleLabel();
    currentStyleText = styleLabel;
    const rawClippedCount = clip ? (clip.raw_clipped_samples ?? clip.clipped_samples ?? 0) : 0;
    const clipSummary = clip
      ? rawClippedCount > 0
        ? `${clip.duration_sec}s · raw clipped ${rawClippedCount} (scaled ${clip.peak})`
        : `${clip.duration_sec}s · clipped 0`
      : `${data.total_ms} ms`;
    const clipPillCls =
      data.bulbul_safe === false
        ? "err"
        : rawClippedCount > 0
          ? "warn"
          : "ok";
    el("playerArea").className = "audio-box";
    el("playerArea").innerHTML = `
      <div class="book-prose" aria-live="polite">
        <div class="row-between" style="margin-bottom:10px;">
          <span id="activePageFolio" class="book-prose-folio">PAGE 1 OF ${Math.max(1, activeChunks.length)} · ${styleLabel}</span>
          <span class="pill ${clipPillCls}">${escapeHtml(clipSummary)}</span>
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
      <div class="row-between">
        <h2>bulbul-safe Report</h2>
        <div class="row" style="margin:0;gap:6px;">
          ${!isSafe ? `<button id="rerunSafeBtn" class="btn btn-primary btn-compact" type="button">Re-run Safe</button>` : ""}
          <button id="copyBugBtn" class="btn btn-secondary btn-compact" type="button">Copy Report</button>
        </div>
      </div>
      <div class="card">
        <h4>${isSafe ? "Protected Run Summary" : "Raw Unprotected Run (bulbul-safe OFF)"}</h4>
        <div class="row" style="margin-top:8px;">
          <span class="pill ${isSafe ? "ok" : "err"}">${isSafe ? "bulbul-safe: ON" : "RAW UNPROTECTED"}</span>
          ${clip ? `<span class="pill ${rawClippedCount === 0 ? "ok" : "warn"}">raw clipped ${rawClippedCount} · out peak ${clip.peak}</span>` : ""}
          ${tel ? `<span class="pill">chars ${tel.total_chars}</span><span class="pill">avg ${tel.avg_chunk_ms}ms</span><span class="pill">retries ${tel.total_retries}</span><span class="pill ${tel.headroom_applied ? "ok" : ""}">ceiling ${tel.headroom_applied ? "ON" : isSafe ? "idle" : "OFF"}</span>` : ""}
          <span class="pill">repairs ${repairs.length}</span>
          <span class="pill ${warns.length ? "warn" : "ok"}">warnings ${warns.length}</span>
        </div>
        ${
          !isSafe
            ? `<p class="muted" style="margin:8px 0 0;">Sent raw unsanitized text in a single request with unclamped loudness and no headroom limiter.</p>`
            : repairs.length
              ? `<ul class="repair-list">${repairs.map((r) => `<li>${escapeHtml(r)}</li>`).join("")}</ul>`
              : `<p class="muted" style="margin:8px 0 0;">Input clean — zero repairs required. Bounded by max_in_flight=4 semaphore.</p>`
        }
        ${
          warns.length
            ? `<p class="muted" style="margin:8px 0 0;color:var(--warn);">API warnings: ${escapeHtml(warns.join(" | "))}</p>`
            : ""
        }
        <p class="muted" style="margin:8px 0 0;font-size:0.78em;word-break:break-all;">Request IDs: <code>${escapeHtml((data.request_ids || []).join(", "))}</code></p>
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
  if (!text) {
    el("narrateStatus").textContent = "Add chapter text before generating notes.";
    return;
  }
  const btn = el("studyAidBtn");
  const status = el("narrateStatus");
  btn.disabled = true;
  setActiveTab("notes");
  el("studyAidOut").innerHTML = `<p class="muted" style="margin:10px 0 0;">Generating summary and flashcards via sarvam-105b...</p>`;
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
    const data = await parseJsonSafe(res);
    if (!data.ok) {
      el("studyAidOut").innerHTML = `<p class="muted" style="margin:10px 0 0;color:var(--err);">Error: ${escapeHtml(data.error)}</p>`;
      status.textContent = `Study aid error: ${data.error}`;
      return;
    }
    lastStudyAid = data.aid || {};
    const bullets = Array.isArray(lastStudyAid.summary) ? lastStudyAid.summary : [];
    const cards = Array.isArray(lastStudyAid.flashcards) ? lastStudyAid.flashcards : [];
    el("studyAidOut").innerHTML = `
      <div class="card">
        <h4>Chapter Summary &amp; Flashcards</h4>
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
    el("studyAidOut").innerHTML = `<p class="muted" style="margin:10px 0 0;color:var(--err);">Network error: ${escapeHtml(err.message)}</p>`;
    status.textContent = `Error: ${err.message}`;
  } finally {
    btn.disabled = false;
  }
}

async function submitDoubt({ question = null, audio_base64 = null, audio_mime = null }) {
  const chapter = el("chapterInput").value.trim();
  if (!chapter) {
    el("doubtStatus").textContent = "Add a chapter in Listen & Read first.";
    return;
  }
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
    const data = await parseJsonSafe(res);
    if (!data.ok) {
      status.textContent = `Error: ${data.error}`;
      return;
    }
    revokeUrl(currentDoubtUrl);
    currentDoubtUrl = b64ToBlobUrl(data.audio_base64, data.mime_type);
    el("doubtOut").innerHTML = `
      <div class="card">
        <div class="muted"><strong>You asked:</strong> ${escapeHtml(data.question)}</div>
        <p style="margin:8px 0;">${escapeHtml(data.answer)}</p>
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

async function applySample(sample) {
  el("chapterInput").value = sample.text;
  el("sourceLang").value = sample.lang;
  if (sample.style) el("styleSelect").value = sample.style;
  if (el("voiceSearch")) el("voiceSearch").value = "";
  setActiveSampleChip(sample.label);
  if (sample.targetLang) {
    el("targetLang").value = sample.targetLang;
    await loadVoices(sample.targetLang);
  }
  updateCharCount();
  saveState();
  announce(`Loaded sample: ${sample.label}`);
}

async function init() {
  const saved = loadSavedState();

  const chips = el("sampleChips");
  SAMPLES.forEach((s, idx) => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "chip";
    b.textContent = s.label;
    b.setAttribute("aria-pressed", "false");
    b.onclick = () => applySample(s);
    chips.appendChild(b);
    if (idx === 0 && !saved.chapter) {
      el("chapterInput").value = s.text;
      b.setAttribute("aria-pressed", "true");
    }
  });

  if (saved.chapter) el("chapterInput").value = saved.chapter;
  el("chapterInput").oninput = () => {
    setActiveSampleChip("");
    updateCharCount();
    saveState();
  };

  const quickTryBtn = el("quickTryBtn");
  if (quickTryBtn) {
    quickTryBtn.onclick = async () => {
      await applySample(SAMPLES[0]);
      narrateChapter();
    };
  }

  el("fileUpload").onchange = async (e) => {
    const file = e.target.files?.[0];
    await handleUploadedFile(file);
    e.target.value = "";
  };

  const dropzone = el("chapterDropzone");
  if (dropzone) {
    ["dragenter", "dragover"].forEach((evt) => {
      dropzone.addEventListener(evt, (e) => {
        e.preventDefault();
        dropzone.classList.add("is-dragover");
      });
    });
    ["dragleave", "drop"].forEach((evt) => {
      dropzone.addEventListener(evt, (e) => {
        e.preventDefault();
        dropzone.classList.remove("is-dragover");
      });
    });
    dropzone.addEventListener("drop", async (e) => {
      const file = e.dataTransfer?.files?.[0];
      if (file) await handleUploadedFile(file);
    });
  }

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
    announce(on ? "Warm paper pages enabled" : "Sarvam light pages enabled");
  };
  el("contrastBtn").onclick = () => {
    const on = document.body.classList.toggle("high-contrast");
    el("contrastBtn").setAttribute("aria-pressed", String(on));
    saveState();
    announce(on ? "High contrast enabled" : "High contrast disabled");
  };

  el("paceRange").oninput = () => (el("paceVal").textContent = `${Number(el("paceRange").value).toFixed(2)}x`);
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

  // WCAG-safe global shortcuts: never hijack keys on interactive controls or inside open dialogs
  document.addEventListener("keydown", (e) => {
    if (document.querySelector("dialog[open]")) return;
    const tag = document.activeElement?.tagName;
    if (
      tag === "TEXTAREA" ||
      tag === "INPUT" ||
      tag === "SELECT" ||
      tag === "BUTTON" ||
      tag === "SUMMARY" ||
      tag === "A" ||
      tag === "AUDIO"
    ) {
      return;
    }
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

  try {
    const health = await fetch("/api/health").then((r) => {
      if (!r.ok) throw new Error(`HTTP ${r.status}`);
      return r.json();
    });
    envHasKey = Boolean(health.has_env_key);
    languages = health.languages || [];
  } catch (err) {
    el("narrateStatus").textContent = `Could not reach server (${err.message}).`;
    el("keyStatus").textContent = "Offline";
    el("keyStatus").className = "key-dot missing";
    updateCharCount();
    return;
  }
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
    updateCharCount();
    saveState();
    loadVoices(el("targetLang").value, el("voiceSearch").value);
  };
  el("styleSelect").onchange = () => {
    saveState();
    loadVoices(el("targetLang").value, el("voiceSearch").value);
  };
  el("voiceSearch").oninput = () => loadVoices(el("targetLang").value, el("voiceSearch").value);

  updateCharCount();
  await loadVoices(initTgt);
}

init();
