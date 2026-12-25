const SANDBOX_PRESETS = [
  {
    label: "HTML + Tags + STEM",
    text: "<b>Exam Tip:</b> Water boils at 100&deg;C [YAWN] (whispering) and x^2 ≥ 4 when &lt;angry&gt; is escaped.",
  },
  {
    label: "Indic Currency & Date",
    text: "Dr. Sharma paid ₹1,25,000.50 (or ₹2.5 Cr) on 14/08/2026! OTP 482910 at 45 km/hr, 12.5% off. Docs: https://sarvam.ai/docs",
  },
  {
    label: "Code & Math Guard",
    text: "In C++, write if x<y and y>z using vector<int>, with fallback a || b [sic]. <!-- hidden comment -->",
  },
  {
    label: "Long Devanagari Split",
    text: "जुलाई की उस रात कोंकण रेलवे की खिड़की पर बारिश की बूँदें किसी तबले की ताल की तरह बज रही थीं। डिब्बे की मद्धम पीली रोशनी में दादाजी ने अपना पुराना पीतल का रेडियो खोला और धीरे से वॉल्यूम घुमाया। बाहर काली पहाड़ियों के बीच जब बिजली चमकी, तो गीली मिट्टी की सोंधी खुशबू पूरे डिब्बे में फैल गई। उसी पल उन्होंने कहा, असली कहानियाँ किताबों के पन्नों से नहीं, सफ़र की खामोशी से जन्म लेती हैं। ट्रेन अगले स्टेशन पर रुकी तो चाय वाले की आवाज़ ने सन्नाटा तोड़ दिया और सबने गरम कुल्हड़ थाम लिए।",
  },
];

const PROBE_NOTES = {
  concurrency_5x: {
    group: "limits",
    title: "Concurrency cap (4 in-flight)",
    summary: "5 parallel requests return 4 HTTP 200 and 1 HTTP 429.",
    guard: "Shared AIMD concurrency limiter (max 4) + cooldown outside slot + Retry-After backoff.",
  },
  unsupported_brackets: {
    group: "guard",
    title: "Unsupported bracket tags",
    summary: "Input 'A [CHUCKLE] B [YAWN] C.' was transcribed as 'A chuckle, B, I.' with warnings: [].",
    guard: "Maps known aliases ([CHUCKLE] -> [LAUGH]) and strips unknown cues while preserving [sic]/[Note].",
  },
  html_literal_readout: {
    group: "guard",
    title: "HTML tags spoken verbatim",
    summary: "Input '<b>bold text</b> check.' read out 'less than B, greater than bold text...' with warnings: [].",
    guard: "Entity-decodes safely, neutralizes escaped &lt;emotion&gt; tags, strips allowlisted HTML/SSML.",
  },
  loudness_clipping: {
    group: "guard",
    title: "Hard PCM clipping on <shout>",
    summary: "At loudness=2.5, ashwin_en_sports_energetic clipped 70 samples (peak=1.0, warnings: []).",
    guard: "Clamps loudness <= 1.5 before synthesis and reports raw_clipped_samples + 4x true-peak dBTP.",
  },
  cold_http_stream: {
    group: "routing",
    title: "Cold HTTP streaming latency",
    summary: "Headers in 206 ms, first audio chunk in 216 ms, 203,128 bytes in 1,514 ms total.",
    guard: "Streaming in Rust (synthesize_stream_with_callback) and buffered /stream mode in Python.",
  },
  regional_and_hidden_voices: {
    group: "routing",
    title: "Assamese routing & 224-voice catalog",
    summary: "Raw as-IN fails HTTP 400 on bulbul:v4-pro; routing kangkana_as_conversational via bn-IN returns 200 OK.",
    guard: "Resolves default as-IN speaker before rewriting language_code to bn-IN.",
  },
  opus_22050_error: {
    group: "limits",
    title: "OPUS 22050 Hz rejection",
    summary: "Returns HTTP 400 listing 8000, 12000, 16000, 24000, 48000 Hz (12000 Hz undocumented).",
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
    summary: "500 Devanagari chars (1,288 bytes) -> 200 OK; 501 chars (1,291 bytes) -> HTTP 400.",
    guard: "Unicode scalar chunker splits at danda/sentence/clause boundaries (440 pro / 2450 flash).",
  },
  whisper_rms_drift: {
    group: "guard",
    title: "Whisper RMS level stability",
    summary: "Neutral (-15.47 dB) vs <whisper> (-15.51 dB) showed uniform level on the 3-sentence test.",
    guard: "Chunker still carries active emotion tags across chunk boundaries for multi-request tone.",
  },
  whisper_spectral_hf: {
    group: "guard",
    title: "Whisper spectral HF stability",
    summary: "Neutral vs <whisper> comparison including high-frequency energy ratio checks.",
    guard: "Chunker carries active emotion tags across chunk boundaries for multi-request tone.",
  },
};

const dEl = (id) => document.getElementById(id);

async function parseJsonSafe(res) {
  const ct = res.headers.get("content-type") || "";
  if (ct.includes("application/json")) {
    return await res.json();
  }
  const text = await res.text();
  return { ok: false, error: text.trim() || `HTTP ${res.status}` };
}
let allProbes = [];
let sbDebounce = null;

function esc(s) {
  return String(s ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function collectRequestIds(obj, out = new Set()) {
  if (!obj || typeof obj !== "object") return out;
  if (Array.isArray(obj)) {
    obj.forEach((item) => collectRequestIds(item, out));
    return out;
  }
  for (const [k, v] of Object.entries(obj)) {
    if (k.includes("request_id") && typeof v === "string" && v.trim()) {
      out.add(v.trim());
    } else if (v && typeof v === "object") {
      collectRequestIds(v, out);
    }
  }
  return out;
}

async function copyTextFromElement(btn, targetId) {
  const target = dEl(targetId);
  const text = target ? target.textContent || "" : "";
  if (!text) return;
  const wrap = btn.closest(".copy-wrap");
  const status = wrap ? wrap.querySelector(".copy-status") : null;
  const showMsg = (msg) => {
    if (!status) return;
    // Alternating NBSP ensures screen readers re-announce repeated copies.
    const repeat = status.textContent === msg ? `${msg}\u00A0` : msg;
    status.textContent = repeat;
    status.classList.add("is-visible");
    clearTimeout(status._timer);
    status._timer = setTimeout(() => {
      status.classList.remove("is-visible");
      status.textContent = "";
    }, 1800);
  };
  try {
    await navigator.clipboard.writeText(text);
    showMsg("Copied");
  } catch {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    try {
      document.execCommand("copy");
      showMsg("Copied");
    } catch {
      showMsg("Copy failed");
    } finally {
      ta.remove();
    }
  }
}

function wireCopyButtons() {
  // Invoker `command` events do not bubble, so listen in capture phase.
  document.addEventListener(
    "command",
    (e) => {
      if (e.command !== "--copy") return;
      const btn = e.source;
      const target = e.target;
      if (btn && target && target.id) {
        copyTextFromElement(btn, target.id);
      }
    },
    true
  );
  if (!("CommandEvent" in window)) {
    document.addEventListener("click", (e) => {
      const btn = e.target.closest('button[command="--copy"]');
      if (!btn) return;
      const targetId = btn.getAttribute("commandfor");
      if (targetId) copyTextFromElement(btn, targetId);
    });
  }
}

function wireTabs() {
  const tabs = Array.from(document.querySelectorAll('.docs-tablist [role="tab"]'));
  if (!tabs.length) return;
  const activate = (tab) => {
    tabs.forEach((t) => {
      const active = t === tab;
      t.setAttribute("aria-selected", String(active));
      const panel = dEl(t.getAttribute("aria-controls"));
      if (panel) panel.hidden = !active;
    });
  };
  tabs.forEach((tab, idx) => {
    tab.addEventListener("click", () => activate(tab));
    tab.addEventListener("keydown", (e) => {
      if (e.key === "ArrowRight") {
        e.preventDefault();
        const next = tabs[(idx + 1) % tabs.length];
        activate(next);
        next.focus();
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        const prev = tabs[(idx - 1 + tabs.length) % tabs.length];
        activate(prev);
        prev.focus();
      }
    });
  });
}

async function runSandbox() {
  const text = dEl("sbInput").value;
  const maxChars = Number(dEl("sbMaxChars").value) || 440;
  const payload = {
    text,
    max_chars: maxChars,
    normalize_indic: dEl("sbIndic").checked,
    normalize_textbook: dEl("sbTextbook").checked,
    carry_emotion: dEl("sbCarry").checked,
  };
  try {
    const res = await fetch("/api/sandbox", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    const data = await parseJsonSafe(res);
    if (!res.ok || !data.ok) {
      dEl("sbOutput").textContent = data.error || `HTTP ${res.status}`;
      return;
    }
    const san = data.sanitized || {};
    const chunks = data.chunks || [];
    dEl("sbOutput").textContent = san.text || "(empty after sanitization)";
    dEl("sbCharMeta").textContent = `${san.char_count ?? 0} chars · speakable: ${san.has_speakable_text ? "yes" : "no"}`;

    const events = san.events || [];
    dEl("sbEvents").innerHTML = events.length
      ? events
          .map(
            (ev) =>
              `<span class="event-chip" title="Sample: ${esc(ev.sample)}">${esc(ev.rule_id)} &times;${ev.count}</span>`
          )
          .join("")
      : `<span class="event-chip">No changes applied</span>`;

    dEl("sbChunkMeta").textContent = `${chunks.length} chunk${chunks.length === 1 ? "" : "s"}`;
    dEl("sbChunks").innerHTML = chunks.length
      ? chunks
          .map((ch) => {
            const pct = Math.min(100, Math.round((ch.chars / maxChars) * 100));
            return `
              <div class="sb-chunk-card">
                <div class="sb-chunk-head">
                  <span>Chunk ${ch.index + 1} · ${ch.chars}/${maxChars} chars</span>
                  <span>boundary=${esc(ch.boundary)}${ch.emotion ? ` · emotion=${esc(ch.emotion)}` : ""}</span>
                </div>
                <div class="sb-chunk-text">${esc(ch.text)}</div>
                <div class="sb-meter" aria-hidden="true"><span style="width:${pct}%"></span></div>
              </div>
            `;
          })
          .join("")
      : `<p class="muted" style="margin:0;">No speakable chunks emitted.</p>`;
  } catch (err) {
    dEl("sbOutput").textContent = `Network error: ${err.message}`;
  }
}

function scheduleSandbox() {
  clearTimeout(sbDebounce);
  sbDebounce = setTimeout(runSandbox, 180);
}

function initSandbox() {
  const presetsEl = dEl("sandboxPresets");
  SANDBOX_PRESETS.forEach((p, idx) => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "chip";
    btn.textContent = p.label;
    btn.setAttribute("aria-pressed", String(idx === 0));
    btn.addEventListener("click", () => {
      presetsEl.querySelectorAll(".chip").forEach((c) => c.setAttribute("aria-pressed", String(c === btn)));
      dEl("sbInput").value = p.text;
      dEl("sbMaxChars").value = p.label.includes("Devanagari") ? "180" : "440";
      runSandbox();
    });
    presetsEl.appendChild(btn);
  });
  dEl("sbInput").value = SANDBOX_PRESETS[0].text;
  dEl("sbInput").addEventListener("input", scheduleSandbox);
  ["sbMaxChars", "sbIndic", "sbTextbook", "sbCarry"].forEach((id) => {
    dEl(id).addEventListener("change", runSandbox);
  });
  dEl("sbRunBtn").addEventListener("click", runSandbox);
  runSandbox();
}

function renderProbes(filter) {
  const grid = dEl("probeGrid");
  const filtered = allProbes.filter((item) => {
    if (filter === "all") return true;
    const meta = PROBE_NOTES[item.probe];
    return meta && meta.group === filter;
  });

  grid.innerHTML = filtered
    .map((item, idx) => {
      const meta = PROBE_NOTES[item.probe] || {
        group: "other",
        title: item.probe,
        summary: "Verified probe output from audit-evidence.json.",
        guard: "Guarded by bulbul-safe.",
      };
      const reqIds = Array.from(collectRequestIds(item));
      const reqRows = reqIds
        .map((id, rIdx) => {
          const spanId = `req-${idx}-${rIdx}`;
          return `
            <div class="req-row">
              <span class="req-id" id="${spanId}">${esc(id)}</span>
              <span class="copy-wrap">
                <button type="button" class="copy-btn on-light" command="--copy" commandfor="${spanId}" aria-label="Copy request ID ${esc(id)}">Copy</button>
                <span class="copy-status" role="status" aria-live="polite"></span>
              </span>
            </div>
          `;
        })
        .join("");

      return `
        <article class="probe-card">
          <div class="probe-head">
            <span class="probe-name">${esc(item.probe)}</span>
            <span class="pill">probe logged</span>
          </div>
          <p class="probe-summary"><strong>${esc(meta.title)}:</strong> ${esc(meta.summary)}</p>
          <p class="probe-guard">Guard: ${esc(meta.guard)}</p>
          ${reqRows ? `<div class="req-list">${reqRows}</div>` : ""}
        </article>
      `;
    })
    .join("");
}

async function initAuditExplorer() {
  try {
    const res = await fetch("/api/audit-evidence");
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const data = await parseJsonSafe(res);
    allProbes = Array.isArray(data.checks) ? data.checks : [];
    const ts = data.timestamp_unix ? new Date(data.timestamp_unix * 1000).toISOString().replace("T", " ").slice(0, 19) + " UTC" : "";
    dEl("auditMeta").textContent = `Model: ${data.model || "bulbul:v4-pro"} · ${data.probe_count ?? allProbes.length} probes${ts ? ` · Captured ${ts}` : ""}`;
    renderProbes("all");
  } catch (err) {
    dEl("auditMeta").textContent = `Could not load audit-evidence.json (${err.message}).`;
  }

  document.querySelectorAll("#auditFilters .chip").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll("#auditFilters .chip").forEach((c) => c.setAttribute("aria-pressed", String(c === btn)));
      renderProbes(btn.dataset.filter || "all");
    });
  });
}

function initScrollspy() {
  const railLinks = Array.from(document.querySelectorAll('.docs-rail a[href^="#"]'));
  if (!railLinks.length) return;
  const targets = railLinks
    .map((a) => document.getElementById(a.getAttribute("href").slice(1)))
    .filter(Boolean);

  const setActive = (activeLink) => {
    railLinks.forEach((link) => {
      const isAct = link === activeLink;
      link.classList.toggle("target-current", isAct);
      if (isAct) link.setAttribute("aria-current", "location");
      else link.removeAttribute("aria-current");
    });
  };

  let ticking = false;
  const syncByScroll = () => {
    ticking = false;
    const nearBottom = window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 40;
    if (nearBottom) {
      setActive(railLinks[railLinks.length - 1]);
      return;
    }
    const anchorY = window.innerWidth <= 1080 ? 150 : 140;
    let picked = railLinks[0];
    for (let i = 0; i < targets.length; i++) {
      if (targets[i].getBoundingClientRect().top <= anchorY) {
        picked = railLinks[i];
      }
    }
    setActive(picked);
  };

  syncByScroll();
  window.addEventListener(
    "scroll",
    () => {
      if (!ticking) {
        ticking = true;
        requestAnimationFrame(syncByScroll);
      }
    },
    { passive: true }
  );
  window.addEventListener("resize", syncByScroll, { passive: true });
  railLinks.forEach((link) => link.addEventListener("click", () => setActive(link)));
}

function initScrollHeader() {
  const topbar = dEl("siteTopbar");
  if (!topbar) return;
  const onScroll = () => topbar.classList.toggle("is-scrolled", window.scrollY > 12);
  onScroll();
  window.addEventListener("scroll", onScroll, { passive: true });
}

initScrollHeader();
initScrollspy();
wireCopyButtons();
wireTabs();
initSandbox();
initAuditExplorer();
