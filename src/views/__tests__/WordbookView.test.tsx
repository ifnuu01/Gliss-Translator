import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as ipc from "../../lib/ipc";
import { createDefaultConfig } from "../../lib/types";
import { SettingsView } from "../SettingsView";
import { WordbookView } from "../WordbookView";

describe("WordbookView", () => {
  beforeEach(() => {
    ipc.resetMockBridgeState();
    vi.restoreAllMocks();
  });

  afterEach(() => {
    vi.useRealTimers();
    cleanup();
  });

  it("auto-focuses #wb-search-input on mount and renders chronological groups with always-visible meanings", async () => {
    const onBack = vi.fn();
    render(() => <WordbookView onBack={onBack} />);

    const searchInput = screen.getByPlaceholderText("Search saved words...");
    expect(searchInput.id).toBe("wb-search-input");
    expect(document.activeElement).toBe(searchInput);
    expect(searchInput.classList.contains("rc-clean-input")).toBe(true);
    expect(searchInput.parentElement?.classList.contains("rc-search-bar")).toBe(true);

    const wordbookRoot = screen.getByLabelText("Wordbook");
    expect(wordbookRoot.classList.contains("w-full")).toBe(true);
    expect(wordbookRoot.classList.contains("h-full")).toBe(true);
    expect(wordbookRoot.classList.contains("max-w-[700px]")).toBe(false);
    expect(
      screen.getByTestId("wordbook-drag-region").hasAttribute("data-tauri-drag-region"),
    ).toBe(true);
    const rowsContainer = document.getElementById("wb-rows-container");
    expect(rowsContainer?.classList.contains("flex-1")).toBe(true);
    expect(rowsContainer?.classList.contains("min-h-0")).toBe(true);

    await waitFor(() => {
      expect(screen.getByText("idempotent")).toBeTruthy();
    });

    expect(screen.getByTestId("wb-count-badge").textContent).toBe("6");
    expect(screen.getByText("Today", { selector: "div" })).toBeTruthy();
    expect(screen.getByText("Yesterday")).toBeTruthy();
    expect(screen.getByText("Earlier")).toBeTruthy();

    // Meanings are rendered directly with no expand/collapse meaning buttons
    expect(
      screen.getByText(
        "Menghasilkan efek akhir yang sama meski dieksekusi berulang kali.",
      ),
    ).toBeTruthy();
    expect(screen.queryByText(/Lihat Arti|Show Meaning/i)).toBeNull();
    expect(screen.queryByText(/VS Code|Chrome/i)).toBeNull();
  });

  it("debounces search input by 120ms and filters wordbook entries", async () => {
    vi.useFakeTimers();
    const querySpy = vi.spyOn(ipc, "queryWordbook");
    const onBack = vi.fn();

    render(() => <WordbookView onBack={onBack} />);
    await vi.advanceTimersByTimeAsync(0);
    expect(querySpy).toHaveBeenCalledTimes(1);

    const searchInput = screen.getByPlaceholderText("Search saved words...");
    fireEvent.input(searchInput, { target: { value: "caveat" } });

    // Not queried yet before 120ms elapses
    await vi.advanceTimersByTimeAsync(119);
    expect(querySpy).toHaveBeenCalledTimes(1);

    // Queried after 120ms debounce
    await vi.advanceTimersByTimeAsync(1);
    expect(querySpy).toHaveBeenCalledTimes(2);
    expect(querySpy).toHaveBeenLastCalledWith("caveat", "all", 25, 0);

    expect(screen.getByText("caveat")).toBeTruthy();
    expect(screen.queryByText("idempotent")).toBeNull();
  });

  it("toggles between All and Today filters via GlidingSegmented", async () => {
    const querySpy = vi.spyOn(ipc, "queryWordbook");
    render(() => <WordbookView onBack={vi.fn()} />);

    await waitFor(() => {
      expect(screen.getByText("concurrency")).toBeTruthy();
    });

    const todayRadio = screen.getByRole("radio", { name: "Today" });
    fireEvent.click(todayRadio);

    await waitFor(() => {
      expect(querySpy).toHaveBeenLastCalledWith("", "today", 25, 0);
      expect(screen.queryByText("concurrency")).toBeNull();
    });

    expect(screen.getByText("idempotent")).toBeTruthy();
    expect(screen.getByText("ephemeral")).toBeTruthy();

    const allRadio = screen.getByRole("radio", { name: "All" });
    fireEvent.click(allRadio);

    await waitFor(() => {
      expect(screen.getByText("concurrency")).toBeTruthy();
    });
  });

  it("renders calm 'No matching words' state and resets cleanly via 'Show All Words'", async () => {
    vi.useFakeTimers();
    render(() => <WordbookView onBack={vi.fn()} />);
    await vi.advanceTimersByTimeAsync(0);

    const searchInput = screen.getByPlaceholderText(
      "Search saved words...",
    ) as HTMLInputElement;
    fireEvent.input(searchInput, { target: { value: "zzzz-nonexistent" } });
    await vi.advanceTimersByTimeAsync(120);

    expect(screen.getByText("No matching words")).toBeTruthy();
    const resetBtn = screen.getByRole("button", { name: "Show All Words" });
    fireEvent.click(resetBtn);
    await vi.advanceTimersByTimeAsync(0);

    expect(searchInput.value).toBe("");
    expect(document.activeElement).toBe(searchInput);
    expect(screen.getByText("idempotent")).toBeTruthy();
  });

  it("navigates rows with ArrowDown and ArrowUp from both search input and list container", async () => {
    render(() => <WordbookView onBack={vi.fn()} />);

    await waitFor(() => {
      expect(screen.getByText("idempotent")).toBeTruthy();
    });

    const rows = Array.from(
      document.querySelectorAll<HTMLDivElement>(".wb-item-row"),
    );
    expect(rows.length).toBe(6);

    const scrollSpy = vi.fn();
    for (const row of rows) {
      row.scrollIntoView = scrollSpy;
    }

    expect(rows[0].getAttribute("data-selected")).toBe("true");

    const searchInput = screen.getByPlaceholderText("Search saved words...");
    fireEvent.keyDown(searchInput, { key: "ArrowDown" });
    expect(rows[1].getAttribute("data-selected")).toBe("true");
    expect(scrollSpy).toHaveBeenCalledWith({ block: "nearest" });

    const listContainer = screen.getByRole("region", {
      name: "Saved vocabulary list",
    });
    fireEvent.keyDown(listContainer, { key: "ArrowDown" });
    expect(rows[2].getAttribute("data-selected")).toBe("true");

    fireEvent.keyDown(listContainer, { key: "ArrowUp" });
    expect(rows[1].getAttribute("data-selected")).toBe("true");
  });

  it("opens confirmation modal before single-word delete, supports Cancel and Esc-only close, and deletes on confirm", async () => {
    const deleteSpy = vi.spyOn(ipc, "deleteWord");
    const onBack = vi.fn();
    render(() => <WordbookView onBack={onBack} />);

    await waitFor(() => {
      expect(screen.getByText("caveat")).toBeTruthy();
    });

    const deleteBtn = screen.getByRole("button", { name: "Delete caveat" });
    fireEvent.click(deleteBtn);

    // Confirmation modal opens without calling deleteWord yet.
    const modal = screen.getByTestId("wb-delete-confirm-modal");
    expect(modal.getAttribute("role")).toBe("alertdialog");
    expect(modal.getAttribute("aria-modal")).toBe("true");
    expect(modal.textContent).toContain("Delete word?");
    expect(modal.textContent).toContain("caveat");
    expect(deleteSpy).not.toHaveBeenCalled();

    // Cancel closes modal without deleting.
    fireEvent.click(screen.getByTestId("wb-cancel-delete-btn"));
    expect(screen.queryByTestId("wb-delete-confirm-modal")).toBeNull();
    expect(deleteSpy).not.toHaveBeenCalled();

    // Re-open and press Escape: closes ONLY modal without exiting Wordbook!
    fireEvent.click(deleteBtn);
    expect(screen.getByTestId("wb-delete-confirm-modal")).toBeTruthy();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByTestId("wb-delete-confirm-modal")).toBeNull();
    expect(onBack).not.toHaveBeenCalled();
    expect(deleteSpy).not.toHaveBeenCalled();

    // Confirm delete executes deleteWord and refreshes list.
    fireEvent.click(deleteBtn);
    fireEvent.click(screen.getByTestId("wb-confirm-delete-btn"));

    await waitFor(() => {
      expect(deleteSpy).toHaveBeenCalledWith(103);
      expect(screen.queryByText("caveat")).toBeNull();
    });

    expect(screen.getByTestId("wb-count-badge").textContent).toBe("5");
  });

  it("supports bulk selection mode, Select All / Clear, confirmation modal, and transactional bulk delete", async () => {
    const bulkSpy = vi.spyOn(ipc, "bulkDeleteWords");
    const onBack = vi.fn();
    render(() => <WordbookView onBack={onBack} />);

    await waitFor(() => {
      expect(screen.getByText("idempotent")).toBeTruthy();
    });

    // Enter select mode.
    const selectModeBtn = screen.getByTestId("wb-select-mode-btn");
    fireEvent.click(selectModeBtn);

    expect(screen.getByTestId("wb-bulk-action-bar")).toBeTruthy();
    const bulkDeleteBtn = screen.getByTestId("wb-bulk-delete-btn") as HTMLButtonElement;
    expect(bulkDeleteBtn.disabled).toBe(true);

    // Select All selects all 6 visible rows; Clear resets selection.
    fireEvent.click(screen.getByTestId("wb-select-all-btn"));
    expect(screen.getByTestId("wb-selected-count").textContent).toBe("6 selected");
    expect(bulkDeleteBtn.disabled).toBe(false);

    fireEvent.click(screen.getByTestId("wb-clear-selection-btn"));
    expect(screen.getByTestId("wb-selected-count").textContent).toBe("0 selected");
    expect(bulkDeleteBtn.disabled).toBe(true);

    // Select two specific rows via checkboxes.
    fireEvent.click(screen.getByTestId("wb-select-row-101"));
    fireEvent.click(screen.getByTestId("wb-select-row-102"));
    expect(screen.getByTestId("wb-selected-count").textContent).toBe("2 selected");

    // Click Delete Selected -> opens confirmation modal.
    fireEvent.click(bulkDeleteBtn);
    const modal = screen.getByTestId("wb-delete-confirm-modal");
    expect(modal.textContent).toContain("Delete 2 words?");
    expect(bulkSpy).not.toHaveBeenCalled();

    // Confirm bulk delete.
    fireEvent.click(screen.getByTestId("wb-confirm-delete-btn"));

    await waitFor(() => {
      expect(bulkSpy).toHaveBeenCalledWith(expect.arrayContaining([101, 102]));
      expect(screen.queryByText("idempotent")).toBeNull();
      expect(screen.queryByText("ephemeral")).toBeNull();
    });

    expect(screen.getByTestId("wb-count-badge").textContent).toBe("4");
    expect(screen.queryByTestId("wb-bulk-action-bar")).toBeNull();
  });

  it("guards speechSynthesis safely when absent and speaks when available", async () => {
    const originalSpeech = window.speechSynthesis;
    const originalUtterance = globalThis.SpeechSynthesisUtterance;

    try {
      Object.defineProperty(window, "speechSynthesis", {
        value: undefined,
        configurable: true,
        writable: true,
      });

      render(() => <WordbookView onBack={vi.fn()} />);

      await waitFor(() => {
        expect(screen.getByText("idempotent")).toBeTruthy();
      });

      const speakBtn = screen.getByRole("button", {
        name: "Pronounce idempotent",
      });
      expect(() => fireEvent.click(speakBtn)).not.toThrow();

      const speakMock = vi.fn();
      const cancelMock = vi.fn();
      class MockUtterance {
        text: string;
        lang = "";
        constructor(text: string) {
          this.text = text;
        }
      }

      Object.defineProperty(window, "speechSynthesis", {
        value: { speak: speakMock, cancel: cancelMock },
        configurable: true,
        writable: true,
      });
      Object.defineProperty(globalThis, "SpeechSynthesisUtterance", {
        value: MockUtterance,
        configurable: true,
        writable: true,
      });

      fireEvent.click(speakBtn);
      expect(cancelMock).toHaveBeenCalledTimes(1);
      expect(speakMock).toHaveBeenCalledTimes(1);
      const spokenUtterance = speakMock.mock.calls[0]?.[0] as MockUtterance;
      expect(spokenUtterance.text).toBe("idempotent");
      expect(spokenUtterance.lang).toBe("en-US");
    } finally {
      Object.defineProperty(window, "speechSynthesis", {
        value: originalSpeech,
        configurable: true,
        writable: true,
      });
      Object.defineProperty(globalThis, "SpeechSynthesisUtterance", {
        value: originalUtterance,
        configurable: true,
        writable: true,
      });
    }
  });

  it("returns to Translate via Escape key and Back to Translate button", async () => {
    const onBack = vi.fn();
    render(() => <WordbookView onBack={onBack} />);

    await waitFor(() => {
      expect(screen.getByText("idempotent")).toBeTruthy();
    });

    fireEvent.keyDown(window, { key: "Escape" });
    expect(onBack).toHaveBeenCalledTimes(1);

    const footerBack = document.getElementById("wb-back-btn");
    expect(footerBack).toBeTruthy();
    fireEvent.click(footerBack as HTMLButtonElement);
    expect(onBack).toHaveBeenCalledTimes(2);
  });

  it("streams 60 words via 25-item infinite scroll with skeletons, zero pagination buttons, and below-fold wb-row-deferred", async () => {
    for (let i = 1; i <= 54; i += 1) {
      await ipc.saveWord(`infinite-word-${String(i).padStart(2, "0")}`, `meaning-${i}`);
    }

    const realQuery = ipc.queryWordbook;
    let resolvePage1: ((val: Awaited<ReturnType<typeof realQuery>>) => void) | undefined;
    let resolvePage2: ((val: Awaited<ReturnType<typeof realQuery>>) => void) | undefined;
    const querySpy = vi
      .spyOn(ipc, "queryWordbook")
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            resolvePage1 = resolve;
          }),
      )
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            resolvePage2 = resolve;
          }),
      )
      .mockImplementation((q, f, l, o) => realQuery(q, f, l, o));

    const originalIo = globalThis.IntersectionObserver;
    let ioCallback: IntersectionObserverCallback | undefined;
    const observeSpy = vi.fn();
    const disconnectSpy = vi.fn();

    class MockIntersectionObserver {
      constructor(cb: IntersectionObserverCallback) {
        ioCallback = cb;
      }
      observe = observeSpy;
      unobserve = vi.fn();
      disconnect = disconnectSpy;
      takeRecords = () => [];
      root = null;
      rootMargin = "";
      thresholds = [0];
    }

    Object.defineProperty(globalThis, "IntersectionObserver", {
      value: MockIntersectionObserver,
      configurable: true,
      writable: true,
    });

    try {
      render(() => <WordbookView onBack={vi.fn()} />);

      // Initial load renders 3-card skeleton while pending
      expect(screen.getByTestId("wb-initial-skeleton")).toBeTruthy();

      const page1Data = await realQuery("", "all", 25, 0);
      resolvePage1?.(page1Data);

      await waitFor(() => {
        expect(screen.queryByTestId("wb-initial-skeleton")).toBeNull();
        expect(document.querySelectorAll(".wb-item-row").length).toBe(25);
      });

      expect(screen.getByTestId("wb-count-badge").textContent).toBe("60");
      expect(screen.getByTestId("wb-scroll-sentinel")).toBeTruthy();
      expect(observeSpy).toHaveBeenCalled();
      expect(screen.queryByRole("button", { name: /Load More|Next|Previous/i })).toBeNull();

      // wb-row-deferred only applied strictly below initial fold (flatIndex >= 10)
      const firstBatchRows = Array.from(document.querySelectorAll<HTMLDivElement>(".wb-item-row"));
      expect(firstBatchRows[0]?.classList.contains("wb-row-deferred")).toBe(false);
      expect(firstBatchRows[9]?.classList.contains("wb-row-deferred")).toBe(false);
      expect(firstBatchRows[10]?.classList.contains("wb-row-deferred")).toBe(true);
      expect(firstBatchRows[24]?.classList.contains("wb-row-deferred")).toBe(true);

      // Trigger IntersectionObserver -> shows bottom infinite skeleton and fetches offset 25
      ioCallback?.(
        [{ isIntersecting: true } as IntersectionObserverEntry],
        {} as IntersectionObserver,
      );

      await waitFor(() => {
        expect(screen.getByTestId("wb-infinite-skeleton")).toBeTruthy();
      });

      const page2Data = await realQuery("", "all", 25, 25);
      resolvePage2?.(page2Data);

      await waitFor(() => {
        expect(screen.queryByTestId("wb-infinite-skeleton")).toBeNull();
        expect(document.querySelectorAll(".wb-item-row").length).toBe(50);
      });

      expect(querySpy).toHaveBeenNthCalledWith(1, "", "all", 25, 0);
      expect(querySpy).toHaveBeenNthCalledWith(2, "", "all", 25, 25);

      // Scroll near bottom triggers final page (offset 50 -> 10 items, total 60, sentinel removed)
      const rowsContainer = document.getElementById("wb-rows-container") as HTMLDivElement;
      Object.defineProperty(rowsContainer, "scrollHeight", { value: 2000, configurable: true });
      Object.defineProperty(rowsContainer, "clientHeight", { value: 400, configurable: true });
      Object.defineProperty(rowsContainer, "scrollTop", {
        value: 1500,
        writable: true,
        configurable: true,
      });

      fireEvent.scroll(rowsContainer);

      await waitFor(() => {
        expect(document.querySelectorAll(".wb-item-row").length).toBe(60);
        expect(screen.queryByTestId("wb-scroll-sentinel")).toBeNull();
      });

      expect(querySpy).toHaveBeenNthCalledWith(3, "", "all", 25, 50);
    } finally {
      Object.defineProperty(globalThis, "IntersectionObserver", {
        value: originalIo,
        configurable: true,
        writable: true,
      });
    }
  });
});

describe("SettingsView", () => {
  beforeEach(() => {
    ipc.resetMockBridgeState();
    document.documentElement.dataset.theme = "dark";
    vi.restoreAllMocks();
  });

  afterEach(() => {
    cleanup();
  });

  it("invokes setEdgeDockState immediately and persists via saveConfig when Edge Dock settings change", async () => {
    const setDockSpy = vi.spyOn(ipc, "setEdgeDockState");
    const saveConfigSpy = vi.spyOn(ipc, "saveConfig");
    const onConfigChange = vi.fn();

    render(() => (
      <SettingsView
        config={createDefaultConfig()}
        onConfigChange={onConfigChange}
        onBack={vi.fn()}
      />
    ));

    const dockLeftRadio = screen.getByRole("radio", { name: "Dock Left" });
    fireEvent.click(dockLeftRadio);

    await waitFor(() => {
      expect(setDockSpy).toHaveBeenCalledWith(
        expect.objectContaining({ side: "left", enabled: true }),
      );
      expect(saveConfigSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          edgeDock: expect.objectContaining({ side: "left" }),
        }),
      );
    });

    const peekSwitch = screen.getByRole("switch", { name: "Idle Edge Peek" });
    fireEvent.click(peekSwitch);

    await waitFor(() => {
      expect(setDockSpy).toHaveBeenLastCalledWith(
        expect.objectContaining({ side: "left", idleEdgePeek: true }),
      );
      expect(saveConfigSpy).toHaveBeenLastCalledWith(
        expect.objectContaining({
          edgeDock: expect.objectContaining({
            side: "left",
            idleEdgePeek: true,
          }),
        }),
      );
    });

    expect(onConfigChange).toHaveBeenCalled();
  });

  it("persists Open at Login, Selection Capsule, and Theme updates cleanly", async () => {
    const saveConfigSpy = vi.spyOn(ipc, "saveConfig");
    const onConfigChange = vi.fn();

    render(() => (
      <SettingsView
        config={createDefaultConfig()}
        onConfigChange={onConfigChange}
        onBack={vi.fn()}
      />
    ));

    const loginSwitch = screen.getByRole("switch", { name: "Open at Login" });
    fireEvent.click(loginSwitch);

    await waitFor(() => {
      expect(saveConfigSpy).toHaveBeenLastCalledWith(
        expect.objectContaining({ openAtLogin: true }),
      );
    });

    const lightThemeRadio = screen.getByRole("radio", {
      name: "Daylight Glass Light",
    });
    fireEvent.click(lightThemeRadio);

    await waitFor(() => {
      expect(document.documentElement.dataset.theme).toBe("light");
      expect(saveConfigSpy).toHaveBeenLastCalledWith(
        expect.objectContaining({ theme: "light" }),
      );
    });

    expect(onConfigChange).toHaveBeenLastCalledWith(
      expect.objectContaining({ theme: "light" }),
    );
  });

  it("masks BYOK API key strictly with type='password' and never logs raw secrets", async () => {
    const saveConfigSpy = vi.spyOn(ipc, "saveConfig");
    const setApiKeySpy = vi.spyOn(ipc, "setApiKey");
    const logSpy = vi.spyOn(console, "log").mockImplementation(() => undefined);
    const infoSpy = vi.spyOn(console, "info").mockImplementation(() => undefined);
    const warnSpy = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const errorSpy = vi.spyOn(console, "error").mockImplementation(() => undefined);

    render(() => <SettingsView onBack={vi.fn()} />);

    const providerSelect = screen.getByLabelText(
      "Translation Engine",
    ) as HTMLSelectElement;
    expect(providerSelect.value).toBe("gtx");
    expect(screen.queryByLabelText("API Key")).toBeNull();

    fireEvent.change(providerSelect, {
      target: { value: "openai-compatible" },
    });

    const apiKeyInput = (await screen.findByLabelText(
      "API Key",
    )) as HTMLInputElement;
    expect(apiKeyInput.type).toBe("password");

    const secretKey = "sk-test-secret-never-log-991";
    fireEvent.input(apiKeyInput, { target: { value: secretKey } });
    fireEvent.click(screen.getByTestId("settings-api-key-save-btn"));

    await waitFor(() => {
      expect(setApiKeySpy).toHaveBeenCalledWith(secretKey);
      expect(screen.getByTestId("settings-api-key-status").textContent).toBe(
        "Saved in Windows Credential Manager",
      );
      expect(apiKeyInput.value).toBe("");
    });

    // Provider switch persisted via saveConfig must never carry plaintext apiKey.
    expect(saveConfigSpy).toHaveBeenLastCalledWith(
      expect.objectContaining({
        aiProvider: expect.objectContaining({
          provider: "openai-compatible",
          apiKey: "",
        }),
      }),
    );

    const allLogs = [
      ...logSpy.mock.calls,
      ...infoSpy.mock.calls,
      ...warnSpy.mock.calls,
      ...errorSpy.mock.calls,
    ].flat();
    for (const arg of allLogs) {
      expect(String(arg)).not.toContain(secretKey);
    }
  });

  it("returns to Translate via Escape key and Back to Translate button", () => {
    const onBack = vi.fn();
    render(() => <SettingsView onBack={onBack} />);

    const settingsRoot = screen.getByLabelText("Settings");
    expect(settingsRoot.classList.contains("w-full")).toBe(true);
    expect(settingsRoot.classList.contains("h-full")).toBe(true);
    expect(settingsRoot.classList.contains("max-w-[700px]")).toBe(false);
    expect(
      screen.getByTestId("settings-drag-region").hasAttribute("data-tauri-drag-region"),
    ).toBe(true);
    expect(screen.queryByText("Raycast Monochrome")).toBeNull();
    const settingsScroll = document.getElementById("settings-scroll-area");
    expect(settingsScroll?.classList.contains("flex-1")).toBe(true);
    expect(settingsScroll?.classList.contains("min-h-0")).toBe(true);

    fireEvent.keyDown(window, { key: "Escape" });
    expect(onBack).toHaveBeenCalledTimes(1);

    const footerBack = document.getElementById("settings-back-btn");
    expect(footerBack).toBeTruthy();
    fireEvent.click(footerBack as HTMLButtonElement);
    expect(onBack).toHaveBeenCalledTimes(2);
  });

  it("validates shortcuts, rejects bare or duplicate bindings, and records modifier key combinations", async () => {
    const saveConfigSpy = vi.spyOn(ipc, "saveConfig");
    render(() => <SettingsView config={createDefaultConfig()} onBack={vi.fn()} />);

    const openWbInput = screen.getByLabelText("Open Wordbook shortcut") as HTMLInputElement;
    // Reject bare key without modifier
    fireEvent.input(openWbInput, { target: { value: "W" } });
    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(saveConfigSpy).not.toHaveBeenCalled();

    // Reject duplicate with Translate Selection (Alt+Q)
    fireEvent.input(openWbInput, { target: { value: "alt+q" } });
    expect((await screen.findByRole("alert")).textContent).toContain("distinct");
    expect(saveConfigSpy).not.toHaveBeenCalled();

    // Record valid Ctrl+Shift+W key combination
    fireEvent.keyDown(openWbInput, {
      key: "w",
      code: "KeyW",
      ctrlKey: true,
      shiftKey: true,
    });
    await waitFor(() => {
      expect(saveConfigSpy).toHaveBeenLastCalledWith(
        expect.objectContaining({
          shortcuts: expect.objectContaining({
            openWordbook: "Ctrl+Shift+W",
          }),
        }),
      );
    });
  });

  it("renders Wordbook language pair badge and speaks using the entry source language", async () => {
    const spoken: Array<{ text: string; lang: string }> = [];
    Object.defineProperty(window, "speechSynthesis", {
      value: {
        speak: vi.fn((u: { text?: string; lang?: string }) => {
          spoken.push({ text: u.text ?? "", lang: u.lang ?? "" });
        }),
        cancel: vi.fn(),
      },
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

    await ipc.saveWord("ありがとう", "Terima kasih", undefined, "phrase", "ja", "id");

    render(() => <WordbookView onBack={vi.fn()} />);
    const badges = await screen.findAllByTestId("wordbook-lang-badge");
    expect(badges[0].textContent?.trim()).toBe("JA -> ID");

    fireEvent.click(screen.getByLabelText("Pronounce ありがとう"));
    expect(spoken.at(-1)).toEqual({ text: "ありがとう", lang: "ja-JP" });
  });

  it("loads installed Windows OCR language packs and persists Secondary Target + OCR Language", async () => {
    const listOcrSpy = vi.spyOn(ipc, "listOcrLanguages");
    const saveConfigSpy = vi.spyOn(ipc, "saveConfig");

    render(() => <SettingsView config={createDefaultConfig()} onBack={vi.fn()} />);

    await waitFor(() => {
      expect(listOcrSpy).toHaveBeenCalledTimes(1);
      expect(screen.getByRole("option", { name: "Japanese (Japan)" })).toBeTruthy();
    });

    const secSelect = screen.getByTestId(
      "settings-secondary-target-lang",
    ) as HTMLSelectElement;
    fireEvent.change(secSelect, { target: { value: "ja" } });
    await waitFor(() => {
      expect(saveConfigSpy).toHaveBeenLastCalledWith(
        expect.objectContaining({ secondaryTargetLang: "ja" }),
      );
    });

    const ocrSelect = screen.getByTestId("settings-ocr-language") as HTMLSelectElement;
    fireEvent.change(ocrSelect, { target: { value: "ja-JP" } });
    await waitFor(() => {
      expect(saveConfigSpy).toHaveBeenLastCalledWith(
        expect.objectContaining({ ocrLanguage: "ja-JP" }),
      );
    });
  });

  it("drives Wordbook Review Quiz with words-only pool, 3 randomized choices, size/shuffle, speaker icon, and Esc isolation", async () => {
    const onBack = vi.fn();
    await ipc.saveWord(
      "if this is your first time",
      "jika ini pertama kalinya bagi anda",
      "",
      "",
      "en",
      "id",
    );

    render(() => <WordbookView onBack={onBack} />);

    const reviewBtn = await screen.findByTestId("wb-review-btn");
    expect(reviewBtn.textContent?.trim()).toBe("Review");

    // Open Review Mode via Alt+R
    fireEvent.keyDown(window, { key: "r", altKey: true });
    expect(await screen.findByTestId("wb-review-panel")).toBeTruthy();

    // Verify 5 / 10 / 15 / All setup controls, shuffle button, and speaker icon without "Listen" text
    expect(screen.getByTestId("review-size-5")).toBeTruthy();
    expect(screen.getByTestId("review-size-10")).toBeTruthy();
    expect(screen.getByTestId("review-size-15")).toBeTruthy();
    expect(screen.getByTestId("review-size-all")).toBeTruthy();
    expect(screen.getByTestId("review-shuffle-btn")).toBeTruthy();
    expect(screen.getByTestId("review-speak-btn")).toBeTruthy();
    expect(screen.queryByText("Listen")).toBeNull();

    // Sentences are excluded from the word quiz; default round picks up to 5 words
    const progressLabel = await screen.findByTestId("review-progress-label");
    expect(progressLabel.textContent).toBe("1 / 5");
    expect(screen.getByTestId("review-card-term").textContent).not.toContain(" ");

    // Exactly 3 meaning choices appear for each word
    expect(screen.getByTestId("review-choice-0")).toBeTruthy();
    expect(screen.getByTestId("review-choice-1")).toBeTruthy();
    expect(screen.getByTestId("review-choice-2")).toBeTruthy();

    // Answer 5 cards with keyboard 1 + Space advance until Round complete
    for (let step = 0; step < 5; step += 1) {
      fireEvent.keyDown(window, { key: "1" });
      const nextBtn = await screen.findByTestId("review-next-btn");
      expect(nextBtn).toBeTruthy();
      fireEvent.keyDown(window, { key: " " });
    }
    expect(await screen.findByTestId("review-round-complete")).toBeTruthy();

    // Switching round size to All restarts with all saved words (still excluding the sentence)
    fireEvent.click(screen.getByTestId("review-size-all"));
    await waitFor(() => {
      expect(screen.getByTestId("review-progress-label").textContent).toBe("1 / 6");
    });

    // Escape closes Review Mode cleanly WITHOUT navigating away from Wordbook
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByTestId("wb-review-panel")).toBeNull();
    });
    expect(onBack).not.toHaveBeenCalled();

    // Verify empty quiz state ("No saved words yet") when only sentences exist
    vi.spyOn(ipc, "queryWordbook").mockResolvedValue({
      items: [
        {
          id: 999,
          term: "this is a long sentence",
          phonetic: "",
          pos: "",
          meaning: "ini adalah kalimat panjang",
          group: "Today",
          dateLabel: "Today",
          sourceLang: "en",
          targetLang: "id",
        },
      ],
      totalCount: 1,
      hasMore: false,
    });
    fireEvent.click(screen.getByTestId("wb-review-btn"));
    expect(await screen.findByText("No saved words yet")).toBeTruthy();
  });

  it("displays saved exampleSentence in Wordbook rows and after answering Quiz cards", async () => {
    await ipc.saveWord(
      "serendipity",
      "kebetulan yang menyenangkan",
      "/ˌser.ənˈdɪp.ə.ti/",
      "noun",
      "en",
      "id",
      "Finding Gliss was pure serendipity.",
    );

    render(() => <WordbookView onBack={vi.fn()} />);

    const examples = await screen.findAllByTestId("wordbook-example-sentence");
    expect(examples.some((el) => el.textContent === "Finding Gliss was pure serendipity.")).toBe(
      true,
    );

    // Quiz panel reveals exampleSentence after selecting a choice
    const origQueryWordbook = ipc.queryWordbook;
    vi.spyOn(ipc, "queryWordbook").mockImplementation(async (...args) => {
      if (args[6] === "words") {
        return {
          items: [
            {
              id: 901,
              term: "serendipity",
              phonetic: "/ˌser.ənˈdɪp.ə.ti/",
              pos: "noun",
              meaning: "kebetulan yang menyenangkan",
              group: "Today",
              dateLabel: "Today",
              sourceLang: "en",
              targetLang: "id",
              reviewCount: 0,
              easeLevel: 0,
              nextReviewDate: "",
              lastReviewedEpoch: 0,
              exampleSentence: "Finding Gliss was pure serendipity.",
            },
          ],
          totalCount: 1,
          hasMore: false,
        };
      }
      return origQueryWordbook(...args);
    });

    fireEvent.click(screen.getByTestId("wb-review-btn"));
    expect(await screen.findByTestId("wb-review-panel")).toBeTruthy();
    fireEvent.click(await screen.findByTestId("review-choice-0"));
    expect((await screen.findByTestId("review-example-sentence")).textContent).toBe(
      "Finding Gliss was pure serendipity.",
    );
  });

  it("supports All/Words/Sentences and language filters, inline notes/tags via E and Esc isolation, and unified Export/Import", async () => {
    const onBack = vi.fn();
    const jaEntry = await ipc.saveWord("開発", "pengembangan", "kaihatsu", "noun", "ja", "id");
    await ipc.saveWord(
      "use wal mode before merging",
      "gunakan mode wal sebelum menggabungkan",
      "",
      "",
      "en",
      "id",
    );

    const jsonSpy = vi.spyOn(ipc, "exportWordbookJson");
    const importSpy = vi.spyOn(ipc, "importWordbookJson");
    if (typeof URL.createObjectURL !== "function") {
      Object.defineProperty(URL, "createObjectURL", {
        value: vi.fn(() => "blob:mock-url"),
        configurable: true,
      });
    } else {
      vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:mock-url");
    }
    if (typeof URL.revokeObjectURL !== "function") {
      Object.defineProperty(URL, "revokeObjectURL", {
        value: vi.fn(),
        configurable: true,
      });
    }

    render(() => <WordbookView onBack={onBack} />);

    // Study pulse & dynamic language chip appear cleanly
    const pulse = await screen.findByTestId("wb-study-pulse");
    expect(pulse.textContent).toContain("saved today");
    expect(pulse.textContent).toContain("-day streak");
    expect(await screen.findByTestId("wb-lang-chip-ja")).toBeTruthy();

    // Kind filter `Sentences` narrows to the sentence entry
    fireEvent.click(screen.getByTestId("wb-kind-sentences"));
    await waitFor(() => {
      expect(screen.getByTestId("wb-count-badge").textContent?.trim()).toBe("1");
      expect(screen.getByText("use wal mode before merging")).toBeTruthy();
    });

    // Switch to `Words` + Language filter `JA` narrows strictly to jaEntry
    fireEvent.click(screen.getByTestId("wb-kind-words"));
    fireEvent.click(screen.getByTestId("wb-lang-chip-ja"));
    await waitFor(() => {
      expect(screen.getByTestId("wb-count-badge").textContent?.trim()).toBe("1");
      expect(screen.getByText("開発")).toBeTruthy();
    });

    // Blur search input & press `e` -> opens inline note/tags editor; Escape closes ONLY editor
    const rowsRegion = document.getElementById("wb-rows-container") as HTMLElement;
    rowsRegion.focus();
    fireEvent.keyDown(window, { key: "e" });
    expect(await screen.findByTestId("wb-note-editor")).toBeTruthy();

    fireEvent.keyDown(screen.getByTestId("wb-note-input"), { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByTestId("wb-note-editor")).toBeNull();
    });
    expect(onBack).not.toHaveBeenCalled();

    // Edit and save notes + tags
    fireEvent.click(screen.getByTestId(`wb-edit-note-btn-${jaEntry.id}`));
    fireEvent.input(await screen.findByTestId("wb-note-input"), {
      target: { value: "Read in release notes" },
    });
    fireEvent.input(screen.getByTestId("wb-tags-input"), {
      target: { value: "engineering, jp" },
    });
    fireEvent.click(screen.getByTestId("wb-save-note-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("wb-row-notes").textContent).toContain("Read in release notes");
      expect(screen.getByTestId("wb-row-tags").textContent).toContain("engineering");
    });

    // Unified Export & Import (.json and .tsv auto-detected)
    expect(screen.getByTestId("wb-import-btn")).toBeTruthy();
    fireEvent.click(screen.getByTestId("wb-export-btn"));
    await waitFor(() => expect(jsonSpy).toHaveBeenCalledTimes(1));

    const fileInput = screen.getByTestId("wb-import-file-input") as HTMLInputElement;
    const payloadJson = JSON.stringify({
      version: 1,
      items: [{ term: "latency", meaning: "latensi", sourceLang: "en", targetLang: "id" }],
    });
    const mockFile = {
      name: "wordbook.json",
      text: async () => payloadJson,
    } as unknown as File;
    Object.defineProperty(fileInput, "files", { value: [mockFile], configurable: true });
    fireEvent.change(fileInput);

    await waitFor(() => {
      expect(importSpy).toHaveBeenCalledWith(payloadJson);
    });
  });

  it("adds, deduplicates, persists, and removes Custom Glossary rules in SettingsView", async () => {
    const saveConfigSpy = vi.spyOn(ipc, "saveConfig");
    render(() => <SettingsView config={createDefaultConfig()} onBack={vi.fn()} />);

    const termInput = screen.getByTestId("settings-glossary-term") as HTMLInputElement;
    const replInput = screen.getByTestId("settings-glossary-replacement") as HTMLInputElement;
    const addBtn = screen.getByTestId("settings-glossary-add-btn");

    fireEvent.input(termInput, { target: { value: "Gliss Core" } });
    fireEvent.input(replInput, { target: { value: "Inti Gliss" } });
    fireEvent.click(addBtn);

    await waitFor(() => {
      expect(saveConfigSpy).toHaveBeenLastCalledWith(
        expect.objectContaining({
          customGlossary: [{ term: "Gliss Core", replacement: "Inti Gliss" }],
        }),
      );
      expect(screen.getByTestId("settings-glossary-list")).toBeTruthy();
    });

    // Reject case-insensitive duplicate cleanly
    fireEvent.input(termInput, { target: { value: "gliss core" } });
    fireEvent.click(addBtn);
    expect((await screen.findByTestId("settings-glossary-error")).textContent).toContain(
      "already exists",
    );

    // Remove rule persists empty customGlossary
    fireEvent.click(screen.getByTestId("settings-glossary-remove-0"));
    await waitFor(() => {
      expect(saveConfigSpy).toHaveBeenLastCalledWith(
        expect.objectContaining({ customGlossary: [] }),
      );
    });
  });
});
