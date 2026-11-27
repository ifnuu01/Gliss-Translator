import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { App } from "../App";
import { getConfig, resetMockBridgeState } from "../lib/ipc";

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
    document.documentElement.removeAttribute("data-theme");
  });

  afterEach(() => {
    cleanup();
  });

  it("navigates cleanly across Translate, Wordbook, and Settings with 100% English chrome", async () => {
    render(() => <App />);

    const shell = screen.getByTestId("glossa-app-shell");
    expect(shell.getAttribute("data-active-view")).toBe("translate");
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    expect(screen.getByText("English to Indonesian")).toBeTruthy();

    // Open Wordbook from Translate quick actions
    const openWordbookBtn = screen.getByTestId("row-open-wordbook");
    await fireEvent.click(openWordbookBtn);

    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("wordbook");
      expect(screen.getByRole("heading", { name: "Wordbook" })).toBeTruthy();
    });

    // Return from Wordbook via Escape
    await fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("translate");
    });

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
});
