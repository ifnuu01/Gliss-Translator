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
    expect(querySpy).toHaveBeenLastCalledWith("caveat", "all");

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
      expect(querySpy).toHaveBeenLastCalledWith("", "today");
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

    await waitFor(() => {
      expect(saveConfigSpy).toHaveBeenLastCalledWith(
        expect.objectContaining({
          aiProvider: expect.objectContaining({
            provider: "openai-compatible",
            apiKey: secretKey,
          }),
        }),
      );
    });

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
});
