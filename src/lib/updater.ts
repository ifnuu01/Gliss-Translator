import { createSignal } from "solid-js";
import type { DownloadEvent } from "@tauri-apps/plugin-updater";
import packageJson from "../../package.json";
import { isTauriRuntime } from "./ipc";

export type UpdaterStatus =
  | "idle"
  | "checking"
  | "up-to-date"
  | "available"
  | "downloading"
  | "ready-to-restart"
  | "error";

export interface UpdateMetadata {
  version: string;
  currentVersion?: string;
  date?: string;
  body?: string;
}

export interface UpdaterState {
  status: UpdaterStatus;
  currentVersion: string;
  availableUpdate: UpdateMetadata | null;
  downloadedBytes: number;
  contentLength: number | null;
  progressPercent: number | null;
  errorMessage: string | null;
  lastCheckedAt: number | null;
}

export interface CheckForUpdatesOptions {
  silent?: boolean;
  timeoutMs?: number;
}

interface UpdateLike {
  available?: boolean;
  version: string;
  currentVersion?: string;
  date?: string;
  body?: string;
  download?: (onEvent?: (progress: DownloadEvent) => void) => Promise<void>;
  install?: (options?: { restartAfterInstall?: boolean }) => Promise<void>;
  downloadAndInstall?: (
    onEvent?: (progress: DownloadEvent) => void,
    options?: { restartAfterInstall?: boolean },
  ) => Promise<void>;
  close?: () => Promise<void>;
}

export const DEFAULT_CHECK_TIMEOUT_MS = 15_000;
const FALLBACK_APP_VERSION =
  typeof packageJson.version === "string" && packageJson.version.trim().length > 0
    ? packageJson.version.trim()
    : "0.0.0";

function createInitialUpdaterState(): UpdaterState {
  return {
    status: "idle",
    currentVersion: FALLBACK_APP_VERSION,
    availableUpdate: null,
    downloadedBytes: 0,
    contentLength: null,
    progressPercent: null,
    errorMessage: null,
    lastCheckedAt: null,
  };
}

const [updaterStateSignal, setUpdaterStateSignal] = createSignal<UpdaterState>(
  createInitialUpdaterState(),
);

export const updaterState = updaterStateSignal;

let pendingUpdate: UpdateLike | null = null;
let pendingUpdateInstalled = false;
let activeCheckPromise: Promise<UpdaterState> | null = null;
let activeDownloadPromise: Promise<UpdaterState> | null = null;

function patchUpdaterState(patch: Partial<UpdaterState>): UpdaterState {
  let next!: UpdaterState;
  setUpdaterStateSignal((prev) => {
    next = { ...prev, ...patch };
    return next;
  });
  return next;
}

export function computeProgressPercent(
  downloaded: number,
  contentLength: number | null | undefined,
): number | null {
  if (contentLength == null || !Number.isFinite(contentLength) || contentLength <= 0) {
    return null;
  }
  if (!Number.isFinite(downloaded) || downloaded <= 0) {
    return 0;
  }
  return Math.min(100, Math.max(0, Math.round((downloaded / contentLength) * 100)));
}

export function formatUpdaterError(err: unknown): string {
  const raw =
    err instanceof Error
      ? err.message
      : typeof err === "string"
        ? err
        : "Unable to complete update check.";
  const normalized = raw.trim();
  const lower = normalized.toLowerCase();

  if (lower.includes("timed out") || lower.includes("timeout")) {
    return "Update check timed out. Check your connection and try again.";
  }
  if (
    lower.includes("network") ||
    lower.includes("offline") ||
    lower.includes("failed to fetch") ||
    lower.includes("dns") ||
    lower.includes("error sending request") ||
    lower.includes("unreachable")
  ) {
    return "Could not reach the update server. Check your internet connection and try again.";
  }
  if (lower.includes("404") || lower.includes("not found")) {
    return "No published update manifest was found yet.";
  }
  if (lower.includes("signature") || lower.includes("pubkey")) {
    return "Update signature verification failed. Please download the latest installer manually.";
  }
  return normalized.length > 0 ? normalized : "Unable to complete update check.";
}

function withTimeout<T>(promise: Promise<T>, timeoutMs: number): Promise<T> {
  if (!Number.isFinite(timeoutMs) || timeoutMs <= 0) {
    return promise;
  }
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => {
      reject(new Error("Update check timed out."));
    }, timeoutMs);

    promise.then(
      (value) => {
        clearTimeout(timer);
        resolve(value);
      },
      (err: unknown) => {
        clearTimeout(timer);
        reject(err);
      },
    );
  });
}

function closePendingUpdateSilently(update: UpdateLike | null): void {
  if (!update || typeof update.close !== "function") {
    return;
  }
  void update.close().catch(() => {
    // Best-effort cleanup of backend resource.
  });
}

export async function loadAppVersion(): Promise<string> {
  if (!isTauriRuntime()) {
    return updaterStateSignal().currentVersion;
  }
  try {
    const { getVersion } = await import("@tauri-apps/api/app");
    const version = (await getVersion()).trim();
    if (version.length > 0) {
      patchUpdaterState({ currentVersion: version });
      return version;
    }
  } catch {
    // Fall back to package.json version when running in a partial runtime or test harness.
  }
  return updaterStateSignal().currentVersion;
}

export async function checkForUpdates(
  options: CheckForUpdatesOptions = {},
): Promise<UpdaterState> {
  const silent = options.silent === true;
  const timeoutMs = options.timeoutMs ?? DEFAULT_CHECK_TIMEOUT_MS;
  const current = updaterStateSignal();

  if (current.status === "checking" || current.status === "downloading") {
    return activeCheckPromise ?? current;
  }

  if (silent && (current.status === "available" || current.status === "ready-to-restart")) {
    return current;
  }

  if (!isTauriRuntime()) {
    if (silent) {
      return patchUpdaterState({
        status: "idle",
        errorMessage: null,
      });
    }
    return patchUpdaterState({
      status: "error",
      errorMessage: "Updates are only available in the Gliss desktop app.",
    });
  }

  const runCheck = async (): Promise<UpdaterState> => {
    if (!silent) {
      patchUpdaterState({
        status: "checking",
        errorMessage: null,
      });
    }

    try {
      const { check } = await import("@tauri-apps/plugin-updater");
      const result = (await withTimeout(
        check({ timeout: timeoutMs }),
        timeoutMs,
      )) as UpdateLike | null;

      const checkedAt = Date.now();
      if (!result || result.available === false) {
        closePendingUpdateSilently(pendingUpdate);
        pendingUpdate = null;
        pendingUpdateInstalled = false;
        return patchUpdaterState({
          status: "up-to-date",
          availableUpdate: null,
          downloadedBytes: 0,
          contentLength: null,
          progressPercent: null,
          errorMessage: null,
          lastCheckedAt: checkedAt,
        });
      }

      if (pendingUpdate && pendingUpdate !== result) {
        closePendingUpdateSilently(pendingUpdate);
      }
      pendingUpdate = result;
      pendingUpdateInstalled = false;

      return patchUpdaterState({
        status: "available",
        currentVersion: result.currentVersion?.trim() || updaterStateSignal().currentVersion,
        availableUpdate: {
          version: result.version,
          currentVersion: result.currentVersion,
          date: result.date,
          body: typeof result.body === "string" ? result.body : undefined,
        },
        downloadedBytes: 0,
        contentLength: null,
        progressPercent: null,
        errorMessage: null,
        lastCheckedAt: checkedAt,
      });
    } catch (err: unknown) {
      if (silent) {
        return patchUpdaterState({
          status: "idle",
          errorMessage: null,
        });
      }
      return patchUpdaterState({
        status: "error",
        errorMessage: formatUpdaterError(err),
      });
    } finally {
      activeCheckPromise = null;
    }
  };

  activeCheckPromise = runCheck();
  return activeCheckPromise;
}

export async function downloadUpdate(): Promise<UpdaterState> {
  const current = updaterStateSignal();
  if (current.status === "downloading") {
    return activeDownloadPromise ?? current;
  }
  if (!pendingUpdate || !isTauriRuntime()) {
    return current;
  }

  const targetUpdate = pendingUpdate;
  const runDownload = async (): Promise<UpdaterState> => {
    let downloadedBytes = 0;
    let contentLength: number | null = null;

    patchUpdaterState({
      status: "downloading",
      downloadedBytes: 0,
      contentLength: null,
      progressPercent: null,
      errorMessage: null,
    });

    const handleDownloadEvent = (event: DownloadEvent): void => {
      switch (event.event) {
        case "Started": {
          const total = event.data.contentLength;
          contentLength =
            typeof total === "number" && Number.isFinite(total) && total > 0
              ? total
              : null;
          patchUpdaterState({
            contentLength,
            progressPercent: computeProgressPercent(downloadedBytes, contentLength),
          });
          break;
        }
        case "Progress": {
          const chunk = event.data.chunkLength;
          if (typeof chunk === "number" && Number.isFinite(chunk) && chunk > 0) {
            downloadedBytes += chunk;
          }
          patchUpdaterState({
            downloadedBytes,
            progressPercent: computeProgressPercent(downloadedBytes, contentLength),
          });
          break;
        }
        case "Finished": {
          patchUpdaterState({
            progressPercent: 100,
          });
          break;
        }
      }
    };

    try {
      if (typeof targetUpdate.download === "function") {
        await targetUpdate.download(handleDownloadEvent);
        pendingUpdateInstalled = false;
      } else if (typeof targetUpdate.downloadAndInstall === "function") {
        await targetUpdate.downloadAndInstall(handleDownloadEvent);
        pendingUpdateInstalled = true;
      } else {
        throw new Error("Update package downloader is unavailable.");
      }

      return patchUpdaterState({
        status: "ready-to-restart",
        progressPercent: 100,
        errorMessage: null,
      });
    } catch (err: unknown) {
      return patchUpdaterState({
        status: "error",
        errorMessage: formatUpdaterError(err),
      });
    } finally {
      activeDownloadPromise = null;
    }
  };

  activeDownloadPromise = runDownload();
  return activeDownloadPromise;
}

export async function installAndRelaunch(): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }

  try {
    if (
      pendingUpdate &&
      !pendingUpdateInstalled &&
      typeof pendingUpdate.install === "function"
    ) {
      await pendingUpdate.install();
      pendingUpdateInstalled = true;
    }
    const { relaunch } = await import("@tauri-apps/plugin-process");
    await relaunch();
  } catch (err: unknown) {
    patchUpdaterState({
      status: "error",
      errorMessage: formatUpdaterError(err),
    });
  }
}

export function resetUpdaterState(): void {
  closePendingUpdateSilently(pendingUpdate);
  pendingUpdate = null;
  pendingUpdateInstalled = false;
  activeCheckPromise = null;
  activeDownloadPromise = null;
  setUpdaterStateSignal(createInitialUpdaterState());
}
