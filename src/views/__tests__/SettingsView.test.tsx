import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as ipc from "../../lib/ipc";
import {
  createDefaultConfig,
  type ProviderModelsResult,
  type ProviderTestResult,
} from "../../lib/types";
import { SettingsView } from "../SettingsView";

vi.mock("@tauri-apps/api/app", () => ({
  getVersion: vi.fn().mockResolvedValue("0.1.3"),
}));

describe("SettingsView API key credential management", () => {
  beforeEach(() => {
    ipc.resetMockBridgeState();
    vi.spyOn(ipc, "isTauriRuntime").mockReturnValue(true);
    vi.spyOn(ipc, "listOcrLanguages").mockResolvedValue([]);
    vi.spyOn(ipc, "listProviderModels").mockResolvedValue({
      providerLabel: "Provider",
      models: [],
    });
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

  it("renders all 8 quick presets, relabels API Protocol, clears model on switch, syncs per-provider hasApiKey, and auto-picks first live model", async () => {
    const cfg = createDefaultConfig();
    cfg.aiProvider.provider = "gtx";
    cfg.aiProvider.apiKey = "";
    cfg.aiProvider.hasApiKey = false;

    const saveSpy = vi.spyOn(ipc, "saveConfig").mockImplementation(async (next) => ({
      ...next,
      aiProvider: {
        ...next.aiProvider,
        apiKey: "",
        hasApiKey: next.aiProvider.endpoint === "https://api.groq.com/openai/v1",
      },
    }));
    const listModelsSpy = vi.spyOn(ipc, "listProviderModels").mockResolvedValue({
      providerLabel: "Groq",
      models: [
        { id: "groq-latest-fast", label: "Groq Latest Fast", ownedBy: "Groq" },
        { id: "groq-latest-pro", label: "Groq Latest Pro", ownedBy: "Groq" },
      ],
    });
    const clearSpy = vi.spyOn(ipc, "clearApiKey");
    const onConfigChange = vi.fn();

    render(() => (
      <SettingsView config={cfg} onConfigChange={onConfigChange} onBack={() => {}} />
    ));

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

    // Visible label is API Protocol while accessible name stays Translation Engine
    const providerSelect = screen.getByLabelText("Translation Engine") as HTMLSelectElement;
    expect(document.querySelector('label[for="settings-provider-select"]')?.textContent?.trim()).toBe(
      "API Protocol",
    );
    expect(Array.from(providerSelect.options).some((opt) => opt.value === "deepl")).toBe(true);
    expect(
      Array.from(providerSelect.options).find((opt) => opt.value === "openai-compatible")?.textContent,
    ).toBe("OpenAI-Compatible (Groq, DeepSeek, OpenRouter, OpenAI)");

    // Clicking Groq clears model, persists, receives hasApiKey=true, fetches live models, and auto-selects first model
    await fireEvent.click(screen.getByTestId("settings-preset-groq"));
    await waitFor(() => {
      expect(saveSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          aiProvider: expect.objectContaining({
            provider: "openai-compatible",
            endpoint: "https://api.groq.com/openai/v1",
            model: "",
          }),
        }),
      );
      expect(listModelsSpy).toHaveBeenCalledTimes(1);
      expect((screen.getByLabelText("Model") as HTMLInputElement).value).toBe("groq-latest-fast");
      expect((screen.getByLabelText("Model") as HTMLInputElement).placeholder).toBe(
        "Select or type a model ID",
      );
      expect(screen.getByTestId("settings-preset-groq").getAttribute("aria-pressed")).toBe("true");
      expect(screen.getByTestId("settings-api-key-status")).toBeTruthy();
      expect(screen.queryByTestId("settings-deepl-key-note")).toBeNull();
    });
    expect(onConfigChange).toHaveBeenLastCalledWith(
      expect.objectContaining({
        aiProvider: expect.objectContaining({
          hasApiKey: true,
          model: "groq-latest-fast",
        }),
      }),
    );

    // Clicking DeepL hides Model input, uses empty endpoint with auto-routing placeholder, displays :fx note, and reports hasApiKey=false
    await fireEvent.click(screen.getByTestId("settings-preset-deepl"));
    await waitFor(() => {
      expect(saveSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          aiProvider: expect.objectContaining({
            provider: "deepl",
            endpoint: "",
            model: "",
          }),
        }),
      );
      expect(screen.getByTestId("settings-preset-deepl").getAttribute("aria-pressed")).toBe("true");
      expect(screen.queryByLabelText("Model")).toBeNull();
      expect(screen.getByTestId("settings-deepl-key-note").textContent).toContain(":fx");
      expect((screen.getByLabelText("Endpoint URL") as HTMLInputElement).placeholder).toBe(
        "Auto (api-free.deepl.com for :fx, api.deepl.com for Pro)",
      );
      expect(screen.queryByTestId("settings-api-key-status")).toBeNull();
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

  it("triggers listProviderModels immediately after saving an API key and populates the searchable dropdown", async () => {
    const cfg = createDefaultConfig();
    cfg.aiProvider.provider = "gemini";
    cfg.aiProvider.endpoint = "https://generativelanguage.googleapis.com";
    cfg.aiProvider.hasApiKey = false;

    const withKey = createDefaultConfig();
    withKey.aiProvider.provider = "gemini";
    withKey.aiProvider.endpoint = "https://generativelanguage.googleapis.com";
    withKey.aiProvider.hasApiKey = true;

    vi.spyOn(ipc, "setApiKey").mockResolvedValueOnce(withKey);
    const saveSpy = vi.spyOn(ipc, "saveConfig").mockImplementation(async (next) => ({
      ...next,
      aiProvider: { ...next.aiProvider, apiKey: "", hasApiKey: true },
    }));
    const listModelsSpy = vi.spyOn(ipc, "listProviderModels").mockResolvedValueOnce({
      providerLabel: "Gemini",
      models: [
        { id: "gemini-flash-live", label: "Gemini Flash Live", ownedBy: "Google" },
        { id: "gemini-pro-live", label: "Gemini Pro Live", ownedBy: "Google" },
      ],
    });

    render(() => <SettingsView config={cfg} onBack={() => {}} />);
    expect(listModelsSpy).not.toHaveBeenCalled();

    const apiKeyInput = screen.getByLabelText("API Key") as HTMLInputElement;
    await fireEvent.input(apiKeyInput, { target: { value: "AIza-test-key" } });
    await fireEvent.click(screen.getByTestId("settings-api-key-save-btn"));

    await waitFor(() => {
      expect(listModelsSpy).toHaveBeenCalledTimes(1);
      expect((screen.getByLabelText("Model") as HTMLInputElement).value).toBe("gemini-flash-live");
    });

    // Toggle dropdown shows all live models, typing filters, clicking persists immediately
    await fireEvent.click(screen.getByTestId("settings-model-dropdown-toggle"));
    const dropdown = await screen.findByTestId("settings-model-dropdown");
    expect(dropdown.textContent).toContain("gemini-flash-live");
    expect(dropdown.textContent).toContain("gemini-pro-live");

    const modelInput = screen.getByLabelText("Model") as HTMLInputElement;
    await fireEvent.input(modelInput, { target: { value: "pro-live" } });
    await waitFor(() => {
      expect(screen.queryByTestId("settings-model-option-gemini-flash-live")).toBeNull();
      expect(screen.getByTestId("settings-model-option-gemini-pro-live")).toBeTruthy();
    });

    await fireEvent.click(screen.getByTestId("settings-model-option-gemini-pro-live"));
    await waitFor(() => {
      expect(screen.queryByTestId("settings-model-dropdown")).toBeNull();
      expect(saveSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          aiProvider: expect.objectContaining({ model: "gemini-pro-live" }),
        }),
      );
    });
  });

  it("supports manual Refresh, surfaces fetch errors without wiping model, and shows stale model notice with 1-click switch", async () => {
    const cfg = createDefaultConfig();
    cfg.aiProvider.provider = "openai-compatible";
    cfg.aiProvider.endpoint = "https://openrouter.ai/api/v1";
    cfg.aiProvider.model = "retired-model-v0";
    cfg.aiProvider.hasApiKey = false;

    const saveSpy = vi.spyOn(ipc, "saveConfig").mockImplementation(async (next) => ({
      ...next,
      aiProvider: { ...next.aiProvider, apiKey: "" },
    }));
    const listModelsSpy = vi
      .spyOn(ipc, "listProviderModels")
      .mockResolvedValueOnce({
        providerLabel: "OpenRouter",
        models: [
          { id: "vendor/fresh-fast", label: "Fresh Fast", ownedBy: "Vendor" },
          { id: "vendor/fresh-pro", label: "Fresh Pro", ownedBy: "Vendor" },
        ],
      })
      .mockRejectedValueOnce({ code: "NETWORK", message: "Upstream model catalog unavailable." });

    render(() => <SettingsView config={cfg} onBack={() => {}} />);

    await waitFor(() => {
      expect(listModelsSpy).toHaveBeenCalledTimes(1);
      expect(screen.getByTestId("settings-model-stale-notice")).toBeTruthy();
      expect(screen.getByTestId("settings-model-stale-switch-btn").textContent).toContain(
        "vendor/fresh-fast",
      );
    });

    // Clicking manual Refresh triggers error feedback without wiping saved model
    await fireEvent.click(screen.getByTestId("settings-refresh-models-btn"));
    await waitFor(() => {
      expect(listModelsSpy).toHaveBeenCalledTimes(2);
      expect(screen.getByTestId("settings-models-error").textContent).toBe(
        "Upstream model catalog unavailable.",
      );
      expect((screen.getByLabelText("Model") as HTMLInputElement).value).toBe("retired-model-v0");
    });

    // 1-click stale switch updates model immediately
    await fireEvent.click(screen.getByTestId("settings-model-stale-switch-btn"));
    await waitFor(() => {
      expect((screen.getByLabelText("Model") as HTMLInputElement).value).toBe("vendor/fresh-fast");
      expect(screen.queryByTestId("settings-model-stale-notice")).toBeNull();
      expect(saveSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          aiProvider: expect.objectContaining({ model: "vendor/fresh-fast" }),
        }),
      );
    });
  });

  it("flushes pending debounced model edits before calling testAiProvider", async () => {
    const cfg = createDefaultConfig();
    cfg.aiProvider.provider = "openai-compatible";
    cfg.aiProvider.endpoint = "https://api.groq.com/openai/v1";
    cfg.aiProvider.model = "old-model";
    cfg.aiProvider.hasApiKey = true;

    const callOrder: string[] = [];
    vi.spyOn(ipc, "listProviderModels").mockResolvedValue({
      providerLabel: "Groq",
      models: [{ id: "old-model", label: "Old" }, { id: "new-model", label: "New" }],
    });
    const saveSpy = vi.spyOn(ipc, "saveConfig").mockImplementation(async (next) => {
      callOrder.push(`save:${next.aiProvider.model}`);
      return { ...next, aiProvider: { ...next.aiProvider, apiKey: "", hasApiKey: true } };
    });
    const testSpy = vi.spyOn(ipc, "testAiProvider").mockImplementation(async () => {
      callOrder.push("test");
      return {
        providerLabel: "Groq",
        model: "new-model",
        latencyMs: 95,
        sampleOutput: "Halo dunia",
      };
    });

    render(() => <SettingsView config={cfg} onBack={() => {}} />);

    const modelInput = screen.getByLabelText("Model") as HTMLInputElement;
    await fireEvent.input(modelInput, { target: { value: "new-model" } });
    // Immediately click Test Connection while debounce timer is pending
    await fireEvent.click(screen.getByTestId("settings-test-connection-btn"));

    await waitFor(() => {
      expect(saveSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          aiProvider: expect.objectContaining({ model: "new-model" }),
        }),
      );
      expect(testSpy).toHaveBeenCalledTimes(1);
      expect(screen.getByTestId("settings-test-connection-result")).toBeTruthy();
    });
    expect(callOrder.indexOf("save:new-model")).toBeLessThan(callOrder.indexOf("test"));
  });

  it("closes open model dropdown on first Escape without navigating back, then calls onBack on second Escape", async () => {
    const cfg = createDefaultConfig();
    cfg.aiProvider.provider = "ollama";
    cfg.aiProvider.endpoint = "http://localhost:11434";
    cfg.aiProvider.model = "qwen2.5:7b";

    vi.spyOn(ipc, "listProviderModels").mockResolvedValue({
      providerLabel: "Ollama",
      models: [
        { id: "qwen2.5:7b", label: "Qwen 2.5 7B", ownedBy: "local" },
        { id: "llama3.2:3b", label: "Llama 3.2 3B", ownedBy: "local" },
      ],
    });

    const onBack = vi.fn();
    render(() => <SettingsView config={cfg} onBack={onBack} />);

    await waitFor(() => {
      expect(ipc.listProviderModels).toHaveBeenCalledTimes(1);
    });

    await fireEvent.click(screen.getByTestId("settings-model-dropdown-toggle"));
    expect(screen.getByTestId("settings-model-dropdown")).toBeTruthy();

    await fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByTestId("settings-model-dropdown")).toBeNull();
    expect(onBack).not.toHaveBeenCalled();

    await fireEvent.keyDown(window, { key: "Escape" });
    expect(onBack).toHaveBeenCalledTimes(1);
  });

  it("discards stale out-of-order listProviderModels responses when switching presets rapidly", async () => {
    let resolveFirst!: (value: ProviderModelsResult) => void;
    let resolveSecond!: (value: ProviderModelsResult) => void;
    const firstPromise = new Promise<ProviderModelsResult>((resolve) => {
      resolveFirst = resolve;
    });
    const secondPromise = new Promise<ProviderModelsResult>((resolve) => {
      resolveSecond = resolve;
    });

    vi.spyOn(ipc, "saveConfig").mockImplementation(async (next) => ({
      ...next,
      aiProvider: { ...next.aiProvider, apiKey: "", hasApiKey: true },
    }));
    const listModelsSpy = vi
      .spyOn(ipc, "listProviderModels")
      .mockReturnValueOnce(firstPromise)
      .mockReturnValueOnce(secondPromise);

    const cfg = createDefaultConfig();
    render(() => <SettingsView config={cfg} onBack={() => {}} />);

    await fireEvent.click(screen.getByTestId("settings-preset-groq"));
    await waitFor(() => {
      expect(listModelsSpy).toHaveBeenCalledTimes(1);
    });

    await fireEvent.click(screen.getByTestId("settings-preset-openrouter"));
    await waitFor(() => {
      expect(listModelsSpy).toHaveBeenCalledTimes(2);
    });

    // Resolve second (OpenRouter) first
    resolveSecond({
      providerLabel: "OpenRouter",
      models: [{ id: "openrouter/fresh-model", label: "OpenRouter Fresh" }],
    });
    await waitFor(() => {
      expect((screen.getByLabelText("Model") as HTMLInputElement).value).toBe(
        "openrouter/fresh-model",
      );
    });

    // Now resolve stale first (Groq) response -> must be ignored
    resolveFirst({
      providerLabel: "Groq",
      models: [{ id: "groq/stale-model", label: "Groq Stale" }],
    });
    await Promise.resolve();
    expect((screen.getByLabelText("Model") as HTMLInputElement).value).toBe(
      "openrouter/fresh-model",
    );
  });
});
