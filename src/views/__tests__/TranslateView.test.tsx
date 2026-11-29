import { cleanup, fireEvent, render } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as ipc from "../../lib/ipc";
import type { TranslateRequest, TranslateResponse, WordEntry } from "../../lib/types";
import { StatusNoticeView } from "../StatusNoticeView";
import { TranslateView, detectDirectionFromText } from "../TranslateView";

function createDeferred<T>(): {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason?: unknown) => void;
} {
  let resolveFn!: (value: T) => void;
  let rejectFn!: (reason?: unknown) => void;
  const promise = new Promise<T>((resolve, reject) => {
    resolveFn = resolve;
    rejectFn = reject;
  });
  return { promise, resolve: resolveFn, reject: rejectFn };
}

function mockReducedMotion(matches: boolean): void {
  Object.defineProperty(window, "matchMedia", {
    writable: true,
    configurable: true,
    value: vi.fn().mockImplementation((query: string) => ({
      matches: query === "(prefers-reduced-motion: reduce)" ? matches : false,
      media: query,
      onchange: null,
      addListener: vi.fn(),
      removeListener: vi.fn(),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })),
  });
}

async function flushMicrotasks(): Promise<void> {
  await Promise.resolve();
  await Promise.resolve();
}

describe("TranslateView & StatusNoticeView", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    ipc.resetMockBridgeState();
    mockReducedMotion(false);
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
    vi.useRealTimers();
  });

  it("renders 100% English UI chrome, Raycast split layout, and zero Gliss title or Indonesian labels", () => {
    const { container, getByText, getByPlaceholderText, getByTestId, queryByTestId } = render(() => (
      <TranslateView savedWordCount={6} />
    ));

    expect(getByTestId("header-direction-label").textContent).toBe("English to Indonesian");
    expect(getByText("Tech-Safe")).toBeTruthy();
    expect(getByPlaceholderText("Select text anywhere or type here...")).toBeTruthy();
    expect(getByText("Type on the left to translate.")).toBeTruthy();
    expect(getByText("Copy Translation")).toBeTruthy();
    expect(getByText("Save")).toBeTruthy();

    // Quick Actions starts collapsed by default (Compact Mode)
    const compactBtn = getByTestId("compact-mode-btn");
    expect(compactBtn.getAttribute("aria-pressed")).toBe("true");
    expect(compactBtn.getAttribute("aria-label")).toBe("Show Quick Actions");
    expect(queryByTestId("quick-actions-section")).toBeNull();

    fireEvent.click(compactBtn);
    expect(compactBtn.getAttribute("aria-pressed")).toBe("false");
    expect(getByTestId("quick-actions-section")).toBeTruthy();
    expect(getByText("Quick Actions")).toBeTruthy();
    expect(getByText("Save to Wordbook")).toBeTruthy();
    expect(getByText("Open Wordbook")).toBeTruthy();
    expect(getByText("Swap Languages")).toBeTruthy();

    const fullText = container.textContent ?? "";
    expect(fullText).not.toContain("Gliss");
    expect(fullText).not.toContain("Simpan Kata");
    expect(fullText).not.toContain("Kosakata");
    expect(fullText).not.toContain("Aksi Cepat");
    expect(fullText).not.toContain("Batal");

    const windowRoot = container.querySelector(".raycast-window");
    expect(windowRoot).toBeTruthy();
    expect(windowRoot?.classList.contains("w-full")).toBe(true);
    expect(windowRoot?.classList.contains("h-full")).toBe(true);
    expect(windowRoot?.classList.contains("max-w-[720px]")).toBe(false);

    const headerDragRegion = getByTestId("header-drag-region");
    expect(headerDragRegion.hasAttribute("data-tauri-drag-region")).toBe(true);

    const sourceInput = getByTestId("source-textarea");
    expect(sourceInput.classList.contains("rc-clean-input")).toBe(true);
    expect(sourceInput.getAttribute("spellcheck")).toBe("false");

    const scrollAreas = container.querySelectorAll(".rc-scroll-area");
    expect(scrollAreas.length).toBe(2);
    scrollAreas.forEach((area) => {
      expect(area.classList.contains("flex-1")).toBe(true);
      expect(area.classList.contains("min-h-0")).toBe(true);
      expect(area.classList.contains("max-h-[196px]")).toBe(false);
    });
    expect(scrollAreas[0]?.classList.contains("pr-6")).toBe(true);
    expect(scrollAreas[1]?.classList.contains("pr-6")).toBe(true);

    const targetText = getByTestId("translate-target-text");
    expect(targetText.classList.contains("text-left")).toBe(true);
    expect(targetText.classList.contains("leading-[1.62]")).toBe(true);

    expect(getByTestId("header-tech-safe-btn").classList.contains("hit-44")).toBe(true);
    expect(getByTestId("header-pin-btn").classList.contains("hit-44")).toBe(true);
    expect(compactBtn.classList.contains("hit-44")).toBe(true);
  });

  it("preserves DOM node identity on Tech-Safe switch and updates ARIA/data attributes smoothly", async () => {
    const translateSpy = vi.spyOn(ipc, "translateText");
    const { getByTestId } = render(() => <TranslateView />);

    const switchBtn = getByTestId("header-tech-safe-btn");
    const switchTrack = getByTestId("header-tech-safe-track");

    expect(switchBtn.getAttribute("role")).toBe("switch");
    expect(switchBtn.getAttribute("aria-checked")).toBe("true");
    expect(switchTrack.getAttribute("data-checked")).toBe("true");

    fireEvent.click(switchBtn);
    await flushMicrotasks();

    expect(getByTestId("header-tech-safe-btn")).toBe(switchBtn);
    expect(getByTestId("header-tech-safe-track")).toBe(switchTrack);
    expect(document.contains(switchBtn)).toBe(true);
    expect(document.contains(switchTrack)).toBe(true);
    expect(switchBtn.getAttribute("aria-checked")).toBe("false");
    expect(switchTrack.getAttribute("data-checked")).toBe("false");
    expect(translateSpy).not.toHaveBeenCalled();
  });

  it("synchronizes HeaderBar Pin button with setWindowPinned IPC", async () => {
    const pinSpy = vi.spyOn(ipc, "setWindowPinned").mockResolvedValue();
    const { getByTestId } = render(() => <TranslateView />);

    const pinBtn = getByTestId("header-pin-btn");
    expect(pinBtn.getAttribute("aria-pressed")).toBe("false");

    fireEvent.click(pinBtn);
    await flushMicrotasks();
    expect(pinBtn.getAttribute("aria-pressed")).toBe("true");
    expect(pinSpy).toHaveBeenCalledWith(true);

    fireEvent.click(pinBtn);
    await flushMicrotasks();
    expect(pinBtn.getAttribute("aria-pressed")).toBe("false");
    expect(pinSpy).toHaveBeenCalledWith(false);
  });

  it("supports controlled pinned and onPinnedChange props without duplicate IPC calls", async () => {
    const pinSpy = vi.spyOn(ipc, "setWindowPinned").mockResolvedValue();
    const onPinnedChange = vi.fn();
    const { getByTestId } = render(() => (
      <TranslateView pinned={true} onPinnedChange={onPinnedChange} />
    ));

    const pinBtn = getByTestId("header-pin-btn");
    expect(pinBtn.getAttribute("aria-pressed")).toBe("true");

    fireEvent.click(pinBtn);
    await flushMicrotasks();
    expect(onPinnedChange).toHaveBeenCalledWith(false);
    expect(pinSpy).not.toHaveBeenCalled();
  });

  it("swaps languages with 180deg rotation, 135ms crossfade, Casual/Formal drawer on id-en, and locks directionLockedByUser", async () => {
    const translateSpy = vi.spyOn(ipc, "translateText");
    const { getByTestId, getByRole } = render(() => <TranslateView />);

    const swapBtn = getByTestId("center-swap-btn");
    const swapDisc = getByTestId("center-swap-disc");
    const toneDrawer = getByTestId("tone-drawer");
    const textarea = getByTestId("source-textarea") as HTMLTextAreaElement;

    expect(toneDrawer.getAttribute("data-open")).toBe("false");
    expect(swapDisc.style.transform).toBe("rotate(0deg)");

    fireEvent.click(swapBtn);
    expect(swapDisc.style.transform).toBe("rotate(180deg)");

    vi.advanceTimersByTime(135);
    await flushMicrotasks();

    expect(getByTestId("header-direction-label").textContent).toBe("Indonesian to English");
    expect(toneDrawer.getAttribute("data-open")).toBe("true");

    const toneGroup = getByRole("radiogroup", { name: "English tone" });
    expect(toneGroup.getAttribute("data-active-index")).toBe("0");

    const casualRadio = getByRole("radio", { name: "Casual" });
    const formalRadio = getByRole("radio", { name: "Formal" });
    expect(casualRadio.getAttribute("aria-checked")).toBe("true");
    expect(formalRadio.getAttribute("aria-checked")).toBe("false");

    fireEvent.click(formalRadio);
    expect(formalRadio.getAttribute("aria-checked")).toBe("true");
    expect(toneGroup.getAttribute("data-active-index")).toBe("1");

    // Typing strong English text MUST NOT override direction once directionLockedByUser is true
    fireEvent.input(textarea, {
      target: { value: "Ensure every retry handler remains idempotent" },
    });
    vi.advanceTimersByTime(300);
    await flushMicrotasks();

    expect(getByTestId("header-direction-label").textContent).toBe("Indonesian to English");
    expect(translateSpy).toHaveBeenLastCalledWith(
      expect.objectContaining({
        direction: "id-en",
        tone: "formal",
      }),
    );
  });

  it("swaps immediately without setTimeout delay when prefers-reduced-motion is active and supports Alt+S", async () => {
    mockReducedMotion(true);
    const { getByTestId } = render(() => <TranslateView />);

    fireEvent.keyDown(window, { key: "s", altKey: true });
    await flushMicrotasks();

    expect(getByTestId("header-direction-label").textContent).toBe("Indonesian to English");
    expect(getByTestId("tone-drawer").getAttribute("data-open")).toBe("true");
  });

  it("swaps non-empty translated text into source textarea and re-translates in flipped direction", async () => {
    mockReducedMotion(true);
    const translateSpy = vi
      .spyOn(ipc, "translateText")
      .mockResolvedValueOnce({
        reqId: 1,
        translatedText: "Periksa ulang pengaturan koneksi.",
      })
      .mockResolvedValueOnce({
        reqId: 2,
        translatedText: "Double-check the connection settings.",
      });

    const { getByTestId } = render(() => (
      <TranslateView initialText="Check the connection settings again." />
    ));
    await flushMicrotasks();

    const textarea = getByTestId("source-textarea") as HTMLTextAreaElement;
    expect(textarea.value).toBe("Check the connection settings again.");
    expect(getByTestId("translate-target-text").textContent).toBe(
      "Periksa ulang pengaturan koneksi.",
    );

    fireEvent.click(getByTestId("center-swap-btn"));
    await flushMicrotasks();

    expect(getByTestId("header-direction-label").textContent).toBe("Indonesian to English");
    expect(textarea.value).toBe("Periksa ulang pengaturan koneksi.");
    expect(translateSpy).toHaveBeenLastCalledWith(
      expect.objectContaining({
        text: "Periksa ulang pengaturan koneksi.",
        direction: "id-en",
      }),
    );
    expect(getByTestId("translate-target-text").textContent).toBe(
      "Double-check the connection settings.",
    );
  });

  it("auto-detects language only at >= 2 natural words when directionLockedByUser is false", async () => {
    expect(detectDirectionFromText("sudah")).toBeNull();
    expect(detectDirectionFromText("saya sudah perbaiki masalah ini")).toBe("id-en");
    expect(detectDirectionFromText("Ensure every retry handler remains idempotent")).toBe("en-id");

    const { getByTestId } = render(() => <TranslateView />);
    const textarea = getByTestId("source-textarea") as HTMLTextAreaElement;

    fireEvent.input(textarea, { target: { value: "sudah" } });
    expect(getByTestId("header-direction-label").textContent).toBe("English to Indonesian");

    fireEvent.input(textarea, {
      target: { value: "saya sudah perbaiki masalah ini" },
    });
    expect(getByTestId("header-direction-label").textContent).toBe("Indonesian to English");
    expect(getByTestId("tone-drawer").getAttribute("data-open")).toBe("true");
  });

  it("debounces typing at 300ms, drops stale reqId responses, renders shimmer, and cancels via Esc", async () => {
    const d1 = createDeferred<TranslateResponse>();
    const d2 = createDeferred<TranslateResponse>();
    const d3 = createDeferred<TranslateResponse>();

    let callIndex = 0;
    const translateSpy = vi
      .spyOn(ipc, "translateText")
      .mockImplementation((req: TranslateRequest) => {
        callIndex += 1;
        if (callIndex === 1) {
          return d1.promise;
        }
        if (callIndex === 2) {
          return d2.promise;
        }
        return d3.promise.then((res) => ({ ...res, reqId: req.reqId }));
      });
    const cancelSpy = vi.spyOn(ipc, "cancelTranslation").mockResolvedValue();

    const { getByTestId, queryByTestId, getByText } = render(() => <TranslateView />);
    const textarea = getByTestId("source-textarea") as HTMLTextAreaElement;

    fireEvent.input(textarea, { target: { value: "first query" } });
    vi.advanceTimersByTime(280);
    expect(translateSpy).not.toHaveBeenCalled();

    vi.advanceTimersByTime(20);
    expect(translateSpy).toHaveBeenCalledTimes(1);
    expect(translateSpy.mock.calls[0][0].reqId).toBe(1);
    expect(getByTestId("translate-loading-shimmer")).toBeTruthy();
    expect(getByText("Translating text...")).toBeTruthy();
    expect(getByTestId("capsule-cancel-btn")).toBeTruthy();

    // Type again while req 1 is still in flight
    fireEvent.input(textarea, { target: { value: "second query" } });
    vi.advanceTimersByTime(300);
    expect(translateSpy).toHaveBeenCalledTimes(2);
    expect(translateSpy.mock.calls[1][0].reqId).toBe(2);

    // Resolve req 2 first, then stale req 1 late
    d2.resolve({ reqId: 2, translatedText: "Fresh second result" });
    await flushMicrotasks();
    expect(getByTestId("translate-target-text").textContent).toBe("Fresh second result");

    d1.resolve({ reqId: 1, translatedText: "Stale first result" });
    await flushMicrotasks();
    expect(getByTestId("translate-target-text").textContent).toBe("Fresh second result");

    // Trigger req 3 and cancel with Esc while shimmer is active
    fireEvent.input(textarea, { target: { value: "third query" } });
    vi.advanceTimersByTime(300);
    expect(translateSpy).toHaveBeenCalledTimes(3);
    expect(getByTestId("translate-loading-shimmer")).toBeTruthy();

    fireEvent.keyDown(window, { key: "Escape" });
    await flushMicrotasks();
    expect(cancelSpy).toHaveBeenCalledWith(3);
    expect(queryByTestId("translate-loading-shimmer")).toBeNull();

    // Late resolution of cancelled req 3 must be ignored
    d3.resolve({ reqId: 3, translatedText: "Should not appear" });
    await flushMicrotasks();
    expect(getByTestId("translate-target-text").textContent).toBe("Fresh second result");

    // Clearing input via backspace resets placeholder without firing IPC
    fireEvent.input(textarea, { target: { value: "" } });
    vi.advanceTimersByTime(300);
    await flushMicrotasks();
    expect(translateSpy).toHaveBeenCalledTimes(3);
    expect(getByTestId("translate-target-text").textContent).toBe(
      "Type on the left to translate.",
    );
  });

  it("supports sub-selection aware Save [Ctrl+S], 240-char fallback cap, and 1000ms Saved feedback", async () => {
    vi.spyOn(ipc, "translateText").mockResolvedValue({
      reqId: 1,
      translatedText: "Menghasilkan efek yang sama meski diulang.",
      phonetic: "/ˌaɪ.demˈpoʊ.tənt/",
      partOfSpeech: "adjective",
    });

    const savedEntry: WordEntry = {
      id: 201,
      term: "idempotent",
      phonetic: "/ˌaɪ.demˈpoʊ.tənt/",
      pos: "adjective",
      meaning: "Menghasilkan efek yang sama meski diulang.",
      group: "Today",
      dateLabel: "Today",
    };
    const saveSpy = vi.spyOn(ipc, "saveWord").mockResolvedValue(savedEntry);

    const { getByTestId } = render(() => (
      <TranslateView initialText="Retry handlers must remain idempotent always." />
    ));
    await flushMicrotasks();

    const textarea = getByTestId("source-textarea") as HTMLTextAreaElement;
    const start = textarea.value.indexOf("idempotent");
    textarea.setSelectionRange(start, start + "idempotent".length);

    fireEvent.keyDown(window, { key: "s", ctrlKey: true });
    await flushMicrotasks();

    expect(saveSpy).toHaveBeenCalledWith(
      "idempotent",
      "Menghasilkan efek yang sama meski diulang.",
      "/ˌaɪ.demˈpoʊ.tənt/",
      "adjective",
      "en",
      "id",
    );
    expect(getByTestId("capsule-save-label").textContent).toBe("Saved");

    vi.advanceTimersByTime(1000);
    expect(getByTestId("capsule-save-label").textContent).toBe("Save");

    // Without sub-selection, long input is capped cleanly at 240 characters
    const longSource = "a".repeat(265);
    vi.spyOn(ipc, "translateText").mockResolvedValueOnce({
      reqId: 2,
      translatedText: "Long translated meaning",
    });
    fireEvent.input(textarea, { target: { value: longSource } });
    vi.advanceTimersByTime(300);
    await flushMicrotasks();

    textarea.setSelectionRange(0, 0);
    fireEvent.click(getByTestId("capsule-save-btn"));
    await flushMicrotasks();

    const savedTermArg = saveSpy.mock.calls[1][0];
    expect(Array.from(savedTermArg).length).toBe(240);
  });

  it("handles Copy Translation [Enter] 1000ms feedback, Shift+Enter newline safety, focused button safety, Compact Mode, and Wordbook callback", async () => {
    vi.spyOn(ipc, "translateText").mockResolvedValue({
      reqId: 1,
      translatedText: "Hasil terjemahan bersih.",
    });
    const copySpy = vi.spyOn(ipc, "copyCleanText").mockResolvedValue();
    const openWordbookSpy = vi.fn();

    const { getByTestId, queryByTestId } = render(() => (
      <TranslateView initialText="Clean translation result." onOpenWordbook={openWordbookSpy} />
    ));
    await flushMicrotasks();

    const textarea = getByTestId("source-textarea") as HTMLTextAreaElement;
    textarea.focus();

    // Shift+Enter inside textarea must not trigger copy
    fireEvent.keyDown(textarea, { key: "Enter", shiftKey: true });
    await flushMicrotasks();
    expect(copySpy).not.toHaveBeenCalled();

    // Enter inside textarea triggers copy + 1000ms "Copied" feedback
    fireEvent.keyDown(textarea, { key: "Enter", shiftKey: false });
    await flushMicrotasks();
    expect(copySpy).toHaveBeenCalledWith("Hasil terjemahan bersih.");
    expect(getByTestId("capsule-copy-label").textContent).toBe("Copied");

    vi.advanceTimersByTime(1000);
    expect(getByTestId("capsule-copy-label").textContent).toBe("Copy Translation");

    // Enter when focused on a button must not intercept for copy
    const compactBtn = getByTestId("compact-mode-btn");
    compactBtn.focus();
    fireEvent.keyDown(compactBtn, { key: "Enter" });
    await flushMicrotasks();
    expect(copySpy).toHaveBeenCalledTimes(1);

    // Compact Mode starts collapsed and toggles Quick Actions visibility
    expect(compactBtn.getAttribute("aria-pressed")).toBe("true");
    expect(queryByTestId("quick-actions-section")).toBeNull();
    fireEvent.click(compactBtn);
    expect(compactBtn.getAttribute("aria-pressed")).toBe("false");
    expect(getByTestId("quick-actions-section")).toBeTruthy();
    fireEvent.click(compactBtn);
    expect(compactBtn.getAttribute("aria-pressed")).toBe("true");
    expect(queryByTestId("quick-actions-section")).toBeNull();

    // Alt+W invokes onOpenWordbook
    fireEvent.keyDown(window, { key: "w", altKey: true });
    expect(openWordbookSpy).toHaveBeenCalledTimes(1);
  });

  it("renders StatusNoticeView ready and elevated modes with proper ARIA roles and Snap OCR trigger", async () => {
    const startTypingSpy = vi.fn();
    const backSpy = vi.fn();

    const readyRender = render(() => (
      <StatusNoticeView
        mode="ready"
        onStartTyping={startTypingSpy}
        onBackToTranslate={backSpy}
      />
    ));

    expect(readyRender.getByText("Ready to Translate")).toBeTruthy();
    expect(readyRender.getByText("No text selected")).toBeTruthy();
    expect(readyRender.getByText("Start Typing (ID to EN)")).toBeTruthy();

    fireEvent.click(readyRender.getByTestId("capsule-primary-btn"));
    expect(startTypingSpy).toHaveBeenCalledWith("id-en");

    readyRender.unmount();

    const ocrSpy = vi
      .spyOn(ipc, "triggerSnapOcr")
      .mockResolvedValue("Captured from elevated window");
    const ocrResultSpy = vi.fn();

    const elevatedRender = render(() => (
      <StatusNoticeView
        mode="elevated"
        onSnapOcrResult={ocrResultSpy}
        onBackToTranslate={backSpy}
      />
    ));

    expect(elevatedRender.getByText("Elevated Window Notice")).toBeTruthy();
    const alertCard = elevatedRender.getByRole("alert");
    expect(alertCard.textContent).toContain(
      "Selection capture is restricted on Administrator windows",
    );
    expect(elevatedRender.getByText("Snap OCR")).toBeTruthy();
    const primaryBtn = elevatedRender.getByTestId("capsule-primary-btn");
    expect(primaryBtn.textContent).toContain("Alt+Shift+Q");
    expect(elevatedRender.getAllByText("Alt+Shift+Q").length).toBe(2);

    fireEvent.click(primaryBtn);
    await flushMicrotasks();
    expect(ocrSpy).toHaveBeenCalledTimes(1);
    expect(ocrResultSpy).toHaveBeenCalledWith("Captured from elevated window");
  });

  it("keeps symmetrical 2-column split card, container-query hooks, and compact padding classes across all widths", () => {
    const { container, getByTestId } = render(() => <TranslateView savedWordCount={4} />);

    const splitPane = container.querySelector(".raycast-split-pane");
    expect(splitPane).toBeTruthy();
    expect(splitPane?.classList.contains("min-h-[168px]")).toBe(true);

    const grid = splitPane?.querySelector(".grid");
    expect(grid).toBeTruthy();
    expect(grid?.classList.contains("grid-cols-2")).toBe(true);
    expect(grid?.classList.contains("grid-cols-1")).toBe(false);

    const verticalDividers = grid?.querySelectorAll("span[aria-hidden='true']");
    expect(verticalDividers?.length).toBe(2);
    verticalDividers?.forEach((divider) => {
      expect(divider.classList.contains("block")).toBe(true);
      expect(divider.classList.contains("hidden")).toBe(false);
    });

    const panes = grid?.querySelectorAll(".rc-pane-pad");
    expect(panes?.length).toBe(2);
    expect(panes?.[0]?.classList.contains("pr-7")).toBe(true);
    expect(panes?.[0]?.classList.contains("relative")).toBe(true);
    expect(panes?.[0]?.classList.contains("min-w-0")).toBe(true);
    expect(panes?.[1]?.classList.contains("pl-7")).toBe(true);
    expect(panes?.[1]?.classList.contains("min-w-0")).toBe(true);

    fireEvent.click(getByTestId("compact-mode-btn"));
    const quickActions = getByTestId("quick-actions-section");
    expect(quickActions.classList.contains("rc-quick-actions-wrap")).toBe(true);
    const subtitles = quickActions.querySelectorAll(".rc-row-subtitle");
    expect(subtitles.length).toBe(3);

    expect(getByTestId("header-drag-region").classList.contains("rc-header-pad")).toBe(true);
    expect(getByTestId("header-drag-region").classList.contains("rc-drag-region")).toBe(true);
    expect(container.querySelector(".rc-footer-pad")).toBeTruthy();

    const compactTooltip = getByTestId("compact-mode-btn").querySelector(".rc-tooltip");
    expect(compactTooltip?.classList.contains("rc-tooltip-start")).toBe(true);

    const settingsRender = render(() => (
      <TranslateView onOpenSettings={() => {}} onMinimizeToDock={() => {}} />
    ));
    const settingsSvg = settingsRender.getByTestId("bottom-settings-btn").querySelector("svg");
    expect(settingsSvg?.getAttribute("viewBox")).toBe("0 0 24 24");
    expect(settingsSvg?.querySelectorAll("path").length).toBe(2);

    const dockBtn = settingsRender.getByTestId("bottom-dock-btn");
    expect(dockBtn.getAttribute("aria-label")).toBe("Hide window to Edge Dock");
    expect(dockBtn.querySelector(".rc-tooltip")?.textContent?.trim()).toBe("Hide Window");
    const dockSvg = dockBtn.querySelector("svg");
    expect(dockSvg?.getAttribute("viewBox")).toBe("0 0 16 16");
    expect(dockSvg?.querySelectorAll("rect").length).toBe(0);
    expect(dockSvg?.querySelectorAll("path").length).toBe(1);
    expect(dockSvg?.querySelector("path")?.getAttribute("d")).toBe("M3.25 8h9.5");
    settingsRender.unmount();
  });

  it("syncs compact mode with setWindowCompactMode IPC and ResizeObserver height <= 455px", async () => {
    const originalResizeObserver = globalThis.ResizeObserver;
    let windowObserverCallback: ResizeObserverCallback | undefined;
    const windowDisconnectMock = vi.fn();

    class MockResizeObserver {
      private cb: ResizeObserverCallback;
      private isWindowObserver = false;
      constructor(cb: ResizeObserverCallback) {
        this.cb = cb;
      }
      observe = vi.fn((target: Element) => {
        if (target.classList.contains("raycast-window")) {
          this.isWindowObserver = true;
          windowObserverCallback = this.cb;
        }
      });
      unobserve = vi.fn();
      disconnect = vi.fn(() => {
        if (this.isWindowObserver) {
          windowDisconnectMock();
        }
      });
    }

    Object.defineProperty(globalThis, "ResizeObserver", {
      value: MockResizeObserver,
      configurable: true,
      writable: true,
    });

    try {
      const compactSpy = vi.spyOn(ipc, "setWindowCompactMode").mockResolvedValue();
      const { getByTestId, queryByTestId, unmount } = render(() => <TranslateView />);

      const compactBtn = getByTestId("compact-mode-btn");
      expect(compactBtn.getAttribute("aria-pressed")).toBe("true");
      expect(queryByTestId("quick-actions-section")).toBeNull();
      expect(windowObserverCallback).toBeDefined();

      // Expand Quick Actions first (compact = false).
      fireEvent.click(compactBtn);
      await flushMicrotasks();
      expect(compactSpy).toHaveBeenCalledWith(false);
      expect(compactBtn.getAttribute("aria-pressed")).toBe("false");
      expect(getByTestId("quick-actions-section")).toBeTruthy();

      // Simulate native window resized shorter than 455px -> button reflects Show Quick Actions.
      windowObserverCallback?.(
        [
          {
            contentRect: { height: 420 } as DOMRectReadOnly,
          } as ResizeObserverEntry,
        ],
        {} as ResizeObserver,
      );

      expect(compactBtn.getAttribute("aria-pressed")).toBe("true");
      expect(compactBtn.getAttribute("aria-label")).toBe("Show Quick Actions");
      expect(queryByTestId("quick-actions-section")).toBeNull();

      // Clicking "Show Quick Actions" requests native window expansion (compact = false).
      fireEvent.click(compactBtn);
      await flushMicrotasks();
      expect(compactSpy).toHaveBeenCalledWith(false);
      expect(compactBtn.getAttribute("aria-pressed")).toBe("false");
      expect(getByTestId("quick-actions-section")).toBeTruthy();

      // Clicking again requests native window shrink (compact = true).
      fireEvent.click(compactBtn);
      await flushMicrotasks();
      expect(compactSpy).toHaveBeenCalledWith(true);

      unmount();
      expect(windowDisconnectMock).toHaveBeenCalledTimes(1);
    } finally {
      Object.defineProperty(globalThis, "ResizeObserver", {
        value: originalResizeObserver,
        configurable: true,
        writable: true,
      });
    }
  });

  it("auto-detects Indonesian initialText onMount, recognizes expanded technical English markers, and sends directionLocked", async () => {
    expect(
      detectDirectionFromText("None. Existing layout and schema contracts remain fully backwards compatible."),
    ).toBe("en-id");

    const translateSpy = vi.spyOn(ipc, "translateText").mockResolvedValue({
      reqId: 1,
      translatedText: "Please review this issue as soon as possible.",
      detectedDirection: "id-en",
    });

    const { getByTestId } = render(() => (
      <TranslateView initialText="Tolong periksa masalah ini segera ya." />
    ));
    await flushMicrotasks();

    expect(getByTestId("header-direction-label").textContent).toBe("Indonesian to English");
    expect(getByTestId("tone-drawer").getAttribute("title")).toContain("GTX");
    expect(translateSpy).toHaveBeenCalledWith(
      expect.objectContaining({
        direction: "id-en",
        directionLocked: false,
      }),
    );
  });

  it("shows clear-source-btn only when non-empty, cancels in-flight translation, clears both panes and errors, and refocuses source-textarea", async () => {
    const deferred = createDeferred<TranslateResponse>();
    const translateSpy = vi
      .spyOn(ipc, "translateText")
      .mockReturnValueOnce(deferred.promise)
      .mockRejectedValueOnce({ code: "NETWORK", message: "Offline failure" });
    const cancelSpy = vi.spyOn(ipc, "cancelTranslation").mockResolvedValue();

    const { getByTestId, queryByTestId } = render(() => <TranslateView />);
    const textarea = getByTestId("source-textarea") as HTMLTextAreaElement;

    // Hidden when empty
    expect(queryByTestId("clear-source-btn")).toBeNull();

    // Visible immediately on source input
    fireEvent.input(textarea, { target: { value: "pending request text" } });
    const clearBtn = getByTestId("clear-source-btn");
    expect(clearBtn.getAttribute("aria-label")).toBe("Clear text");
    expect(clearBtn.getAttribute("title")).toBe("Clear");
    expect(clearBtn.classList.contains("hit-44")).toBe(true);

    // Fire debounce so request 1 is in-flight
    vi.advanceTimersByTime(300);
    expect(translateSpy).toHaveBeenCalledTimes(1);
    expect(getByTestId("translate-loading-shimmer")).toBeTruthy();

    // Click Clear while in-flight -> cancels req 1, clears panes, refocuses textarea
    fireEvent.click(clearBtn);
    await flushMicrotasks();

    expect(cancelSpy).toHaveBeenCalledWith(1);
    expect(textarea.value).toBe("");
    expect(document.activeElement).toBe(textarea);
    expect(queryByTestId("clear-source-btn")).toBeNull();
    expect(queryByTestId("translate-loading-shimmer")).toBeNull();
    expect(getByTestId("translate-target-text").textContent).toBe(
      "Type on the left to translate.",
    );

    // Late resolution of cancelled req 1 must be ignored
    deferred.resolve({ reqId: 1, translatedText: "Late stale output" });
    await flushMicrotasks();
    expect(getByTestId("translate-target-text").textContent).toBe(
      "Type on the left to translate.",
    );

    // Visible when errorMessage is present and clears error cleanly
    fireEvent.input(textarea, { target: { value: "fail me" } });
    vi.advanceTimersByTime(300);
    await flushMicrotasks();
    expect(getByTestId("translate-inline-error").textContent).toContain("Offline failure");
    expect(getByTestId("translate-retry-btn")).toBeTruthy();
    expect(getByTestId("clear-source-btn")).toBeTruthy();

    fireEvent.click(getByTestId("clear-source-btn"));
    await flushMicrotasks();
    expect(queryByTestId("translate-inline-error")).toBeNull();
    expect(queryByTestId("clear-source-btn")).toBeNull();
    expect(textarea.value).toBe("");
    expect(document.activeElement).toBe(textarea);
  });

  it("renders translate-retry-btn inside translate-inline-error and retries translation on click", async () => {
    const translateSpy = vi
      .spyOn(ipc, "translateText")
      .mockRejectedValueOnce({
        code: "NETWORK",
        message: "Google Translate request timed out after 8s.",
      })
      .mockResolvedValueOnce({
        reqId: 2,
        translatedText: "Berhasil dicoba ulang.",
      });

    const { getByTestId, queryByTestId } = render(() => (
      <TranslateView initialText="Retry this translation" />
    ));
    await flushMicrotasks();

    const inlineError = getByTestId("translate-inline-error");
    expect(inlineError.textContent).toContain("Google Translate request timed out after 8s.");

    const retryBtn = getByTestId("translate-retry-btn");
    expect(retryBtn.classList.contains("rc-pill-btn")).toBe(true);
    expect(retryBtn.textContent?.trim()).toBe("Retry");

    fireEvent.click(retryBtn);
    await flushMicrotasks();

    expect(translateSpy).toHaveBeenCalledTimes(2);
    expect(queryByTestId("translate-inline-error")).toBeNull();
    expect(getByTestId("translate-target-text").textContent).toBe("Berhasil dicoba ulang.");
  });

  it("strips Tech-Safe tokens in detectDirectionFromText and delegates saved count updates to onWordSaved", async () => {
    expect(
      detectDirectionFromText(
        "Tolong cek `retry_handler` di https://api.dev/v1 dengan --manifest-path sebelum deploy_now.",
      ),
    ).toBe("id-en");
    expect(
      detectDirectionFromText("Run `cargo_clippy` --manifest-path=src/Cargo.toml"),
    ).toBeNull();

    const onWordSaved = vi.fn();
    vi.spyOn(ipc, "saveWord").mockResolvedValue({
      id: 1,
      term: "hello",
      phonetic: "",
      pos: "",
      meaning: "halo",
      group: "Today",
      dateLabel: "Today",
    });

    const { getByTestId, getByText } = render(() => (
      <TranslateView initialText="hello" savedWordCount={4} onWordSaved={onWordSaved} />
    ));
    await flushMicrotasks();

    fireEvent.click(getByTestId("compact-mode-btn"));
    expect(getByText("4 saved words")).toBeTruthy();

    fireEvent.click(getByTestId("capsule-save-btn"));
    await flushMicrotasks();
    expect(onWordSaved).toHaveBeenCalledTimes(1);
    expect(getByText("4 saved words")).toBeTruthy();
  });

  it("opens LanguagePickerPopover, translates Japanese -> Indonesian, supports dir=auto and language-aware TTS", async () => {
    const spokenUtterances: Array<{ text: string; lang: string }> = [];
    const speakMock = vi.fn((u: { text?: string; lang?: string }) => {
      spokenUtterances.push({ text: u.text ?? "", lang: u.lang ?? "" });
    });
    Object.defineProperty(window, "speechSynthesis", {
      value: { speak: speakMock, cancel: vi.fn() },
      configurable: true,
    });
    vi.stubGlobal(
      "SpeechSynthesisUtterance",
      class MockUtterance {
        text: string;
        lang = "";
        constructor(text: string) {
          this.text = text;
        }
      },
    );

    const translateSpy = vi.spyOn(ipc, "translateText").mockImplementation(async (req) => ({
      reqId: req.reqId,
      translatedText:
        req.targetLang === "ar"
          ? "مرحبا"
          : req.targetLang === "en"
            ? "Good morning"
            : "Selamat pagi",
      detectedSourceLang: req.sourceLang === "auto" ? "ja" : req.sourceLang,
      effectiveTargetLang: req.targetLang,
    }));
    const saveSpy = vi.spyOn(ipc, "saveWord");

    const { getByTestId, queryByTestId } = render(() => (
      <TranslateView initialText="おはようございます" />
    ));
    await flushMicrotasks();

    // Auto-detect surfaces detected language badge and language-aware header
    expect(getByTestId("src-lang-pill-btn").textContent).toContain("Japanese (Auto)");
    expect(getByTestId("header-direction-label").textContent).toBe("Japanese to Indonesian");

    // Source input and target output carry dir="auto"
    expect(getByTestId("source-textarea").getAttribute("dir")).toBe("auto");
    expect(getByTestId("translate-target-text").getAttribute("dir")).toBe("auto");

    // Clicking target pill opens searchable popover & selecting Japanese sets TTS to ja-JP
    fireEvent.click(getByTestId("tgt-lang-pill-btn"));
    expect(getByTestId("lang-picker-popover-target")).toBeTruthy();

    const searchInput = getByTestId("lang-picker-search") as HTMLInputElement;
    fireEvent.input(searchInput, { target: { value: "arabic" } });
    fireEvent.keyDown(searchInput, { key: "Enter" });
    await flushMicrotasks();

    expect(queryByTestId("lang-picker-popover-target")).toBeNull();
    expect(getByTestId("tgt-lang-pill-btn").textContent).toContain("Arabic");
    expect(translateSpy).toHaveBeenLastCalledWith(
      expect.objectContaining({ targetLang: "ar" }),
    );

    fireEvent.click(getByTestId("speak-target-btn"));
    expect(spokenUtterances.at(-1)).toEqual({ text: "مرحبا", lang: "ar-SA" });

    // Switch target to English -> Casual/Formal tone drawer opens even for Japanese -> English
    fireEvent.click(getByTestId("tgt-lang-pill-btn"));
    fireEvent.click(getByTestId("lang-option-en"));
    await flushMicrotasks();
    expect(getByTestId("tone-drawer").getAttribute("data-open")).toBe("true");

    // Save word passes detected source & target language pair
    fireEvent.click(getByTestId("capsule-save-btn"));
    await flushMicrotasks();
    expect(saveSpy).toHaveBeenCalledWith(
      "おはようございます",
      "Good morning",
      undefined,
      undefined,
      "ja",
      "en",
    );

    // LanguagePickerPopover is never clipped by split-pane containers and clamps to compact 680x340 viewport
    const splitPane = document.querySelector(".raycast-split-pane");
    const leftPane = document.querySelector(".rc-pane-left");
    const rightPane = document.querySelector(".rc-pane-right");
    expect(splitPane?.classList.contains("overflow-hidden")).toBe(false);
    expect(leftPane?.classList.contains("overflow-hidden")).toBe(false);
    expect(rightPane?.classList.contains("overflow-hidden")).toBe(false);

    const origInnerWidth = window.innerWidth;
    const origInnerHeight = window.innerHeight;
    Object.defineProperty(window, "innerWidth", { value: 680, configurable: true });
    Object.defineProperty(window, "innerHeight", { value: 340, configurable: true });
    const srcPillBtn = getByTestId("src-lang-pill-btn");
    vi.spyOn(srcPillBtn, "getBoundingClientRect").mockReturnValue({
      top: 244,
      bottom: 268,
      left: 120,
      right: 216,
      width: 96,
      height: 24,
      x: 120,
      y: 244,
      toJSON: () => ({}),
    });

    fireEvent.click(srcPillBtn);
    const srcPopover = getByTestId("lang-picker-popover-source");
    expect(srcPopover.style.position).toBe("fixed");
    const clampedMaxHeight = Number.parseInt(srcPopover.style.maxHeight, 10);
    expect(clampedMaxHeight).toBeLessThanOrEqual(230);
    expect(clampedMaxHeight).toBeGreaterThanOrEqual(150);

    Object.defineProperty(window, "innerWidth", { value: origInnerWidth, configurable: true });
    Object.defineProperty(window, "innerHeight", { value: origInnerHeight, configurable: true });
  });

  it("renders collapsible Lexicon strip, copies synonym chips, and omits exampleSentence on sub-selection save", async () => {
    vi.spyOn(ipc, "translateText").mockImplementation(async (req) => ({
      reqId: req.reqId,
      translatedText: "peringatan",
      detectedDirection: "en-id",
      detectedSourceLang: "en",
      effectiveTargetLang: "id",
      phonetic: "/ˈkæv.i.æt/",
      partOfSpeech: "noun",
      lexicon: {
        romanization: "/ˈkæv.i.æt/",
        definition: "A warning or proviso of specific stipulations.",
        synonyms: ["warning", "caution"],
        example: "He added a caveat to the agreement.",
      },
    }));
    const copySpy = vi.spyOn(ipc, "copyCleanText");
    const saveSpy = vi.spyOn(ipc, "saveWord");

    const { getByTestId, getAllByTestId } = render(() => (
      <TranslateView initialText="caveat" />
    ));
    await flushMicrotasks();

    // Lexicon renders inline without requiring a toggle button
    expect(getByTestId("lexicon-strip")).toBeTruthy();
    expect(getByTestId("lexicon-romanization").textContent).toBe("/ˈkæv.i.æt/");
    expect(getByTestId("lexicon-body")).toBeTruthy();
    expect(getByTestId("lexicon-definition").textContent).toContain("proviso");
    expect(getByTestId("lexicon-example").textContent).toBe(
      "He added a caveat to the agreement.",
    );

    const chips = getAllByTestId("lexicon-synonym-chip");
    expect(chips.map((c) => c.textContent)).toEqual(["warning", "caution"]);
    fireEvent.click(chips[1]);
    await flushMicrotasks();
    expect(copySpy).toHaveBeenCalledWith("caution");

    // Full-word save includes exampleSentence
    fireEvent.click(getByTestId("capsule-save-btn"));
    await flushMicrotasks();
    expect(saveSpy).toHaveBeenLastCalledWith(
      "caveat",
      "peringatan",
      "/ˈkæv.i.æt/",
      "noun",
      "en",
      "id",
      "He added a caveat to the agreement.",
    );

    // Sub-selection save omits exampleSentence (stays 6 arguments)
    const textarea = getByTestId("source-textarea") as HTMLTextAreaElement;
    textarea.selectionStart = 0;
    textarea.selectionEnd = 4;
    fireEvent.click(getByTestId("capsule-save-btn"));
    await flushMicrotasks();
    expect(saveSpy).toHaveBeenLastCalledWith(
      "cave",
      "peringatan",
      "/ˈkæv.i.æt/",
      "noun",
      "en",
      "id",
    );
  });

  it("inspects clicked word inline without disturbing main text or cancelling Escape isolation, and saves inspected word", async () => {
    vi.spyOn(ipc, "translateText").mockImplementation(async (req) => ({
      reqId: req.reqId,
      translatedText: "Halo dunia besar.",
      detectedDirection: "en-id",
      detectedSourceLang: "en",
      effectiveTargetLang: "id",
    }));
    const inspectSpy = vi.spyOn(ipc, "inspectWord").mockResolvedValue({
      word: "dunia",
      translatedText: "world",
      phonetic: "/du.ni.a/",
      partOfSpeech: "noun",
      detectedSourceLang: "id",
      effectiveTargetLang: "en",
    });
    const saveSpy = vi.spyOn(ipc, "saveWord");

    const { getByTestId, queryByTestId } = render(() => (
      <TranslateView initialText="Hello big world." />
    ));
    await flushMicrotasks();

    const targetEl = getByTestId("translate-target-text");
    const textNode = targetEl.firstChild as Text;
    expect(textNode).toBeTruthy();

    // Select word `"dunia"` inside target text (mirrors browser Double-Click selection)
    const range = document.createRange();
    range.setStart(textNode, 5);
    range.setEnd(textNode, 10);
    const sel = window.getSelection();
    sel?.removeAllRanges();
    sel?.addRange(range);

    fireEvent.dblClick(targetEl);
    await flushMicrotasks();

    expect(inspectSpy).toHaveBeenCalledWith("dunia", "id", "en");
    expect(getByTestId("word-inspect-popover")).toBeTruthy();
    expect(getByTestId("inspect-word-term").textContent).toBe("dunia");
    expect(getByTestId("inspect-word-meaning").textContent).toBe("world");
    expect(targetEl.textContent).toBe("Halo dunia besar.");

    // Save Word from popover persists the inspected word
    fireEvent.click(getByTestId("inspect-save-word-btn"));
    await flushMicrotasks();
    expect(saveSpy).toHaveBeenCalledWith(
      "dunia",
      "world",
      "/du.ni.a/",
      "noun",
      "id",
      "en",
    );

    // Escape closes ONLY the inspect popover without clearing source/target text
    fireEvent.keyDown(window, { key: "Escape" });
    expect(queryByTestId("word-inspect-popover")).toBeNull();
    expect(targetEl.textContent).toBe("Halo dunia besar.");
  });
});
