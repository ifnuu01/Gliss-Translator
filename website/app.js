const SAMPLE = {
  en: "Use rusqlite::Connection in WAL mode and run --manifest-path before merging.",
  idShielded: "Gunakan rusqlite::Connection di WAL mode dan jalankan --manifest-path sebelum merge.",
  idPlain: "Gunakan koneksi rusqlite di mode WAL dan jalankan path manifes sebelum merge.",
  idSource: "Pastikan jendela Magnetic Edge Dock tetap menempel di dalam rcWork monitor aktif.",
  enCasual: "Keep the Magnetic Edge Dock window snapped inside the active monitor's rcWork area.",
  enFormal: "Ensure the Magnetic Edge Dock window remains docked within the active display's rcWork bounds.",
  enPlainCasual: "Keep the magnetic edge dock window snapped inside the active monitor's working area.",
  enPlainFormal: "Ensure the magnetic edge dock window remains docked within the active display's working bounds."
};

const state = {
  direction: "en-id",
  tone: "casual",
  techSafe: true,
  pinned: false,
  compactMode: true,
  swapAngle: 0,
  customText: null
};

const announcer = document.getElementById("live-announcer");
function announce(message) {
  if (!announcer) return;
  announcer.textContent = "";
  window.setTimeout(() => {
    announcer.textContent = message;
  }, 15);
}

function getDemoTexts() {
  if (state.customText !== null) {
    return {
      source: state.customText,
      target: state.customText.trim()
        ? (state.direction === "en-id"
            ? `[ID] ${state.customText.trim()}`
            : `[EN ${state.tone}] ${state.customText.trim()}`)
        : "Type on the left to translate."
    };
  }

  if (state.direction === "en-id") {
    return {
      source: SAMPLE.en,
      target: state.techSafe ? SAMPLE.idShielded : SAMPLE.idPlain
    };
  }

  if (state.techSafe) {
    return {
      source: SAMPLE.idSource,
      target: state.tone === "formal" ? SAMPLE.enFormal : SAMPLE.enCasual
    };
  }
  return {
    source: SAMPLE.idSource,
    target: state.tone === "formal" ? SAMPLE.enPlainFormal : SAMPLE.enPlainCasual
  };
}

function renderAppPreview() {
  const isIdToEn = state.direction === "id-en";
  document.getElementById("demo-header-title").textContent = isIdToEn
    ? "Indonesian to English"
    : "English to Indonesian";

  const drawer = document.getElementById("demo-tone-drawer");
  drawer.setAttribute("data-open", String(isIdToEn));
  drawer.setAttribute("aria-hidden", String(!isIdToEn));

  const seg = document.getElementById("demo-tone-seg");
  seg.setAttribute("data-active-index", state.tone === "formal" ? "1" : "0");
  document.getElementById("demo-tone-casual").setAttribute("aria-checked", String(state.tone === "casual"));
  document.getElementById("demo-tone-casual").tabIndex = isIdToEn ? 0 : -1;
  document.getElementById("demo-tone-formal").setAttribute("aria-checked", String(state.tone === "formal"));
  document.getElementById("demo-tone-formal").tabIndex = isIdToEn ? 0 : -1;

  const techBtn = document.getElementById("demo-tech-safe-btn");
  techBtn.setAttribute("aria-checked", String(state.techSafe));
  document.getElementById("demo-tech-safe-label").style.color = state.techSafe ? "var(--text-primary)" : "var(--text-muted)";
  document.getElementById("demo-tech-safe-track").setAttribute("data-checked", String(state.techSafe));

  const pinBtn = document.getElementById("demo-pin-btn");
  pinBtn.setAttribute("aria-pressed", String(state.pinned));

  const { source, target } = getDemoTexts();
  const srcInput = document.getElementById("demo-source-input");
  if (srcInput.value !== source) {
    srcInput.value = source;
  }
  const tgtEl = document.getElementById("demo-target-text");
  tgtEl.textContent = target;
  tgtEl.style.color = target === "Type on the left to translate." ? "var(--text-muted)" : "var(--text-primary)";

  document.getElementById("demo-src-pill").textContent = isIdToEn ? "Indonesian" : "English";
  document.getElementById("demo-tgt-pill").textContent = isIdToEn ? "English" : "Indonesian";
  document.getElementById("demo-swap-btn").style.transform = `rotate(${state.swapAngle}deg)`;

  const qa = document.getElementById("demo-quick-actions");
  qa.hidden = state.compactMode;
  const compactBtn = document.getElementById("demo-compact-btn");
  compactBtn.setAttribute("aria-pressed", String(!state.compactMode));
  const compactLabel = state.compactMode ? "Show Quick Actions" : "Compact Mode";
  compactBtn.setAttribute("aria-label", compactLabel);
  compactBtn.setAttribute("title", compactLabel);
}

async function copyWithFeedback(text, labelEl, defaultLabel, copiedLabel, announcement) {
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
    }
  } catch {
    // Fallback announcement works even on non-secure preview origins
  }
  labelEl.textContent = copiedLabel;
  announce(announcement);
  window.setTimeout(() => {
    labelEl.textContent = defaultLabel;
  }, 1400);
}

function swapDirection() {
  state.direction = state.direction === "en-id" ? "id-en" : "en-id";
  state.swapAngle += 180;
  state.customText = null;
  renderAppPreview();
  announce(state.direction === "id-en" ? "Indonesian to English" : "English to Indonesian");
}

function flashSaveFeedback() {
  const saveBtn = document.getElementById("demo-save-btn");
  const saveLabel = document.getElementById("demo-save-label");
  saveLabel.textContent = "Saved";
  saveBtn.style.color = "var(--text-primary)";
  announce("Saved entry to Wordbook preview.");
  window.setTimeout(() => {
    saveLabel.textContent = "Save";
    saveBtn.style.color = "";
  }, 1400);
}

function wireEvents() {
  document.getElementById("demo-swap-btn").addEventListener("click", swapDirection);
  document.getElementById("demo-src-pill").addEventListener("click", swapDirection);
  document.getElementById("demo-tgt-pill").addEventListener("click", swapDirection);
  document.getElementById("demo-qa-swap").addEventListener("click", swapDirection);

  document.getElementById("demo-tone-casual").addEventListener("click", () => {
    state.tone = "casual";
    renderAppPreview();
  });

  document.getElementById("demo-tone-formal").addEventListener("click", () => {
    state.tone = "formal";
    renderAppPreview();
  });

  document.getElementById("demo-tech-safe-btn").addEventListener("click", () => {
    state.techSafe = !state.techSafe;
    renderAppPreview();
    announce(state.techSafe ? "Tech-Safe enabled" : "Tech-Safe disabled");
  });

  document.getElementById("demo-pin-btn").addEventListener("click", () => {
    state.pinned = !state.pinned;
    renderAppPreview();
    announce(state.pinned ? "Window pinned on top" : "Window unpinned");
  });

  document.getElementById("demo-clear-btn").addEventListener("click", () => {
    state.customText = "";
    renderAppPreview();
    document.getElementById("demo-source-input").focus();
    announce("Cleared");
  });

  document.getElementById("demo-source-input").addEventListener("input", (event) => {
    state.customText = event.currentTarget.value;
    renderAppPreview();
  });

  document.getElementById("demo-speak-btn").addEventListener("click", () => {
    const text = document.getElementById("demo-target-text").textContent;
    if ("speechSynthesis" in window && text && text !== "Type on the left to translate.") {
      window.speechSynthesis.cancel();
      const u = new SpeechSynthesisUtterance(text);
      u.lang = state.direction === "id-en" ? "en-US" : "id-ID";
      window.speechSynthesis.speak(u);
    }
    announce("Playing audio");
  });

  document.getElementById("demo-compact-btn").addEventListener("click", () => {
    state.compactMode = !state.compactMode;
    renderAppPreview();
  });

  document.getElementById("demo-settings-btn").addEventListener("click", () => {
    announce("Settings opens provider keys, theme, and hotkeys in the desktop app.");
  });

  document.getElementById("demo-hide-btn").addEventListener("click", () => {
    announce("In the desktop app, Hide Window minimizes Glossa to the Magnetic Edge Dock.");
  });

  const copyLabel = document.getElementById("demo-copy-label");
  document.getElementById("demo-copy-btn").addEventListener("click", () => {
    const text = document.getElementById("demo-target-text").textContent;
    copyWithFeedback(text, copyLabel, "Copy Translation", "Copied", "Copied to clipboard");
  });

  document.getElementById("demo-save-btn").addEventListener("click", flashSaveFeedback);
  document.getElementById("demo-qa-save").addEventListener("click", flashSaveFeedback);
  document.getElementById("demo-qa-wordbook").addEventListener("click", () => {
    announce("Wordbook opens your saved SQLite entries via Alt+W.");
  });

  const marquee = document.getElementById("engines-marquee");
  const marqueeToggle = document.getElementById("marquee-toggle-btn");
  marqueeToggle.addEventListener("click", () => {
    const paused = marquee.getAttribute("data-paused") === "true";
    marquee.setAttribute("data-paused", String(!paused));
    marqueeToggle.textContent = paused ? "Pause motion" : "Resume motion";
  });

  const copyBuildBtn = document.getElementById("copy-build-btn");
  const buildCode = document.getElementById("build-cmd-code");
  copyBuildBtn.addEventListener("click", () => {
    copyWithFeedback(buildCode.textContent.trim(), copyBuildBtn, "Copy", "Copied", "Build commands copied");
  });

  const menuBtn = document.getElementById("mobile-menu-btn");
  const mobileNav = document.getElementById("mobile-nav");
  function setMenuOpen(open) {
    mobileNav.hidden = !open;
    menuBtn.setAttribute("aria-expanded", String(open));
    menuBtn.setAttribute("aria-label", open ? "Close navigation menu" : "Open navigation menu");
  }

  menuBtn.addEventListener("click", () => setMenuOpen(mobileNav.hidden));
  mobileNav.querySelectorAll("a").forEach((link) => {
    link.addEventListener("click", () => setMenuOpen(false));
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !mobileNav.hidden) {
      setMenuOpen(false);
      menuBtn.focus();
    }
  });
}

renderAppPreview();
wireEvents();
