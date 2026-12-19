import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as ipc from "../../lib/ipc";
import { createDefaultConfig, type ProviderTestResult } from "../../lib/types";
import { SettingsView } from "../SettingsView";

vi.mock("@tauri-apps/api/app", () => ({
  getVersion: vi.fn().mockResolvedValue("0.1.2"),
}));

describe("SettingsView API key credential management", () => {
  beforeEach(() => {
    ipc.resetMockBridgeState();
    vi.spyOn(ipc, "isTauriRuntime").mockReturnValue(true);
    vi.spyOn(ipc, "listOcrLanguages").mockResolvedValue([]);
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it("shows Saved in Windows Credential Manager badge and Clear Key button when hasApiKey is true", () => {
    const cfg = createDefaultConfig();
    cfg.aiProvider.provider = "openai-compatible";
    cfg.aiProvider.apiKey = "";
    cfg.aiProvider.hasApiKey = true;

    render(() => <SettingsView config={cfg} onBack={() => {}} />);

    expect(screen.getByTestId("settings-api-key-status").textContent).toBe(
      "Saved in Windows Credential Manager",
    );
    expect(screen.getByTestId("settings-api-key-clear-btn")).toBeTruthy();
    expect(screen.getByTestId("settings-api-key-save-btn").textContent).toBe("Replace Key");

    const input = screen.getByLabelText("API Key") as HTMLInputElement;
    expect(input.value).toBe("");
    expect(input.placeholder).toBe("Enter new API key to replace");
  });

  it("saves or replaces API key via setApiKey, clears input draft, and clears key via clearApiKey", async () => {
    const cfg = createDefaultConfig();
    cfg.aiProvider.provider = "gemini";
    cfg.aiProvider.hasApiKey = false;

    const withKey = createDefaultConfig();
    withKey.aiProvider.provider = "gemini";
    withKey.aiProvider.apiKey = "";
    withKey.aiProvider.hasApiKey = true;

    const withoutKey = createDefaultConfig();
    withoutKey.aiProvider.provider = "gemini";
    withoutKey.aiProvider.apiKey = "";
    withoutKey.aiProvider.hasApiKey = false;

    const setSpy = vi.spyOn(ipc, "setApiKey").mockResolvedValueOnce(withKey);
    const clearSpy = vi.spyOn(ipc, "clearApiKey").mockResolvedValueOnce(withoutKey);
    const onConfigChange = vi.fn();

    render(() => <SettingsView config={cfg} onConfigChange={onConfigChange} onBack={() => {}} />);

    expect(screen.queryByTestId("settings-api-key-status")).toBeNull();
    expect(screen.queryByTestId("settings-api-key-clear-btn")).toBeNull();
    expect(screen.getByTestId("settings-api-key-save-btn").textContent).toBe("Save Key");

    const input = screen.getByLabelText("API Key") as HTMLInputElement;
    await fireEvent.input(input, { target: { value: "  sk-new-secret-key  " } });
    await fireEvent.click(screen.getByTestId("settings-api-key-save-btn"));

    await waitFor(() => {
      expect(setSpy).toHaveBeenCalledWith("sk-new-secret-key");
      expect(screen.getByTestId("settings-api-key-status").textContent).toBe(
        "Saved in Windows Credential Manager",
      );
      expect(input.value).toBe("");
    });
    expect(onConfigChange).toHaveBeenLastCalledWith(
      expect.objectContaining({
        aiProvider: expect.objectContaining({ apiKey: "", hasApiKey: true }),
      }),
    );

    await fireEvent.click(screen.getByTestId("settings-api-key-clear-btn"));

    await waitFor(() => {
      expect(clearSpy).toHaveBeenCalledTimes(1);
      expect(screen.queryByTestId("settings-api-key-status")).toBeNull();
      expect(screen.queryByTestId("settings-api-key-clear-btn")).toBeNull();
    });
  });

  it("preserves hasApiKey and sends empty apiKey when saving other fields", async () => {
    const cfg = createDefaultConfig();
    cfg.aiProvider.provider = "openai-compatible";
    cfg.aiProvider.endpoint = "https://api.openai.com/v1";
    cfg.aiProvider.model = "gpt-4o-mini";
    cfg.aiProvider.apiKey = "";
    cfg.aiProvider.hasApiKey = true;

    const saveSpy = vi.spyOn(ipc, "saveConfig").mockImplementation(async (next) => ({
      ...next,
      aiProvider: { ...next.aiProvider, apiKey: "", hasApiKey: true },
    }));

    render(() => <SettingsView config={cfg} onBack={() => {}} />);

    const modelInput = screen.getByLabelText("Model") as HTMLInputElement;
    await fireEvent.input(modelInput, { target: { value: "gpt-4.1-mini" } });
    await fireEvent.blur(modelInput);

    await waitFor(() => {
      expect(saveSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          aiProvider: expect.objectContaining({
            model: "gpt-4.1-mini",
            apiKey: "",
            hasApiKey: true,
          }),
        }),
      );
      expect(screen.getByTestId("settings-api-key-status")).toBeTruthy();
    });
  });

  it("renders all 8 quick presets and DeepL dropdown option, applies Groq/DeepL without clearing hasApiKey, and hides Model for DeepL", async () => {
    const cfg = createDefaultConfig();
    cfg.aiProvider.provider = "gtx";
    cfg.aiProvider.apiKey = "";
    cfg.aiProvider.hasApiKey = true;

    const saveSpy = vi.spyOn(ipc, "saveConfig").mockImplementation(async (next) => ({
      ...next,
      aiProvider: { ...next.aiProvider, apiKey: "", hasApiKey: true },
    }));
    const clearSpy = vi.spyOn(ipc, "clearApiKey");

    render(() => <SettingsView config={cfg} onBack={() => {}} />);

    const expectedPresetIds = [
      "deepl",
      "groq",
      "gemini",
      "deepseek",
      "openrouter",
      "openai",
      "ollama",
      "gtx",
    ];
    for (const id of expectedPresetIds) {
      expect(screen.getByTestId(`settings-preset-${id}`)).toBeTruthy();
    }
    expect(screen.getByTestId("settings-preset-gtx").getAttribute("aria-pressed")).toBe("true");

    const providerSelect = screen.getByLabelText("Translation Engine") as HTMLSelectElement;
    expect(Array.from(providerSelect.options).some((opt) => opt.value === "deepl")).toBe(true);

    // Clicking Groq updates provider, endpoint, and model while preserving hasApiKey
    await fireEvent.click(screen.getByTestId("settings-preset-groq"));
    await waitFor(() => {
      expect(saveSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          aiProvider: expect.objectContaining({
            provider: "openai-compatible",
            endpoint: "https://api.groq.com/openai/v1",
            model: "llama-3.3-70b-versatile",
          }),
        }),
      );
      expect(screen.getByTestId("settings-preset-groq").getAttribute("aria-pressed")).toBe("true");
      expect(screen.getByTestId("settings-api-key-status")).toBeTruthy();
      expect(screen.getByLabelText("Model")).toBeTruthy();
      expect(screen.queryByTestId("settings-deepl-key-note")).toBeNull();
    });

    // Clicking DeepL hides Model input, displays :fx note, and preserves hasApiKey
    await fireEvent.click(screen.getByTestId("settings-preset-deepl"));
    await waitFor(() => {
      expect(saveSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          aiProvider: expect.objectContaining({
            provider: "deepl",
            endpoint: "https://api-free.deepl.com/v2/translate",
            model: "",
          }),
        }),
      );
      expect(screen.getByTestId("settings-preset-deepl").getAttribute("aria-pressed")).toBe("true");
      expect(screen.queryByLabelText("Model")).toBeNull();
      expect(screen.getByTestId("settings-deepl-key-note").textContent).toContain(":fx");
      expect(screen.getByTestId("settings-api-key-status")).toBeTruthy();
    });
    expect(clearSpy).not.toHaveBeenCalled();

    // Typing a custom endpoint clears active preset highlight without crashing
    const endpointInput = screen.getByLabelText("Endpoint URL") as HTMLInputElement;
    await fireEvent.input(endpointInput, {
      target: { value: "https://custom-deepl-proxy.example/v2/translate" },
    });
    for (const id of expectedPresetIds) {
      expect(screen.getByTestId(`settings-preset-${id}`).getAttribute("aria-pressed")).toBe(
        "false",
      );
    }
  });

  it("toggles Auto-fallback to Google GTX for non-GTX providers", async () => {
    const cfg = createDefaultConfig();
    cfg.aiProvider.provider = "openai-compatible";
    cfg.aiProvider.endpoint = "https://api.groq.com/openai/v1";
    cfg.aiProvider.model = "llama-3.3-70b-versatile";
    cfg.aiProvider.fallbackToGtx = true;

    const saveSpy = vi.spyOn(ipc, "saveConfig").mockImplementation(async (next) => ({
      ...next,
      aiProvider: { ...next.aiProvider, apiKey: "" },
    }));

    render(() => <SettingsView config={cfg} onBack={() => {}} />);

    const fallbackSwitch = screen.getByTestId("settings-ai-fallback-gtx");
    expect(fallbackSwitch.getAttribute("aria-checked")).toBe("true");

    await fireEvent.click(fallbackSwitch);
    await waitFor(() => {
      expect(saveSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          aiProvider: expect.objectContaining({ fallbackToGtx: false }),
        }),
      );
      expect(fallbackSwitch.getAttribute("aria-checked")).toBe("false");
    });

    await fireEvent.click(fallbackSwitch);
    await waitFor(() => {
      expect(saveSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          aiProvider: expect.objectContaining({ fallbackToGtx: true }),
        }),
      );
      expect(fallbackSwitch.getAttribute("aria-checked")).toBe("true");
    });
  });

  it("guards Test Connection against double-click, displays success output, and handles errors safely", async () => {
    let resolveProbe!: (value: ProviderTestResult) => void;
    const pendingProbe = new Promise<ProviderTestResult>((resolve) => {
      resolveProbe = resolve;
    });

    const testSpy = vi
      .spyOn(ipc, "testAiProvider")
      .mockReturnValueOnce(pendingProbe)
      .mockRejectedValueOnce({ code: "NETWORK", message: "Invalid API key or endpoint unreachable." });

    const cfg = createDefaultConfig();
    cfg.aiProvider.provider = "openai-compatible";
    cfg.aiProvider.endpoint = "https://api.groq.com/openai/v1";
    cfg.aiProvider.model = "llama-3.3-70b-versatile";

    render(() => <SettingsView config={cfg} onBack={() => {}} />);

    const btn = screen.getByTestId("settings-test-connection-btn") as HTMLButtonElement;
    expect(btn.disabled).toBe(false);

    await fireEvent.click(btn);
    expect(btn.disabled).toBe(true);
    expect(btn.textContent).toBe("Testing...");

    // Second click while busy must be ignored
    await fireEvent.click(btn);
    expect(testSpy).toHaveBeenCalledTimes(1);

    resolveProbe({
      providerLabel: "Groq",
      model: "llama-3.3-70b-versatile",
      latencyMs: 128,
      sampleOutput: "Halo dunia",
    });

    await waitFor(() => {
      expect(btn.disabled).toBe(false);
      expect(screen.getByTestId("settings-test-connection-result").textContent).toBe(
        'Connected to Groq in 128ms \u2014 "Halo dunia"',
      );
    });

    await fireEvent.click(btn);
    await waitFor(() => {
      expect(btn.disabled).toBe(false);
      expect(screen.queryByTestId("settings-test-connection-result")).toBeNull();
      expect(screen.getByTestId("settings-test-connection-error").textContent).toBe(
        "Invalid API key or endpoint unreachable.",
      );
    });
  });
});
