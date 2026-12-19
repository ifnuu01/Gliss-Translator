import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as ipc from "../../lib/ipc";
import { createDefaultConfig } from "../../lib/types";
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
});
