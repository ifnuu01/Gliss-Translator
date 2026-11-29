import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import * as ipc from "../lib/ipc";
import { getConfig, resetMockBridgeState } from "../lib/ipc";
import { createDefaultConfig } from "../lib/types";

type EventCallback = (event: { payload?: unknown }) => void;

const mockedTauriListeners = new Map<string, EventCallback>();

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (eventName: string, handler: EventCallback) => {
    mockedTauriListeners.set(eventName, handler);
    return () => {
      if (mockedTauriListeners.get(eventName) === handler) {
        mockedTauriListeners.delete(eventName);
      }
    };
  }),
}));

const FORBIDDEN_INDONESIAN_CHROME = [
  "simpan kata",
  "lihat arti",
  "sembunyikan arti",
  "pengaturan",
  "kamus",
  "terjemahkan",
  "salin terjemahan",
];

describe("Glossa App E2E Integration", () => {
  beforeEach(() => {
    resetMockBridgeState();
    mockedTauriListeners.clear();
    document.documentElement.removeAttribute("data-theme");
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it("navigates cleanly across Translate, Wordbook, and Settings with 100% English chrome", async () => {
    render(() => <App />);

    const shell = screen.getByTestId("glossa-app-shell");
    expect(shell.getAttribute("data-active-view")).toBe("translate");
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    expect(screen.getByText("English to Indonesian")).toBeTruthy();

    // Quick Actions starts collapsed by default; expand it via compact-mode-btn
    const compactBtn = screen.getByTestId("compact-mode-btn");
    expect(compactBtn.getAttribute("aria-pressed")).toBe("true");
    expect(screen.queryByTestId("quick-actions-section")).toBeNull();
    await fireEvent.click(compactBtn);
    expect(compactBtn.getAttribute("aria-pressed")).toBe("false");
    expect(screen.getByTestId("quick-actions-section")).toBeTruthy();

    // Open Wordbook from Translate quick actions
    const openWordbookBtn = screen.getByTestId("row-open-wordbook");
    await fireEvent.click(openWordbookBtn);

    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("wordbook");
      expect(screen.getByRole("heading", { name: "Wordbook" })).toBeTruthy();
    });

    // Return from Wordbook via Escape and verify expanded Quick Actions persisted in App state
    await fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("translate");
    });
    expect(screen.getByTestId("compact-mode-btn").getAttribute("aria-pressed")).toBe("false");
    expect(screen.getByTestId("quick-actions-section")).toBeTruthy();

    // Open Settings via BottomCapsuleBar settings trigger
    const settingsBtn = screen.getByTestId("bottom-settings-btn");
    await fireEvent.click(settingsBtn);

    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("settings");
      expect(screen.getByRole("heading", { name: "Settings" })).toBeTruthy();
    });

    // Verify 100% English UI Chrome across rendered text (zero em-dash, zero Indonesian UI chrome)
    const renderedText = (document.body.textContent ?? "").toLowerCase();
    expect(renderedText).not.toContain("\u2014");
    for (const forbidden of FORBIDDEN_INDONESIAN_CHROME) {
      expect(renderedText).not.toContain(forbidden);
    }

    // Navigate back to Translate
    await fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("translate");
    });
  });

  it("syncs live theme switching and persists Settings changes into TranslateView", async () => {
    render(() => <App />);

    const shell = screen.getByTestId("glossa-app-shell");
    const settingsBtn = screen.getByTestId("bottom-settings-btn");
    await fireEvent.click(settingsBtn);

    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("settings");
    });

    // Switch theme to Light
    const lightOption = screen.getByRole("radio", { name: "Daylight Glass Light" });
    await fireEvent.click(lightOption);

    await waitFor(() => {
      expect(document.documentElement.getAttribute("data-theme")).toBe("light");
      expect(shell.getAttribute("data-theme")).toBe("light");
    });

    // Toggle Open at Login on and verify persistence
    const openAtLoginSwitch = screen.getByRole("switch", { name: /Open at Login/i });
    await fireEvent.click(openAtLoginSwitch);

    await waitFor(async () => {
      const persisted = await getConfig();
      expect(persisted.theme).toBe("light");
      expect(persisted.openAtLogin).toBe(true);
    });

    // Return to TranslateView and verify theme remains Light
    await fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("translate");
      expect(shell.getAttribute("data-theme")).toBe("light");
    });
  });

  it("routes Elevated Window Notice Snap OCR result directly into TranslateView with immediate translation", async () => {
    render(() => <App initialView="elevated" />);

    const shell = screen.getByTestId("glossa-app-shell");
    expect(shell.getAttribute("data-active-view")).toBe("elevated");
    expect(screen.getByTestId("status-notice-elevated")).toBeTruthy();
    expect(screen.getByText("Elevated Window Notice")).toBeTruthy();

    const snapOcrBtn = screen.getByRole("button", { name: /Snap OCR/i });
    await fireEvent.click(snapOcrBtn);

    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("translate");
    });

    const sourceInput = screen.getByRole("textbox", { name: /Source text/i }) as HTMLTextAreaElement;
    expect(sourceInput.value).toContain("Ensure every retry handler remains idempotent.");

    await waitFor(() => {
      expect(
        screen.getByText(/\[ID Translation\]: Ensure every retry handler remains idempotent\./i),
      ).toBeTruthy();
    });
  });

  it("supports Ready status notice flow into Indonesian to English typing mode", async () => {
    render(() => <App initialView="ready" />);

    const shell = screen.getByTestId("glossa-app-shell");
    expect(shell.getAttribute("data-active-view")).toBe("ready");
    expect(screen.getByText("Ready to Translate")).toBeTruthy();

    const startTypingBtn = screen.getByRole("button", { name: /Start Typing \(ID to EN\)/i });
    await fireEvent.click(startTypingBtn);

    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("translate");
      expect(screen.getByText("Indonesian to English")).toBeTruthy();
    });
  });

  it("supports Alt+W shortcut to open Wordbook and Alt+Q to return to Translate", async () => {
    render(() => <App />);

    const shell = screen.getByTestId("glossa-app-shell");
    expect(shell.getAttribute("data-active-view")).toBe("translate");

    await fireEvent.keyDown(window, { key: "w", altKey: true });
    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("wordbook");
    });

    await fireEvent.keyDown(window, { key: "q", altKey: true });
    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("translate");
    });
  });

  it("renders full-bleed transparent shell, 8 edge/corner resize handles, and syncs Pin state across views", async () => {
    const pinSpy = vi.spyOn(ipc, "setWindowPinned").mockResolvedValue();
    render(() => <App initialView="ready" />);

    const shell = screen.getByTestId("glossa-app-shell");
    expect(shell.classList.contains("w-screen")).toBe(true);
    expect(shell.classList.contains("h-screen")).toBe(true);
    expect(shell.classList.contains("bg-transparent")).toBe(true);
    expect(shell.classList.contains("p-[1px]")).toBe(true);

    const directions = [
      "North",
      "South",
      "East",
      "West",
      "NorthWest",
      "NorthEast",
      "SouthWest",
      "SouthEast",
    ] as const;
    for (const dir of directions) {
      const grip = screen.getByTestId(`resize-handle-${dir}`);
      expect(grip.getAttribute("data-resize-direction")).toBe(dir);
    }

    // Pin in Ready notice view and transition into TranslateView -> pin state stays synced
    const readyPinBtn = screen.getByTestId("header-pin-btn");
    expect(readyPinBtn.getAttribute("aria-pressed")).toBe("false");
    await fireEvent.click(readyPinBtn);
    expect(pinSpy).toHaveBeenCalledTimes(1);
    expect(pinSpy).toHaveBeenLastCalledWith(true);

    const startTypingBtn = screen.getByRole("button", { name: /Start Typing \(ID to EN\)/i });
    await fireEvent.click(startTypingBtn);

    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("translate");
    });

    const translatePinBtn = screen.getByTestId("header-pin-btn");
    expect(translatePinBtn.getAttribute("aria-pressed")).toBe("true");
    await fireEvent.click(translatePinBtn);
    expect(pinSpy).toHaveBeenCalledTimes(2);
    expect(pinSpy).toHaveBeenLastCalledWith(false);
    expect(translatePinBtn.getAttribute("aria-pressed")).toBe("false");
  });

  it("drives smooth Raycast window open/close stage transitions via Tauri motion events", async () => {
    const queuedFrames: FrameRequestCallback[] = [];
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb: FrameRequestCallback) => {
      queuedFrames.push(cb);
      return queuedFrames.length;
    });
    vi.spyOn(window, "cancelAnimationFrame").mockImplementation(() => {});
    vi.spyOn(ipc, "isTauriRuntime").mockReturnValue(true);
    vi.spyOn(ipc, "getConfig").mockResolvedValue(createDefaultConfig());
    vi.spyOn(ipc, "queryWordbook").mockResolvedValue({ items: [], totalCount: 0 });

    render(() => <App />);

    const stage = screen.getByTestId("window-stage");
    expect(stage.classList.contains("rc-window-stage")).toBe(true);
    expect(stage.getAttribute("data-stage")).toBe("open");

    await waitFor(() => {
      expect(mockedTauriListeners.has("glossa://window-animate-in")).toBe(true);
      expect(mockedTauriListeners.has("glossa://window-animate-out")).toBe(true);
    });

    // Trigger close fade-out motion
    mockedTauriListeners.get("glossa://window-animate-out")?.({});
    expect(stage.getAttribute("data-stage")).toBe("closing");

    // Re-open triggers entering keyframe -> next animation frame transitions cleanly to open
    mockedTauriListeners.get("glossa://window-animate-in")?.({});
    expect(stage.getAttribute("data-stage")).toBe("entering");
    expect(queuedFrames.length).toBe(1);

    queuedFrames[0](16);
    expect(stage.getAttribute("data-stage")).toBe("open");
  });

  it("re-pastes and translates identical highlighted text after Clear and keeps cleared state across view switches", async () => {
    vi.spyOn(ipc, "isTauriRuntime").mockReturnValue(true);
    vi.spyOn(ipc, "getConfig").mockResolvedValue(createDefaultConfig());
    vi.spyOn(ipc, "queryWordbook").mockResolvedValue({ items: [], totalCount: 0 });
    const translateSpy = vi.spyOn(ipc, "translateText").mockImplementation(async (req) => ({
      reqId: req.reqId,
      translatedText: `Translated: ${req.text}`,
    }));

    render(() => <App />);

    await waitFor(() => {
      expect(mockedTauriListeners.has("glossa://open-translate")).toBe(true);
    });

    const openTranslate = mockedTauriListeners.get("glossa://open-translate");
    const sourceInput = screen.getByTestId("source-textarea") as HTMLTextAreaElement;

    // 1. Emit glossa://open-translate with text X
    openTranslate?.({ payload: { text: "Ensure every retry handler remains idempotent." } });
    await waitFor(() => {
      expect(sourceInput.value).toBe("Ensure every retry handler remains idempotent.");
      expect(screen.getByTestId("translate-target-text").textContent).toBe(
        "Translated: Ensure every retry handler remains idempotent.",
      );
    });
    expect(translateSpy).toHaveBeenCalledTimes(1);

    // 2. Click clear-source-btn
    await fireEvent.click(screen.getByTestId("clear-source-btn"));
    expect(sourceInput.value).toBe("");
    expect(screen.getByTestId("translate-target-text").textContent).toBe(
      "Type on the left to translate.",
    );

    // 3. Re-emit glossa://open-translate with identical text X -> must paste and translate again
    openTranslate?.({ payload: { text: "Ensure every retry handler remains idempotent." } });
    await waitFor(() => {
      expect(sourceInput.value).toBe("Ensure every retry handler remains idempotent.");
      expect(screen.getByTestId("translate-target-text").textContent).toBe(
        "Translated: Ensure every retry handler remains idempotent.",
      );
    });
    expect(translateSpy).toHaveBeenCalledTimes(2);

    // 4. Clear again, switch to Wordbook and back -> source-textarea must stay empty
    await fireEvent.click(screen.getByTestId("clear-source-btn"));
    expect(sourceInput.value).toBe("");

    await fireEvent.keyDown(window, { key: "w", altKey: true });
    const shell = screen.getByTestId("glossa-app-shell");
    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("wordbook");
    });

    await fireEvent.keyDown(window, { key: "q", altKey: true });
    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("translate");
    });
    const returnedTextarea = screen.getByTestId("source-textarea") as HTMLTextAreaElement;
    expect(returnedTextarea.value).toBe("");
    expect(translateSpy).toHaveBeenCalledTimes(2);
  });

  it("preserves left Edge Dock side when toggling Casual/Formal after glossa://config-updated and prevents word count double-counting on upsert", async () => {
    vi.spyOn(ipc, "isTauriRuntime").mockReturnValue(true);
    let storedConfig = createDefaultConfig();
    let totalSaved = 6;
    vi.spyOn(ipc, "getConfig").mockImplementation(async () => storedConfig);
    vi.spyOn(ipc, "queryWordbook").mockImplementation(async () => ({
      items: [],
      totalCount: totalSaved,
    }));
    vi.spyOn(ipc, "translateText").mockImplementation(async (req) => ({
      reqId: req.reqId,
      translatedText: "Halo dunia",
    }));
    vi.spyOn(ipc, "saveWord").mockImplementation(async (term, meaning) => ({
      id: 1,
      term,
      phonetic: "",
      pos: "",
      meaning,
      group: "Today",
      dateLabel: "Today",
    }));
    const patchSpy = vi
      .spyOn(ipc, "patchTranslatePreferences")
      .mockImplementation(async (partial) => {
        storedConfig = {
          ...storedConfig,
          ...partial,
        };
        return storedConfig;
      });
    const saveConfigSpy = vi.spyOn(ipc, "saveConfig");

    render(() => <App initialText="tolong cek log sekarang" />);

    await waitFor(() => {
      expect(mockedTauriListeners.has("glossa://config-updated")).toBe(true);
    });

    // Backend drags Edge Dock to left and emits config update.
    storedConfig = {
      ...storedConfig,
      edgeDock: { ...storedConfig.edgeDock, side: "left", yRatio: 0.25 },
    };
    mockedTauriListeners.get("glossa://config-updated")?.({ payload: storedConfig });

    // Switch tone from Casual -> Formal via HeaderBar drawer (must keep left dock side intact).
    await fireEvent.click(screen.getByRole("radio", { name: "Formal" }));

    await waitFor(() => {
      expect(patchSpy).toHaveBeenCalledWith({ defaultTone: "formal" });
    });
    expect(saveConfigSpy).not.toHaveBeenCalled();
    expect(storedConfig.edgeDock.side).toBe("left");
    expect(storedConfig.edgeDock.yRatio).toBe(0.25);

    // Expand Quick Actions and press Save on an existing word (upsert keeps count = 6).
    await fireEvent.click(screen.getByTestId("compact-mode-btn"));
    expect(screen.getByText("6 saved words")).toBeTruthy();
    await fireEvent.click(screen.getByTestId("capsule-save-btn"));
    await waitFor(() => {
      expect(totalSaved).toBe(6);
    });
    expect(screen.getByText("6 saved words")).toBeTruthy();
  });
});
