import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import type { DownloadEvent } from "@tauri-apps/plugin-updater";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import * as ipc from "../../lib/ipc";
import { createDefaultConfig } from "../../lib/types";
import {
  checkForUpdates,
  computeProgressPercent,
  resetUpdaterState,
  updaterState,
} from "../../lib/updater";
import { SettingsView } from "../SettingsView";

type EventCallback = (event: { payload?: unknown }) => void;

const mockedTauriListeners = new Map<string, EventCallback>();
const checkMock = vi.fn();
const relaunchMock = vi.fn();
const getVersionMock = vi.fn();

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

vi.mock("@tauri-apps/api/app", () => ({
  getVersion: () => getVersionMock(),
}));

vi.mock("@tauri-apps/plugin-updater", () => ({
  check: (...args: unknown[]) => checkMock(...args),
}));

vi.mock("@tauri-apps/plugin-process", () => ({
  relaunch: () => relaunchMock(),
}));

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

describe("Updater helper, SettingsView About & Updates, and App integration", () => {
  beforeEach(() => {
    ipc.resetMockBridgeState();
    resetUpdaterState();
    mockedTauriListeners.clear();
    checkMock.mockReset();
    relaunchMock.mockReset();
    getVersionMock.mockReset();
    getVersionMock.mockResolvedValue("0.1.3");
    relaunchMock.mockResolvedValue(undefined);
    vi.spyOn(ipc, "isTauriRuntime").mockReturnValue(true);
    vi.spyOn(ipc, "getConfig").mockResolvedValue(createDefaultConfig());
    vi.spyOn(ipc, "queryWordbook").mockResolvedValue({ items: [], totalCount: 0 });
    vi.spyOn(ipc, "listOcrLanguages").mockResolvedValue([]);
  });

  afterEach(() => {
    cleanup();
    resetUpdaterState();
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("computes clamped progress percentages safely for valid and missing contentLength values", () => {
    expect(computeProgressPercent(0, undefined)).toBeNull();
    expect(computeProgressPercent(500, null)).toBeNull();
    expect(computeProgressPercent(500, 0)).toBeNull();
    expect(computeProgressPercent(500, -100)).toBeNull();
    expect(computeProgressPercent(500, Number.NaN)).toBeNull();
    expect(computeProgressPercent(Number.NaN, 1000)).toBe(0);
    expect(computeProgressPercent(-50, 1000)).toBe(0);
    expect(computeProgressPercent(250, 1000)).toBe(25);
    expect(computeProgressPercent(750, 1000)).toBe(75);
    expect(computeProgressPercent(1500, 1000)).toBe(100);
  });

  it("transitions cleanly from checking to up-to-date and shows app version", async () => {
    const deferredCheck = createDeferred<null>();
    checkMock.mockReturnValue(deferredCheck.promise);

    render(() => <SettingsView config={createDefaultConfig()} onBack={() => {}} />);

    await waitFor(() => {
      expect(screen.getByTestId("about-app-version").textContent).toBe("v0.1.3");
    });

    const checkBtn = screen.getByTestId("updater-check-btn") as HTMLButtonElement;
    await fireEvent.click(checkBtn);

    expect(screen.getByTestId("updater-status-text").textContent).toBe("Checking for updates...");
    expect((screen.getByTestId("updater-check-btn") as HTMLButtonElement).disabled).toBe(true);

    deferredCheck.resolve(null);

    await waitFor(() => {
      expect(screen.getByTestId("updater-status-text").textContent).toBe("You are up to date.");
    });
    expect(checkMock).toHaveBeenCalledTimes(1);
    expect((screen.getByTestId("updater-check-btn") as HTMLButtonElement).disabled).toBe(false);
  });

  it("displays available update version, release notes, determinate download progress, and restart flow", async () => {
    let emitProgress: ((event: DownloadEvent) => void) | undefined;
    const deferredDownload = createDeferred<void>();
    const installMock = vi.fn().mockResolvedValue(undefined);
    const closeMock = vi.fn().mockResolvedValue(undefined);

    checkMock.mockResolvedValue({
      available: true,
      currentVersion: "0.1.3",
      version: "0.2.0",
      body: "- Added automatic updates\n- Enabled single-instance lock",
      download: vi.fn((onEvent?: (event: DownloadEvent) => void) => {
        emitProgress = onEvent;
        return deferredDownload.promise;
      }),
      install: installMock,
      close: closeMock,
    });

    render(() => <SettingsView config={createDefaultConfig()} onBack={() => {}} />);

    await fireEvent.click(screen.getByTestId("updater-check-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("updater-status-text").textContent).toBe(
        "Update available: v0.2.0",
      );
    });
    expect(screen.getByTestId("updater-release-notes").textContent).toContain(
      "Added automatic updates",
    );
    expect(screen.getByTestId("updater-release-notes").textContent).toContain(
      "Enabled single-instance lock",
    );

    await fireEvent.click(screen.getByTestId("updater-download-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("updater-progress-bar")).toBeTruthy();
    });

    emitProgress?.({ event: "Started", data: { contentLength: 1000 } });
    emitProgress?.({ event: "Progress", data: { chunkLength: 250 } });

    await waitFor(() => {
      const bar = screen.getByTestId("updater-progress-bar");
      expect(bar.getAttribute("aria-valuenow")).toBe("25");
      expect(screen.getByTestId("updater-status-text").textContent).toBe(
        "Downloading update... 25%",
      );
    });

    emitProgress?.({ event: "Progress", data: { chunkLength: 500 } });

    await waitFor(() => {
      expect(screen.getByTestId("updater-progress-bar").getAttribute("aria-valuenow")).toBe("75");
    });

    emitProgress?.({ event: "Finished" });
    deferredDownload.resolve(undefined);

    await waitFor(() => {
      expect(screen.getByTestId("updater-restart-btn")).toBeTruthy();
      expect(screen.getByTestId("updater-status-text").textContent).toBe(
        "Gliss v0.2.0 is ready to install.",
      );
    });

    await fireEvent.click(screen.getByTestId("updater-restart-btn"));

    await waitFor(() => {
      expect(installMock).toHaveBeenCalledTimes(1);
      expect(relaunchMock).toHaveBeenCalledTimes(1);
    });
  });

  it("renders indeterminate progress safely when contentLength is missing or zero", async () => {
    let emitProgress: ((event: DownloadEvent) => void) | undefined;
    const deferredDownload = createDeferred<void>();

    checkMock.mockResolvedValue({
      available: true,
      currentVersion: "0.1.3",
      version: "0.2.1",
      download: vi.fn((onEvent?: (event: DownloadEvent) => void) => {
        emitProgress = onEvent;
        return deferredDownload.promise;
      }),
      install: vi.fn().mockResolvedValue(undefined),
    });

    render(() => <SettingsView config={createDefaultConfig()} onBack={() => {}} />);

    await fireEvent.click(screen.getByTestId("updater-check-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("updater-download-btn")).toBeTruthy();
    });

    await fireEvent.click(screen.getByTestId("updater-download-btn"));
    emitProgress?.({ event: "Started", data: { contentLength: 0 } });
    emitProgress?.({ event: "Progress", data: { chunkLength: 2048 } });

    await waitFor(() => {
      expect(screen.getByTestId("updater-progress-indeterminate")).toBeTruthy();
      expect(screen.getByTestId("updater-status-text").textContent).toBe("Downloading update...");
      expect(screen.getByTestId("settings-about-updates").textContent).not.toContain("NaN");
    });

    deferredDownload.resolve(undefined);
    await waitFor(() => {
      expect(screen.getByTestId("updater-restart-btn")).toBeTruthy();
    });
  });

  it("handles offline errors gracefully for manual checks and swallows silent startup errors", async () => {
    checkMock.mockRejectedValueOnce(new Error("Network offline: error sending request"));
    const silentState = await checkForUpdates({ silent: true });
    expect(silentState.status).toBe("idle");
    expect(silentState.errorMessage).toBeNull();

    checkMock.mockRejectedValueOnce(new Error("Network offline: error sending request"));
    render(() => <SettingsView config={createDefaultConfig()} onBack={() => {}} />);

    await fireEvent.click(screen.getByTestId("updater-check-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("updater-error-banner").textContent).toContain(
        "Could not reach the update server",
      );
    });
    expect((screen.getByTestId("updater-check-btn") as HTMLButtonElement).disabled).toBe(false);
  });

  it("surfaces a friendly timeout error when update check exceeds timeoutMs", async () => {
    vi.useFakeTimers();
    checkMock.mockReturnValue(new Promise(() => {}));

    const promise = checkForUpdates({ silent: false, timeoutMs: 500 });
    await vi.advanceTimersByTimeAsync(500);
    const result = await promise;

    expect(result.status).toBe("error");
    expect(result.errorMessage).toBe(
      "Update check timed out. Check your connection and try again.",
    );
  });

  it("falls back safely outside Tauri runtime without throwing", async () => {
    vi.spyOn(ipc, "isTauriRuntime").mockReturnValue(false);

    const silentResult = await checkForUpdates({ silent: true });
    expect(silentResult.status).toBe("idle");
    expect(silentResult.errorMessage).toBeNull();

    const manualResult = await checkForUpdates({ silent: false });
    expect(manualResult.status).toBe("error");
    expect(manualResult.errorMessage).toBe("Updates are only available in the Gliss desktop app.");
    expect(checkMock).not.toHaveBeenCalled();
  });

  it("ignores duplicate concurrent check requests while a check is already running", async () => {
    const deferredCheck = createDeferred<null>();
    checkMock.mockReturnValue(deferredCheck.promise);

    const p1 = checkForUpdates({ silent: false });
    const p2 = checkForUpdates({ silent: false });
    const p3 = checkForUpdates({ silent: false });

    expect(updaterState().status).toBe("checking");
    deferredCheck.resolve(null);

    const [r1, r2, r3] = await Promise.all([p1, p2, p3]);
    expect(checkMock).toHaveBeenCalledTimes(1);
    expect(r1.status).toBe("up-to-date");
    expect(r2.status).toBe("up-to-date");
    expect(r3.status).toBe("up-to-date");
  });

  it("routes gliss://check-updates tray event in App to Settings and triggers update check", async () => {
    // First call is silent startup check; second call is triggered by gliss://check-updates.
    checkMock.mockResolvedValue(null);

    render(() => <App />);

    await waitFor(() => {
      expect(mockedTauriListeners.has("gliss://check-updates")).toBe(true);
    });

    const checkEvent = mockedTauriListeners.get("gliss://check-updates");
    checkEvent?.({});

    const shell = screen.getByTestId("gliss-app-shell");
    await waitFor(() => {
      expect(shell.getAttribute("data-active-view")).toBe("settings");
      expect(screen.getByTestId("updater-status-text").textContent).toBe("You are up to date.");
    });
    expect(checkMock).toHaveBeenCalled();
  });
});
