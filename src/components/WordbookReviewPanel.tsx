import {
  Show,
  createSignal,
  onCleanup,
  onMount,
  type Component,
} from "solid-js";
import { ScrollMaskArea } from "./ScrollMaskArea";
import {
  getDueReviewCards,
  normalizeGlossaError,
  submitWordReview,
} from "../lib/ipc";
import { getLanguageShortCode, getTtsLangTag } from "../lib/languages";
import type { ReviewRating, WordEntry } from "../lib/types";

export interface WordbookReviewPanelProps {
  onClose: () => void;
  onReviewed?: () => void;
}

function speakCardTerm(term: string, sourceLang?: string): boolean {
  const cleaned = term.trim();
  if (cleaned.length === 0) {
    return false;
  }
  if (
    typeof window === "undefined" ||
    typeof window.speechSynthesis === "undefined" ||
    typeof window.speechSynthesis.speak !== "function" ||
    typeof SpeechSynthesisUtterance === "undefined"
  ) {
    return false;
  }
  try {
    const utterance = new SpeechSynthesisUtterance(cleaned);
    utterance.lang = getTtsLangTag(sourceLang ?? "en");
    if (typeof window.speechSynthesis.cancel === "function") {
      window.speechSynthesis.cancel();
    }
    window.speechSynthesis.speak(utterance);
    return true;
  } catch {
    return false;
  }
}

export const WordbookReviewPanel: Component<WordbookReviewPanelProps> = (props) => {
  const [queue, setQueue] = createSignal<WordEntry[]>([]);
  const [loading, setLoading] = createSignal(true);
  const [revealed, setRevealed] = createSignal(false);
  const [isSubmitting, setIsSubmitting] = createSignal(false);
  const [errorMessage, setErrorMessage] = createSignal<string | null>(null);
  const [reviewedCount, setReviewedCount] = createSignal(0);

  let isDisposed = false;

  const currentCard = (): WordEntry | undefined => queue()[0];

  const loadDueCards = async (): Promise<void> => {
    setLoading(true);
    setErrorMessage(null);
    try {
      const payload = await getDueReviewCards(30);
      if (isDisposed) {
        return;
      }
      setQueue(payload.items);
      setRevealed(false);
    } catch (err: unknown) {
      if (!isDisposed) {
        setErrorMessage(normalizeGlossaError(err).message);
      }
    } finally {
      if (!isDisposed) {
        setLoading(false);
      }
    }
  };

  const handleRate = async (rating: ReviewRating): Promise<void> => {
    const card = currentCard();
    if (!card || !revealed() || isSubmitting()) {
      return;
    }

    setIsSubmitting(true);
    setErrorMessage(null);

    try {
      const updated = await submitWordReview(card.id, rating);
      if (isDisposed) {
        return;
      }
      setReviewedCount((count) => count + 1);
      setRevealed(false);
      setQueue((prev) => {
        const rest = prev.slice(1);
        return rating === "again" ? [...rest, updated] : rest;
      });
      props.onReviewed?.();
    } catch (err: unknown) {
      if (!isDisposed) {
        setErrorMessage(normalizeGlossaError(err).message);
      }
    } finally {
      if (!isDisposed) {
        setIsSubmitting(false);
      }
    }
  };

  onMount(() => {
    void loadDueCards();

    const handleKeyDown = (event: KeyboardEvent): void => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        props.onClose();
        return;
      }

      const card = currentCard();
      if (!card || loading() || isSubmitting()) {
        return;
      }

      if (event.key === " " && !revealed()) {
        event.preventDefault();
        setRevealed(true);
        return;
      }

      if (event.key.toLowerCase() === "s" && !event.ctrlKey && !event.metaKey && !event.altKey) {
        event.preventDefault();
        speakCardTerm(card.term, card.sourceLang);
        return;
      }

      if (revealed()) {
        if (event.key === "1") {
          event.preventDefault();
          void handleRate("again");
        } else if (event.key === "2") {
          event.preventDefault();
          void handleRate("good");
        } else if (event.key === "3") {
          event.preventDefault();
          void handleRate("easy");
        }
      }
    };

    window.addEventListener("keydown", handleKeyDown, true);
    onCleanup(() => {
      isDisposed = true;
      window.removeEventListener("keydown", handleKeyDown, true);
    });
  });

  return (
    <div data-testid="wb-review-panel" class="flex-1 min-h-0 flex flex-col">
      <ScrollMaskArea
        role="region"
        tabIndex={0}
        ariaLabel="Wordbook Flashcard Review"
        class="px-4 py-3 flex-1 min-h-0 flex flex-col justify-center"
      >
      <Show when={errorMessage()}>
        {(msg) => (
          <div
            role="alert"
            class="mb-3 rounded-[10px] px-3.5 py-2.5 border text-xs"
            style={{
              "background-color": "var(--error-bg)",
              "border-color": "var(--error-border)",
              color: "var(--error-text)",
            }}
          >
            {msg()}
          </div>
        )}
      </Show>

      <Show
        when={!loading()}
        fallback={
          <div
            role="status"
            aria-live="polite"
            class="raycast-split-pane p-5 space-y-3"
          >
            <div class="rc-skeleton-bar w-24" />
            <div class="rc-skeleton-bar rc-skeleton-delay-1 w-2/3" />
            <div class="rc-skeleton-bar rc-skeleton-delay-2 w-1/2" />
          </div>
        }
      >
        <Show
          when={currentCard()}
          fallback={
            <div
              data-testid="review-empty-state"
              class="raycast-split-pane p-6 text-center space-y-3"
            >
              <div
                class="text-[14.5px] font-semibold tracking-[-0.01em]"
                style={{ color: "var(--text-primary)" }}
              >
                All caught up for today
              </div>
              <p class="text-xs" style={{ color: "var(--text-muted)" }}>
                {reviewedCount() > 0
                  ? `Completed ${reviewedCount()} review ${reviewedCount() === 1 ? "pass" : "passes"} in this session.`
                  : "No saved words are due for review right now."}
              </p>
              <div class="pt-1 flex justify-center">
                <button
                  type="button"
                  data-testid="review-done-back-btn"
                  onClick={() => props.onClose()}
                  class="rc-pill-btn"
                >
                  <span>Back to Wordbook</span>
                  <span class="raycast-keycap" aria-hidden="true">
                    Esc
                  </span>
                </button>
              </div>
            </div>
          }
        >
          {(cardAccessor) => {
            const card = cardAccessor;
            const totalRemaining = () => queue().length;
            return (
              <div
                data-testid="review-card"
                class="raycast-split-pane p-5 flex flex-col justify-between gap-4"
              >
                <div class="flex items-center justify-between gap-2">
                  <div class="flex items-center gap-2 min-w-0">
                    <span
                      data-testid="review-progress-label"
                      class="text-[11.5px] font-medium"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {`1 of ${totalRemaining()} remaining`}
                    </span>
                    <span class="raycast-lang-pill">
                      {`${getLanguageShortCode(card().sourceLang ?? "en")} -> ${getLanguageShortCode(card().targetLang ?? "id")}`}
                    </span>
                  </div>

                  <button
                    type="button"
                    data-testid="review-speak-btn"
                    aria-label={`Listen to ${card().term}`}
                    onClick={() => speakCardTerm(card().term, card().sourceLang)}
                    class="rc-pill-btn"
                  >
                    <span>Listen</span>
                    <span class="raycast-keycap" aria-hidden="true">
                      S
                    </span>
                  </button>
                </div>

                <div class="py-2 space-y-1.5 text-center">
                  <div
                    data-testid="review-card-term"
                    dir="auto"
                    class="text-[20px] font-semibold tracking-[-0.015em] break-words"
                    style={{ color: "var(--text-primary)" }}
                  >
                    {card().term}
                  </div>
                  <Show when={card().phonetic.trim().length > 0 || card().pos.trim().length > 0}>
                    <div class="flex items-center justify-center gap-2 flex-wrap">
                      <Show when={card().phonetic.trim().length > 0}>
                        <span
                          class="text-xs font-mono"
                          style={{ color: "var(--text-muted)" }}
                        >
                          {card().phonetic}
                        </span>
                      </Show>
                      <Show when={card().pos.trim().length > 0}>
                        <span class="raycast-lang-pill">{card().pos}</span>
                      </Show>
                    </div>
                  </Show>
                </div>

                <Show
                  when={revealed()}
                  fallback={
                    <div
                      class="pt-3 border-t flex justify-center"
                      style={{ "border-color": "var(--divider)" }}
                    >
                      <button
                        type="button"
                        data-testid="review-show-meaning-btn"
                        onClick={() => setRevealed(true)}
                        class="rc-pill-btn"
                      >
                        <span>Show Meaning</span>
                        <span class="raycast-keycap" aria-hidden="true">
                          Space
                        </span>
                      </button>
                    </div>
                  }
                >
                  <div
                    class="pt-3.5 border-t space-y-4"
                    style={{ "border-color": "var(--divider)" }}
                  >
                    <p
                      data-testid="review-meaning-text"
                      dir="auto"
                      class="text-[14.5px] leading-relaxed text-center break-words"
                      style={{ color: "var(--text-primary)" }}
                    >
                      {card().meaning}
                    </p>
                    <Show when={(card().exampleSentence ?? "").trim().length > 0}>
                      <p
                        data-testid="review-example-sentence"
                        dir="auto"
                        class="text-xs italic leading-relaxed text-center break-words"
                        style={{ color: "var(--text-muted)" }}
                      >
                        {card().exampleSentence}
                      </p>
                    </Show>

                    <div class="flex items-center justify-center gap-2 flex-wrap">
                      <button
                        type="button"
                        data-testid="review-rate-again"
                        disabled={isSubmitting()}
                        onClick={() => {
                          void handleRate("again");
                        }}
                        class="rc-pill-btn"
                      >
                        <span class="raycast-keycap" aria-hidden="true">
                          1
                        </span>
                        <span>Again</span>
                      </button>
                      <button
                        type="button"
                        data-testid="review-rate-good"
                        disabled={isSubmitting()}
                        onClick={() => {
                          void handleRate("good");
                        }}
                        class="rc-pill-btn"
                      >
                        <span class="raycast-keycap" aria-hidden="true">
                          2
                        </span>
                        <span>Good</span>
                      </button>
                      <button
                        type="button"
                        data-testid="review-rate-easy"
                        disabled={isSubmitting()}
                        onClick={() => {
                          void handleRate("easy");
                        }}
                        class="rc-pill-btn"
                      >
                        <span class="raycast-keycap" aria-hidden="true">
                          3
                        </span>
                        <span>Easy</span>
                      </button>
                    </div>
                  </div>
                </Show>
              </div>
            );
          }}
        </Show>
      </Show>
      </ScrollMaskArea>
    </div>
  );
};
