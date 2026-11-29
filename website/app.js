(() => {
"use strict";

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

const LANGUAGES = [
  { code: "auto", name: "Auto Detect", allowTarget: false },
  { code: "en", name: "English", allowTarget: true, tts: "en-US" },
  { code: "id", name: "Indonesian", allowTarget: true, tts: "id-ID" },
  { code: "ja", name: "Japanese", allowTarget: true, tts: "ja-JP" },
  { code: "ko", name: "Korean", allowTarget: true, tts: "ko-KR" },
  { code: "zh-CN", name: "Chinese (Simplified)", allowTarget: true, tts: "zh-CN" },
  { code: "fr", name: "French", allowTarget: true, tts: "fr-FR" },
  { code: "de", name: "German", allowTarget: true, tts: "de-DE" },
  { code: "es", name: "Spanish", allowTarget: true, tts: "es-ES" },
  { code: "ar", name: "Arabic", allowTarget: true, tts: "ar-SA" }
];

const TRANSLATIONS_BY_TARGET = {
  id: {
    shielded: "Gunakan rusqlite::Connection di WAL mode dan jalankan --manifest-path sebelum merge.",
    plain: "Gunakan koneksi rusqlite di mode WAL dan jalankan path manifes sebelum merge."
  },
  ja: {
    shielded: "WAL モードで rusqlite::Connection を使用し、マージ前に --manifest-path を実行してください。",
    plain: "WAL モードで koneksi rusqlite を使用し、マージ前に path manifes を実行してください。"
  },
  ko: {
    shielded: "WAL 모드에서 rusqlite::Connection 을 사용하고 병합 전에 --manifest-path 를 실행하세요.",
    plain: "WAL 모드에서 SQLite 연결을 사용하고 병합 전에 경로를 실행하세요."
  },
  "zh-CN": {
    shielded: "在 WAL 模式下使用 rusqlite::Connection，并在合并前运行 --manifest-path。",
    plain: "在 WAL 模式下使用数据库连接，并在合并前运行路径参数。"
  },
  fr: {
    shielded: "Utilisez rusqlite::Connection en mode WAL et exécutez --manifest-path avant de fusionner.",
    plain: "Utilisez la connexion SQLite en mode WAL et exécutez le chemin du manifeste avant la fusion."
  },
  de: {
    shielded: "Verwenden Sie rusqlite::Connection im WAL-Modus und führen Sie --manifest-path vor dem Merge aus.",
    plain: "Verwenden Sie die Datenbankverbindung im WAL-Modus und führen Sie den Pfad vor dem Zusammenführen aus."
  },
  es: {
    shielded: "Usa rusqlite::Connection en modo WAL y ejecuta --manifest-path antes de fusionar.",
    plain: "Usa la conexión SQLite en modo WAL y ejecuta la ruta del manifiesto antes de fusionar."
  },
  ar: {
    shielded: "استخدم rusqlite::Connection في وضع WAL وقم بتشغيل --manifest-path قبل الدمج.",
    plain: "استخدم اتصال قاعدة البيانات في وضع WAL وقم بتشغيل المسار قبل الدمج."
  }
};

const state = {
  sourceLang: "en",
  targetLang: "id",
  openPicker: null,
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

function getLangSpec(code) {
  return LANGUAGES.find((l) => l.code === code) || LANGUAGES[1];
}

function getDemoTexts() {
  const effectiveSrc = state.sourceLang === "auto" ? "en" : state.sourceLang;
  if (state.customText !== null) {
    const trimmed = state.customText.trim();
    if (!trimmed) {
      return { source: state.customText, target: "Type on the left to translate." };
    }
    const tag = state.targetLang === "en" ? `[EN ${state.tone}]` : `[${state.targetLang.toUpperCase()}]`;
    return { source: state.customText, target: `${tag} ${trimmed}` };
  }

  if (state.targetLang === "en") {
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

  if (effectiveSrc === "id") {
    const targetSample = TRANSLATIONS_BY_TARGET[state.targetLang];
    return {
      source: SAMPLE.idSource,
      target: targetSample ? (state.techSafe ? targetSample.shielded : targetSample.plain) : `[${state.targetLang.toUpperCase()}] ${SAMPLE.idSource}`
    };
  }

  const targetSample = TRANSLATIONS_BY_TARGET[state.targetLang] || TRANSLATIONS_BY_TARGET.id;
  return {
    source: SAMPLE.en,
    target: state.techSafe ? targetSample.shielded : targetSample.plain
  };
}

function renderLangList(mode) {
  const listEl = document.getElementById(`demo-lang-list-${mode}`);
  const searchEl = document.getElementById(`demo-lang-search-${mode}`);
  if (!listEl || !searchEl) return;

  const q = searchEl.value.trim().toLowerCase();
  const currentCode = mode === "source" ? state.sourceLang : state.targetLang;
  const items = LANGUAGES.filter((lang) => {
    if (mode === "target" && !lang.allowTarget) return false;
    if (!q) return true;
    return lang.name.toLowerCase().includes(q) || lang.code.toLowerCase().includes(q);
  });

  listEl.innerHTML = "";
  for (const lang of items) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "rc-lang-opt";
    btn.setAttribute("role", "option");
    btn.setAttribute("aria-selected", String(lang.code === currentCode));
    btn.innerHTML = `<span>${lang.name}</span><span class="rc-lang-opt-code">${lang.code.toUpperCase()}</span>`;
    btn.addEventListener("click", () => {
      if (mode === "source") {
        state.sourceLang = lang.code;
        if (state.sourceLang !== "auto" && state.sourceLang === state.targetLang) {
          state.targetLang = state.sourceLang === "en" ? "id" : "en";
        }
      } else {
        state.targetLang = lang.code;
        if (state.sourceLang !== "auto" && state.sourceLang === state.targetLang) {
          state.sourceLang = state.targetLang === "en" ? "id" : "en";
        }
      }
      state.openPicker = null;
      state.customText = null;
      renderAppPreview();
      announce(`${getLangSpec(state.sourceLang).name} to ${getLangSpec(state.targetLang).name}`);
    });
    listEl.appendChild(btn);
  }
}

function renderAppPreview() {
  const srcSpec = getLangSpec(state.sourceLang);
  const tgtSpec = getLangSpec(state.targetLang);
  const isTargetEn = state.targetLang === "en";

  document.getElementById("demo-header-title").textContent =
    state.sourceLang === "auto"
      ? `Auto Detect (English) to ${tgtSpec.name}`
      : `${srcSpec.name} to ${tgtSpec.name}`;

  const drawer = document.getElementById("demo-tone-drawer");
  drawer.setAttribute("data-open", String(isTargetEn));
  drawer.setAttribute("aria-hidden", String(!isTargetEn));

  const seg = document.getElementById("demo-tone-seg");
  seg.setAttribute("data-active-index", state.tone === "formal" ? "1" : "0");
  document.getElementById("demo-tone-casual").setAttribute("aria-checked", String(state.tone === "casual"));
  document.getElementById("demo-tone-casual").tabIndex = isTargetEn ? 0 : -1;
  document.getElementById("demo-tone-formal").setAttribute("aria-checked", String(state.tone === "formal"));
  document.getElementById("demo-tone-formal").tabIndex = isTargetEn ? 0 : -1;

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

  document.getElementById("demo-src-label").textContent = srcSpec.name;
  document.getElementById("demo-tgt-label").textContent = tgtSpec.name;
  document.getElementById("demo-swap-btn").style.transform = `rotate(${state.swapAngle}deg)`;

  for (const mode of ["source", "target"]) {
    const isOpen = state.openPicker === mode;
    const pop = document.getElementById(`demo-lang-popover-${mode}`);
    const pill = document.getElementById(mode === "source" ? "demo-src-pill" : "demo-tgt-pill");
    if (pop && pill) {
      pop.hidden = !isOpen;
      pill.setAttribute("aria-expanded", String(isOpen));
      if (isOpen) {
        renderLangList(mode);
      }
    }
  }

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
  const prevSrc = state.sourceLang === "auto" ? "en" : state.sourceLang;
  state.sourceLang = state.targetLang;
  state.targetLang = prevSrc;
  state.openPicker = null;
  state.swapAngle += 180;
  state.customText = null;
  renderAppPreview();
  announce(`${getLangSpec(state.sourceLang).name} to ${getLangSpec(state.targetLang).name}`);
}

function toggleLangPicker(mode) {
  state.openPicker = state.openPicker === mode ? null : mode;
  renderAppPreview();
  if (state.openPicker) {
    const searchEl = document.getElementById(`demo-lang-search-${mode}`);
    if (searchEl) {
      searchEl.value = "";
      renderLangList(mode);
      searchEl.focus();
    }
  }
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
  document.getElementById("demo-src-pill").addEventListener("click", (event) => {
    event.stopPropagation();
    toggleLangPicker("source");
  });
  document.getElementById("demo-tgt-pill").addEventListener("click", (event) => {
    event.stopPropagation();
    toggleLangPicker("target");
  });
  document.getElementById("demo-qa-swap").addEventListener("click", swapDirection);

  for (const mode of ["source", "target"]) {
    const searchEl = document.getElementById(`demo-lang-search-${mode}`);
    const popEl = document.getElementById(`demo-lang-popover-${mode}`);
    if (searchEl) {
      searchEl.addEventListener("input", () => renderLangList(mode));
    }
    if (popEl) {
      popEl.addEventListener("click", (event) => event.stopPropagation());
    }
  }

  document.addEventListener("click", () => {
    if (state.openPicker !== null) {
      state.openPicker = null;
      renderAppPreview();
    }
  });

  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && state.openPicker !== null) {
      state.openPicker = null;
      renderAppPreview();
    }
  });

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
      u.lang = getLangSpec(state.targetLang).tts || "id-ID";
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

  const copyBuildBtn = document.getElementById("copy-build-btn");
  const copyBuildLabel = document.getElementById("copy-build-label");
  const buildCode = document.getElementById("build-cmd-code");
  let copyBuildTimer;
  copyBuildBtn.addEventListener("click", () => {
    copyWithFeedback(buildCode.textContent.trim(), copyBuildLabel, "Copy", "Copied", "Build commands copied");
    copyBuildBtn.setAttribute("data-copied", "true");
    window.clearTimeout(copyBuildTimer);
    copyBuildTimer = window.setTimeout(() => {
      copyBuildBtn.removeAttribute("data-copied");
    }, 1400);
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

function wireWorkflowShowcase() {
  const tablist = document.getElementById("workflow-tablist");
  if (!tablist) return;

  const tabs = Array.from(tablist.querySelectorAll('[role="tab"]'));
  const panels = Array.from(document.querySelectorAll('#workflow [role="tabpanel"]'));
  if (!tabs.length || tabs.length !== panels.length) return;

  let activeIndex = tabs.findIndex((tab) => tab.getAttribute("aria-selected") === "true");
  if (activeIndex < 0) activeIndex = 0;

  function selectWorkflowTab(nextIndex, { moveFocus = false, announceChange = false } = {}) {
    const normalized = (nextIndex + tabs.length) % tabs.length;
    activeIndex = normalized;

    tabs.forEach((tab, index) => {
      const selected = index === normalized;
      tab.setAttribute("aria-selected", String(selected));
      tab.tabIndex = selected ? 0 : -1;
    });

    panels.forEach((panel, index) => {
      const selected = index === normalized;
      if (selected) {
        panel.hidden = false;
        panel.tabIndex = 0;
      } else {
        panel.setAttribute("hidden", "until-found");
        panel.removeAttribute("tabindex");
      }
    });

    if (moveFocus) {
      tabs[normalized].focus();
    }

    if (announceChange) {
      const titleEl = tabs[normalized].querySelector(".wf-tab-title");
      if (titleEl) {
        announce(titleEl.textContent.trim());
      }
    }
  }

  tabs.forEach((tab, index) => {
    tab.addEventListener("click", () => {
      selectWorkflowTab(index, { moveFocus: false, announceChange: true });
    });
  });

  tablist.addEventListener("keydown", (event) => {
    switch (event.key) {
      case "ArrowDown":
      case "ArrowRight":
        event.preventDefault();
        selectWorkflowTab(activeIndex + 1, { moveFocus: true, announceChange: true });
        break;
      case "ArrowUp":
      case "ArrowLeft":
        event.preventDefault();
        selectWorkflowTab(activeIndex - 1, { moveFocus: true, announceChange: true });
        break;
      case "Home":
        event.preventDefault();
        selectWorkflowTab(0, { moveFocus: true, announceChange: true });
        break;
      case "End":
        event.preventDefault();
        selectWorkflowTab(tabs.length - 1, { moveFocus: true, announceChange: true });
        break;
      default:
        break;
    }
  });

  panels.forEach((panel, index) => {
    panel.addEventListener("beforematch", () => {
      selectWorkflowTab(index, { moveFocus: false, announceChange: false });
    });
  });
}

function wireCliScroller() {
  const scroller = document.getElementById("build-cmd-scroll");
  if (!scroller) return;

  scroller.addEventListener(
    "wheel",
    (event) => {
      if (scroller.scrollWidth <= scroller.clientWidth) return;
      if (Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
      const maxScroll = scroller.scrollWidth - scroller.clientWidth;
      const next = scroller.scrollLeft + event.deltaY;
      if ((event.deltaY > 0 && scroller.scrollLeft < maxScroll) || (event.deltaY < 0 && scroller.scrollLeft > 0)) {
        event.preventDefault();
        scroller.scrollLeft = Math.max(0, Math.min(maxScroll, next));
      }
    },
    { passive: false }
  );

  let dragging = false;
  let startX = 0;
  let startScrollLeft = 0;

  scroller.addEventListener("pointerdown", (event) => {
    if (event.pointerType !== "mouse" || event.button !== 0) return;
    if (scroller.scrollWidth <= scroller.clientWidth) return;
    dragging = true;
    startX = event.clientX;
    startScrollLeft = scroller.scrollLeft;
    scroller.classList.add("is-dragging");
  });

  window.addEventListener("pointermove", (event) => {
    if (!dragging) return;
    const dx = event.clientX - startX;
    if (Math.abs(dx) > 3) {
      scroller.scrollLeft = startScrollLeft - dx;
    }
  });

  const endDrag = () => {
    if (!dragging) return;
    dragging = false;
    scroller.classList.remove("is-dragging");
  };
  window.addEventListener("pointerup", endDrag);
  window.addEventListener("pointercancel", endDrag);

  if (!CSS.supports("animation-timeline", "scroll()")) {
    const syncFades = () => {
      const maxScroll = scroller.scrollWidth - scroller.clientWidth;
      scroller.classList.toggle("more-start", scroller.scrollLeft > 2);
      scroller.classList.toggle("more-end", scroller.scrollLeft < maxScroll - 2);
    };
    scroller.addEventListener("scroll", syncFades, { passive: true });
    window.addEventListener("resize", syncFades);
    syncFades();
  }
}

renderAppPreview();
wireEvents();
wireWorkflowShowcase();
wireCliScroller();
})();
