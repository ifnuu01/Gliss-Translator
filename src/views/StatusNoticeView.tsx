import { Show, createSignal, onCleanup, onMount, type Component } from "solid-js";
import { BottomCapsuleBar } from "../components/BottomCapsuleBar";
import { HeaderBar } from "../components/HeaderBar";
import { normalizeGlossaError, triggerSnapOcr } from "../lib/ipc";
import type { Direction, GlossaError } from "../lib/types";

export type StatusNoticeMode = "ready" | "elevated";

export interface StatusNoticeViewProps {
  mode: StatusNoticeMode;
  techSafe?: boolean;
  onTechSafeChange?: (next: boolean) => void;
  pinned?: boolean;
  onPinnedChange?: (next: boolean) => void;
  onStartTyping?: (direction: Direction) => void;
  onBackToTranslate?: () => void;
  onSnapOcrResult?: (ocrText: string) => void;
  onSnapOcrError?: (error: GlossaError) => void;
}

export const StatusNoticeView: Component<StatusNoticeViewProps> = (props) => {
  const [localTechSafe, setLocalTechSafe] = createSignal<boolean>(props.techSafe ?? true);
  const [localPinned, setLocalPinned] = createSignal<boolean>(props.pinned ?? false);
  const [ocrPending, setOcrPending] = createSignal<boolean>(false);
  const [ocrError, setOcrError] = createSignal<string | null>(null);

  const techSafe = (): boolean => props.techSafe ?? localTechSafe();
  const pinned = (): boolean => props.pinned ?? localPinned();

  const handleTechSafeChange = (next: boolean): void => {
    setLocalTechSafe(next);
    props.onTechSafeChange?.(next);
  };

  const handlePinnedChange = (next: boolean): void => {
    setLocalPinned(next);
    props.onPinnedChange?.(next);
  };

  const handleStartTyping = (): void => {
    if (props.onStartTyping) {
      props.onStartTyping("id-en");
      return;
    }
    props.onBackToTranslate?.();
  };

  const handleTriggerSnapOcr = async (): Promise<void> => {
    if (ocrPending()) {
      return;
    }
    setOcrPending(true);
    setOcrError(null);
    try {
      const capturedText = await triggerSnapOcr();
      props.onSnapOcrResult?.(capturedText);
    } catch (err: unknown) {
      const normalized = normalizeGlossaError(err);
      if (normalized.code !== "OCR_CANCELLED") {
        setOcrError(normalized.message);
        props.onSnapOcrError?.(normalized);
      }
    } finally {
      setOcrPending(false);
    }
  };

  onMount(() => {
    const handleKeyDown = (event: KeyboardEvent): void => {
      if (event.key === "Escape") {
        event.preventDefault();
        props.onBackToTranslate?.();
        return;
      }

      if (
        props.mode === "elevated" &&
        event.altKey &&
        event.shiftKey &&
        event.key.toLowerCase() === "q"
      ) {
        event.preventDefault();
        void handleTriggerSnapOcr();
        return;
      }

      if (event.key === "Enter" && !event.shiftKey) {
        const active = document.activeElement;
        const target = event.target;
        const isButtonActive =
          active instanceof Element &&
          active.closest('button, [role="button"], [role="switch"], [role="radio"]') !== null;
        const isButtonTarget =
          target instanceof Element &&
          target.closest('button, [role="button"], [role="switch"], [role="radio"]') !== null;
        if (isButtonActive || isButtonTarget) {
          return;
        }
        event.preventDefault();
        if (props.mode === "elevated") {
          void handleTriggerSnapOcr();
        } else {
          handleStartTyping();
        }
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    onCleanup(() => {
      window.removeEventListener("keydown", handleKeyDown);
    });
  });

  const isElevated = (): boolean => props.mode === "elevated";

  return (
    <div
      data-testid={`status-notice-${props.mode}`}
      class="raycast-window w-full h-full flex flex-col overflow-hidden text-left"
    >
      <HeaderBar
        title={isElevated() ? "Elevated Window Notice" : "Ready to Translate"}
        showToneDrawer={false}
        techSafe={techSafe()}
        onTechSafeChange={handleTechSafeChange}
        pinned={pinned()}
        onPinnedChange={handlePinnedChange}
        syncWindowPin={props.onPinnedChange === undefined}
      />

      <div class="p-4 flex-1 min-h-0 overflow-y-auto flex flex-col justify-center">
        <Show
          when={isElevated()}
          fallback={
            <div class="raycast-split-pane p-5">
              <div class="text-[14px] font-medium" style={{ color: "var(--text-primary)" }}>
                No text selected
              </div>
              <p class="text-[13px] leading-relaxed mt-1.5" style={{ color: "var(--text-muted)" }}>
                Select text in any application and press{" "}
                <span class="raycast-keycap">Alt+Q</span>, or start typing directly in Translate.
              </p>
            </div>
          }
        >
          <div
            role="alert"
            data-testid="elevated-alert-card"
            class="rounded-[12px] p-4 border flex items-start gap-3"
            style={{
              "background-color": "var(--error-bg)",
              "border-color": "rgba(248, 113, 113, 0.28)",
              color: "var(--error-text)",
            }}
          >
            <svg
              aria-hidden="true"
              class="shrink-0 mt-0.5"
              width="16"
              height="16"
              viewBox="0 0 16 16"
              fill="none"
              stroke="currentColor"
              stroke-width="1.6"
              stroke-linecap="round"
              stroke-linejoin="round"
            >
              <path d="M8 2.2L14.2 13H1.8L8 2.2Z" />
              <path d="M8 6.3v3.2M8 11.4h.01" />
            </svg>
            <div class="min-w-0">
              <div class="text-[13.5px] font-semibold">
                Selection capture is restricted on Administrator windows
              </div>
              <p class="text-[12.5px] leading-relaxed mt-1 opacity-90">
                Windows blocks automatic clipboard access on elevated apps. Use Snap OCR (
                <span class="font-mono">Alt+Shift+Q</span>) to capture screen text directly.
              </p>
              <Show when={ocrError()}>
                {(message) => (
                  <p class="text-[12px] mt-2 font-medium" style={{ color: "var(--error-text)" }}>
                    {message()}
                  </p>
                )}
              </Show>
            </div>
          </div>
        </Show>
      </div>

      <BottomCapsuleBar
        onBack={() => props.onBackToTranslate?.()}
        backLabel="Back to Translate"
        primaryActionLabel={
          isElevated()
            ? ocrPending()
              ? "Capturing..."
              : "Snap OCR"
            : "Start Typing (ID to EN)"
        }
        primaryActionKeycaps={isElevated() ? ["Alt+Shift+Q"] : ["↵"]}
        primaryActionDisabled={isElevated() && ocrPending()}
        onPrimaryAction={() => {
          if (isElevated()) {
            void handleTriggerSnapOcr();
          } else {
            handleStartTyping();
          }
        }}
      />
    </div>
  );
};
