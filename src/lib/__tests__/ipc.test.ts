import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import {
  bulkDeleteWords,
  cancelTranslation,
  clearApiKey,
  copyCleanText,
  deleteWord,
  getConfig,
  getEdgeDockState,
  getMockRuntimeSnapshot,
  isTauriRuntime,
  listProviderModels,
  minimizeToEdgeDock,
  normalizeGlissError,
  queryWordbook,
  resetMockBridgeState,
  saveConfig,
  saveWord,
  setApiKey,
  setEdgeDockState,
  setWindowCompactMode,
  setWindowPinned,
  testAiProvider,
  translateText,
  triggerSnapOcr,
} from "../ipc";
import { createDefaultConfig } from "../types";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const mockedInvoke = vi.mocked(invoke);

function clearTauriInternals(): void {
  const winRecord = window as unknown as Record<string, unknown>;
  delete winRecord.__TAURI_INTERNALS__;
}

function setTauriInternals(): void {
  const winRecord = window as unknown as Record<string, unknown>;
  winRecord.__TAURI_INTERNALS__ = {};
}

describe("ipc dual-mode bridge", () => {
  beforeEach(() => {
    clearTauriInternals();
    resetMockBridgeState();
    mockedInvoke.mockReset();
  });

  afterEach(() => {
    clearTauriInternals();
  });

  it("uses MockBridge automatically when __TAURI_INTERNALS__ is absent", async () => {
    expect(isTauriRuntime()).toBe(false);

    const res = await translateText({
      reqId: 1,
      text: "Ensure every retry handler remains idempotent so duplicate webhook payloads never corrupt the account balance.",
      direction: "en-id",
      techSafe: true,
      tone: "casual",
    });

    expect(res.reqId).toBe(1);
    expect(res.translatedText).toContain("retry handler");
    expect(res.translatedText).toContain("idempotent");
    expect(mockedInvoke).not.toHaveBeenCalled();
  });

  it("supports id-en tone variations, cancellation, and empty validation in MockBridge", async () => {
    const formalRes = await translateText({
      reqId: 2,
      text: "mas ini isu race condition di handler webhook sudah saya perbaiki ya",
      direction: "id-en",
      techSafe: true,
      tone: "formal",
    });
    expect(formalRes.translatedText).toBe(
      "Hello, I have resolved the race condition issue in the webhook handler.",
    );

    await cancelTranslation(3);
    await expect(
      translateText({
        reqId: 3,
        text: "hello world",
        direction: "en-id",
        techSafe: true,
        tone: "casual",
      }),
    ).rejects.toMatchObject({ code: "CANCELLED" });

    await expect(
      translateText({
        reqId: 4,
        text: "   ",
        direction: "en-id",
        techSafe: true,
        tone: "casual",
      }),
    ).rejects.toMatchObject({ code: "EMPTY_INPUT" });
  });

  it("handles wordbook upsert, filtering, 240-char cap, and deletion in MockBridge", async () => {
    const initial = await queryWordbook("", "all");
    expect(initial.totalCount).toBe(6);

    const todayOnly = await queryWordbook("", "today");
    expect(todayOnly.items.every((w) => w.group === "Today")).toBe(true);

    const upserted = await saveWord("Deprecated", "Updated meaning", undefined, "adj");
    expect(upserted.group).toBe("Today");
    expect(upserted.meaning).toBe("Updated meaning");

    const afterUpsert = await queryWordbook("", "all");
    expect(afterUpsert.totalCount).toBe(6);

    const longTerm = "a".repeat(260);
    const savedLong = await saveWord(longTerm, "Long term meaning");
    expect(Array.from(savedLong.term).length).toBe(240);

    await deleteWord(savedLong.id);
    const afterDelete = await queryWordbook("", "all");
    expect(afterDelete.totalCount).toBe(6);

    await expect(bulkDeleteWords([])).rejects.toMatchObject({ code: "INVALID_INPUT" });
    await expect(bulkDeleteWords([101, 0])).rejects.toMatchObject({ code: "INVALID_INPUT" });
    const removedCount = await bulkDeleteWords([101, 102]);
    expect(removedCount).toBe(2);
    const afterBulk = await queryWordbook("", "all");
    expect(afterBulk.totalCount).toBe(4);

    // Compact mode is a safe no-op in MockBridge.
    await expect(setWindowCompactMode(true)).resolves.toBeUndefined();
  });

  it("supports limit/offset pagination, exact filtered totalCount, and hasMore in queryWordbook", async () => {
    for (let i = 1; i <= 30; i += 1) {
      await saveWord(`term-${String(i).padStart(2, "0")}`, `meaning-${i}`);
    }

    const page1 = await queryWordbook("", "all", 25, 0);
    expect(page1.items.length).toBe(25);
    expect(page1.totalCount).toBe(36);
    expect(page1.hasMore).toBe(true);

    const page2 = await queryWordbook("", "all", 25, 25);
    expect(page2.items.length).toBe(11);
    expect(page2.totalCount).toBe(36);
    expect(page2.hasMore).toBe(false);

    const filteredToday = await queryWordbook("term-", "today", 25, 0);
    expect(filteredToday.totalCount).toBe(30);
    expect(filteredToday.items.length).toBe(25);
    expect(filteredToday.hasMore).toBe(true);
  });

  it("persists config, edge dock clamping, pin, copy, and ocr in MockBridge", async () => {
    const cfg = await getConfig();
    expect(cfg.openAtLogin).toBe(false);
    expect(cfg.edgeDock.side).toBe("right");
    expect(cfg.aiProvider.endpoint).toBe("");
    expect(cfg.aiProvider.model).toBe("");

    await setEdgeDockState({
      enabled: true,
      side: "left",
      yRatio: 1.5,
      idleEdgePeek: true,
    });
    const dock = await getEdgeDockState();
    expect(dock).toEqual({
      enabled: true,
      side: "left",
      yRatio: 0.92,
      idleEdgePeek: true,
    });

    const nextCfg = createDefaultConfig();
    nextCfg.theme = "light";
    nextCfg.openAtLogin = true;
    const savedCfg = await saveConfig(nextCfg);
    expect(savedCfg.theme).toBe("light");
    expect(savedCfg.openAtLogin).toBe(true);

    await setWindowPinned(true);
    await minimizeToEdgeDock();
    await copyCleanText("Translated text");
    expect(getMockRuntimeSnapshot()).toEqual({
      pinned: true,
      minimized: true,
      lastCopiedText: "Translated text",
    });

    const ocrText = await triggerSnapOcr();
    expect(ocrText.length).toBeGreaterThan(0);
  });

  it("tracks API keys per provider and preserves redacted hasApiKey in MockBridge", async () => {
    await expect(setApiKey("   ")).rejects.toMatchObject({ code: "EMPTY_INPUT" });

    // Save a key for Gemini
    const geminiCfg = createDefaultConfig();
    geminiCfg.aiProvider.provider = "gemini";
    geminiCfg.aiProvider.endpoint = "https://generativelanguage.googleapis.com";
    await saveConfig(geminiCfg);

    const saved = await setApiKey("sk-mock-gemini");
    expect(saved.aiProvider.apiKey).toBe("");
    expect(saved.aiProvider.hasApiKey).toBe(true);

    // Editing another field on Gemini preserves its key
    geminiCfg.aiProvider.model = "gemini-2.5-flash";
    geminiCfg.aiProvider.apiKey = "";
    const afterSameProviderSave = await saveConfig(geminiCfg);
    expect(afterSameProviderSave.aiProvider.apiKey).toBe("");
    expect(afterSameProviderSave.aiProvider.hasApiKey).toBe(true);

    // Switching to Groq reports hasApiKey=false because keys are per provider
    const groqCfg = createDefaultConfig();
    groqCfg.aiProvider.provider = "openai-compatible";
    groqCfg.aiProvider.endpoint = "https://api.groq.com/openai/v1";
    const afterSwitchToGroq = await saveConfig(groqCfg);
    expect(afterSwitchToGroq.aiProvider.hasApiKey).toBe(false);

    // Switching back to Gemini restores hasApiKey=true
    const backToGemini = await saveConfig(geminiCfg);
    expect(backToGemini.aiProvider.hasApiKey).toBe(true);

    const cleared = await clearApiKey();
    expect(cleared.aiProvider.apiKey).toBe("");
    expect(cleared.aiProvider.hasApiKey).toBe(false);
  });

  it("lists dynamic provider models in MockBridge and returns empty list for gtx/deepl", async () => {
    const gtxModels = await listProviderModels();
    expect(gtxModels).toEqual({ providerLabel: "Google GTX", models: [] });

    const deeplCfg = createDefaultConfig();
    deeplCfg.aiProvider.provider = "deepl";
    deeplCfg.aiProvider.endpoint = "";
    await saveConfig(deeplCfg);
    expect(await listProviderModels()).toEqual({ providerLabel: "DeepL", models: [] });

    const presetCases = [
      { provider: "openai-compatible" as const, endpoint: "https://api.groq.com/openai/v1", label: "Groq" },
      { provider: "gemini" as const, endpoint: "https://generativelanguage.googleapis.com", label: "Gemini" },
      { provider: "openai-compatible" as const, endpoint: "https://api.deepseek.com/v1", label: "DeepSeek" },
      { provider: "openai-compatible" as const, endpoint: "https://openrouter.ai/api/v1", label: "OpenRouter" },
      { provider: "openai-compatible" as const, endpoint: "https://api.openai.com/v1", label: "OpenAI" },
      { provider: "ollama" as const, endpoint: "http://localhost:11434", label: "Ollama" },
    ];

    for (const tc of presetCases) {
      const cfg = createDefaultConfig();
      cfg.aiProvider.provider = tc.provider;
      cfg.aiProvider.endpoint = tc.endpoint;
      await saveConfig(cfg);
      const res = await listProviderModels();
      expect(res.providerLabel).toBe(tc.label);
      expect(res.models.length).toBeGreaterThan(0);
    }
  });

  it("defaults fallbackToGtx to true, persists false, and mocks testAiProvider cleanly", async () => {
    const initial = await getConfig();
    expect(initial.aiProvider.fallbackToGtx).toBe(true);

    const gtxTest = await testAiProvider();
    expect(gtxTest).toMatchObject({
      providerLabel: "Google GTX",
      model: "",
      sampleOutput: "Halo dunia",
    });
    expect(gtxTest.latencyMs).toBeGreaterThan(0);

    const edited = createDefaultConfig();
    edited.aiProvider.provider = "openai-compatible";
    edited.aiProvider.endpoint = "https://api.groq.com/openai/v1";
    edited.aiProvider.model = "llama-3.3-70b-versatile";
    edited.aiProvider.fallbackToGtx = false;

    const saved = await saveConfig(edited);
    expect(saved.aiProvider.fallbackToGtx).toBe(false);

    const groqTest = await testAiProvider();
    expect(groqTest.providerLabel).toBe("Groq");
    expect(groqTest.model).toBe("llama-3.3-70b-versatile");

    const translated = await translateText({
      reqId: 50,
      text: "Hello world",
      direction: "en-id",
      techSafe: true,
      tone: "casual",
    });
    expect(translated.providerUsed).toBe("Groq");
    expect(translated.usedFallback).toBe(false);
  });

  it("routes all commands through Tauri invoke when __TAURI_INTERNALS__ is present", async () => {
    setTauriInternals();
    expect(isTauriRuntime()).toBe(true);

    mockedInvoke.mockResolvedValueOnce({
      reqId: 9,
      translatedText: "Halo dunia",
      detectedDirection: "en-id",
    });

    const req = {
      reqId: 9,
      text: "Hello world",
      direction: "en-id" as const,
      techSafe: true,
      tone: "casual" as const,
    };
    const res = await translateText(req);
    expect(res.translatedText).toBe("Halo dunia");
    expect(mockedInvoke).toHaveBeenCalledWith("translate_text", { req });

    mockedInvoke.mockRejectedValueOnce({
      code: "ELEVATED_WINDOW_RESTRICTED",
      message: "Elevated window blocked clipboard access.",
    });
    await expect(triggerSnapOcr()).rejects.toEqual({
      code: "ELEVATED_WINDOW_RESTRICTED",
      message: "Elevated window blocked clipboard access.",
    });

    mockedInvoke.mockResolvedValueOnce(2);
    await expect(bulkDeleteWords([101, 102])).resolves.toBe(2);
    expect(mockedInvoke).toHaveBeenCalledWith("bulk_delete_words", { ids: [101, 102] });

    mockedInvoke.mockResolvedValueOnce(undefined);
    await expect(setWindowCompactMode(true)).resolves.toBeUndefined();
    expect(mockedInvoke).toHaveBeenCalledWith("set_window_compact_mode", { compact: true });

    mockedInvoke.mockResolvedValueOnce({ items: [], totalCount: 40, hasMore: true });
    await expect(queryWordbook("abc", "today", 25, 25)).resolves.toEqual({
      items: [],
      totalCount: 40,
      hasMore: true,
    });
    expect(mockedInvoke).toHaveBeenCalledWith("query_wordbook", {
      query: "abc",
      filter: "today",
      limit: 25,
      offset: 25,
    });

    const redactedWithKey = createDefaultConfig();
    redactedWithKey.aiProvider.hasApiKey = true;
    mockedInvoke.mockResolvedValueOnce(redactedWithKey);
    await expect(setApiKey("sk-live-key")).resolves.toMatchObject({
      aiProvider: { apiKey: "", hasApiKey: true },
    });
    expect(mockedInvoke).toHaveBeenCalledWith("set_api_key", { apiKey: "sk-live-key" });

    const redactedCleared = createDefaultConfig();
    mockedInvoke.mockResolvedValueOnce(redactedCleared);
    await expect(clearApiKey()).resolves.toMatchObject({
      aiProvider: { apiKey: "", hasApiKey: false },
    });
    expect(mockedInvoke).toHaveBeenCalledWith("clear_api_key", undefined);

    const probeResult = {
      providerLabel: "DeepL",
      model: "",
      latencyMs: 185,
      sampleOutput: "Halo dunia",
    };
    mockedInvoke.mockResolvedValueOnce(probeResult);
    await expect(testAiProvider()).resolves.toEqual(probeResult);
    expect(mockedInvoke).toHaveBeenCalledWith("test_ai_provider", undefined);

    const modelsResult = {
      providerLabel: "Groq",
      models: [{ id: "llama-3.3-70b-versatile", label: "Llama 3.3 70B", ownedBy: "Meta" }],
    };
    mockedInvoke.mockResolvedValueOnce(modelsResult);
    await expect(listProviderModels()).resolves.toEqual(modelsResult);
    expect(mockedInvoke).toHaveBeenCalledWith("list_provider_models", undefined);
  });

  it("normalizes unknown errors cleanly without suppressing context", () => {
    expect(normalizeGlissError(new Error("Network down"))).toEqual({
      code: "INTERNAL",
      message: "Network down",
    });
    expect(normalizeGlissError("Custom failure")).toEqual({
      code: "INTERNAL",
      message: "Custom failure",
    });
  });
});
