const DEMO_TEXT = {
  en: ["Use ", "rusqlite::Connection", " in ", "WAL mode", " and run ", "--manifest-path", " before merging."],
  idCasual: ["Gunakan ", "rusqlite::Connection", " di ", "WAL mode", " dan jalankan ", "--manifest-path", " sebelum merge."],
  idFormal: ["Gunakan ", "rusqlite::Connection", " pada ", "WAL mode", " serta jalankan ", "--manifest-path", " sebelum penggabungan."],
  unshieldedCasual: "Gunakan koneksi rusqlite di mode WAL dan jalankan path manifes sebelum merge.",
  unshieldedFormal: "Gunakan koneksi rusqlite pada mode WAL serta jalankan path manifes sebelum penggabungan."
};

const state = {
  swapped: false,
  tone: "casual",
  shield: true
};

const announcer = document.getElementById("live-announcer");
function announce(message) {
  if (!announcer) return;
  announcer.textContent = "";
  window.setTimeout(() => {
    announcer.textContent = message;
  }, 15);
}

function renderTokens(container, tokens, highlightShield) {
  container.replaceChildren();
  for (let i = 0; i < tokens.length; i += 1) {
    if (highlightShield && i % 2 === 1) {
      const span = document.createElement("code");
      span.className = "inline-token";
      span.textContent = tokens[i];
      container.appendChild(span);
    } else {
      container.appendChild(document.createTextNode(tokens[i]));
    }
  }
}

function getOutputString() {
  if (state.swapped) return DEMO_TEXT.en.join("");
  if (!state.shield) {
    return state.tone === "casual" ? DEMO_TEXT.unshieldedCasual : DEMO_TEXT.unshieldedFormal;
  }
  return (state.tone === "casual" ? DEMO_TEXT.idCasual : DEMO_TEXT.idFormal).join("");
}

function renderDemo() {
  const dirLabel = document.getElementById("demo-dir-label");
  const srcCaption = document.getElementById("demo-source-caption");
  const tgtCaption = document.getElementById("demo-target-caption");
  const srcText = document.getElementById("demo-source-text");
  const tgtText = document.getElementById("demo-target-text");
  const statusCaption = document.getElementById("demo-status-caption");

  dirLabel.textContent = state.swapped ? "Indonesian -> English" : "English -> Indonesian";
  srcCaption.textContent = state.swapped ? "Source (Indonesian)" : "Source (English)";
  tgtCaption.textContent = `Translation (${state.tone === "casual" ? "Casual" : "Formal"})`;
  statusCaption.textContent = state.shield
    ? "Copy-only workflow \u00b7 Tech-Safe shield active"
    : "Copy-only workflow \u00b7 Tech-Safe shield off";

  const srcTokens = state.swapped
    ? (state.tone === "casual" ? DEMO_TEXT.idCasual : DEMO_TEXT.idFormal)
    : DEMO_TEXT.en;
  renderTokens(srcText, srcTokens, state.shield);

  if (state.shield || state.swapped) {
    const tgtTokens = state.swapped
      ? DEMO_TEXT.en
      : (state.tone === "casual" ? DEMO_TEXT.idCasual : DEMO_TEXT.idFormal);
    renderTokens(tgtText, tgtTokens, state.shield);
  } else {
    tgtText.textContent = getOutputString();
  }

  document.getElementById("demo-tone-casual").setAttribute("aria-pressed", String(state.tone === "casual"));
  document.getElementById("demo-tone-formal").setAttribute("aria-pressed", String(state.tone === "formal"));
  document.getElementById("demo-shield-btn").setAttribute("aria-pressed", String(state.shield));
}

async function copyWithFeedback(text, button, defaultLabel, copiedLabel, announcement) {
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
    }
  } catch {
    // Graceful status feedback in non-HTTPS preview contexts
  }
  button.textContent = copiedLabel;
  announce(announcement);
  window.setTimeout(() => {
    button.textContent = defaultLabel;
  }, 1800);
}

function wireEvents() {
  document.getElementById("demo-swap-btn").addEventListener("click", () => {
    state.swapped = !state.swapped;
    renderDemo();
    announce("Swapped language direction.");
  });

  document.getElementById("demo-tone-casual").addEventListener("click", () => {
    state.tone = "casual";
    renderDemo();
  });

  document.getElementById("demo-tone-formal").addEventListener("click", () => {
    state.tone = "formal";
    renderDemo();
  });

  document.getElementById("demo-shield-btn").addEventListener("click", () => {
    state.shield = !state.shield;
    renderDemo();
    announce(state.shield ? "Tech-Safe shield enabled." : "Tech-Safe shield disabled.");
  });

  const copyBtn = document.getElementById("demo-copy-btn");
  copyBtn.addEventListener("click", () => {
    copyWithFeedback(getOutputString(), copyBtn, "Copy Translation", "Copied!", "Translation copied to clipboard.");
  });

  const saveBtn = document.getElementById("demo-save-btn");
  saveBtn.addEventListener("click", () => {
    saveBtn.textContent = "Saved to wordbook.db";
    announce("Saved phrase to Wordbook preview.");
    window.setTimeout(() => {
      saveBtn.textContent = "Save to Wordbook";
    }, 1800);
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
    copyWithFeedback(buildCode.textContent.trim(), copyBuildBtn, "Copy", "Copied!", "Build commands copied.");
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

renderDemo();
wireEvents();
