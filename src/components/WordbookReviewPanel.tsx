import {
  For,
  Show,
  createMemo,
  createSignal,
  onCleanup,
  onMount,
  type Component,
} from "solid-js";
import { ScrollMaskArea } from "./ScrollMaskArea";
import {
  normalizeGlissError,
  queryWordbook,
  submitWordReview,
} from "../lib/ipc";
import { getLanguageShortCode, getTtsLangTag } from "../lib/languages";
import { isWordTerm, type WordEntry } from "../lib/types";

export interface WordbookReviewPanelProps {
  onClose: () => void;
  onReviewed?: () => void;
}

type QuizSizeOption = 5 | 10 | 15 | "all";

interface QuizChoice {
  meaning: string;
  isCorrect: boolean;
}

const QUIZ_SIZE_OPTIONS: ReadonlyArray<{ value: QuizSizeOption; label: string }> = [
  { value: 5, label: "5" },
  { value: 10, label: "10" },
  { value: 15, label: "15" },
  { value: "all", label: "All" },
];

const FALLBACK_DISTRACTORS_BY_TARGET: Readonly<Record<string, readonly string[]>> = {
  id: [
    "sementara waktu",
    "peringatan penting",
    "perubahan bertahap",
    "penjelasan singkat",
    "keputusan akhir",
    "ketentuan khusus",
  ],
  en: [
    "temporary measure",
    "formal agreement",
    "sudden change",
    "concise summary",
    "final decision",
    "prior notice",
  ],
  ja: ["一時的な措置", "重要な注意", "段階的な変化", "短い説明"],
  ko: ["임시 조치", "중요한 주의", "단계적 변화", "간단한 설명"],
  "zh-CN": ["临时措施", "重要提示", "逐步变化", "简短说明"],
  es: ["medida temporal", "aviso importante", "cambio gradual", "resumen breve"],
  fr: ["mesure temporaire", "avis important", "changement progressif", "résumé bref"],
  de: ["vorübergehende Maßnahme", "wichtiger Hinweis", "schrittweise Änderung", "kurze Zusammenfassung"],
};

const AUTO_ADVANCE_DELAY_MS = 750;

function shuffleArray<T>(items: readonly T[]): T[] {
  const copy = [...items];
  for (let i = copy.length - 1; i > 0; i -= 1) {
    const j = Math.floor(Math.random() * (i + 1));
    [copy[i], copy[j]] = [copy[j], copy[i]];
  }
  return copy;
}

export function buildQuizChoices(card: WordEntry, pool: readonly WordEntry[]): QuizChoice[] {
  const correctMeaning = card.meaning.trim();
  const normalizedCorrect = correctMeaning.toLowerCase();
  const targetLang = (card.targetLang ?? "id").trim();

  const seen = new Set<string>([normalizedCorrect]);
  const sameTargetDistractors: string[] = [];
  const otherDistractors: string[] = [];

  for (const entry of shuffleArray(pool)) {
    if (entry.id === card.id) {
      continue;
    }
    const candidate = entry.meaning.trim();
    const norm = candidate.toLowerCase();
    if (candidate.length === 0 || seen.has(norm)) {
      continue;
    }
    seen.add(norm);
    if ((entry.targetLang ?? "id").trim().toLowerCase() === targetLang.toLowerCase()) {
      sameTargetDistractors.push(candidate);
    } else {
      otherDistractors.push(candidate);
    }
  }

  const chosenDistractors: string[] = [];
  for (const candidate of [...sameTargetDistractors, ...otherDistractors]) {
    chosenDistractors.push(candidate);
    if (chosenDistractors.length === 2) {
      break;
    }
  }

  if (chosenDistractors.length < 2) {
    const curated =
      FALLBACK_DISTRACTORS_BY_TARGET[targetLang] ??
      FALLBACK_DISTRACTORS_BY_TARGET.id;
    for (const candidate of shuffleArray(curated)) {
      const norm = candidate.trim().toLowerCase();
      if (!seen.has(norm)) {
        seen.add(norm);
        chosenDistractors.push(candidate);
        if (chosenDistractors.length === 2) {
          break;
        }
      }
    }
  }

  const choices: QuizChoice[] = [
    { meaning: correctMeaning, isCorrect: true },
    ...chosenDistractors.slice(0, 2).map((meaning) => ({ meaning, isCorrect: false })),
  ];
  return shuffleArray(choices);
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
  const [allWords, setAllWords] = createSignal<WordEntry[]>([]);
  const [roundQueue, setRoundQueue] = createSignal<WordEntry[]>([]);
  const [currentIndex, setCurrentIndex] = createSignal(0);
  const [quizSize, setQuizSize] = createSignal<QuizSizeOption>(5);
  const [choices, setChoices] = createSignal<QuizChoice[]>([]);
  const [selectedChoiceIdx, setSelectedChoiceIdx] = createSignal<number | null>(null);
  const [score, setScore] = createSignal(0);
  const [answeredCount, setAnsweredCount] = createSignal(0);
  const [roundComplete, setRoundComplete] = createSignal(false);
  const [loading, setLoading] = createSignal(true);
  const [errorMessage, setErrorMessage] = createSignal<string | null>(null);

  let isDisposed = false;
  let advanceTimerId: number | undefined;

  const clearAdvanceTimer = (): void => {
    if (advanceTimerId !== undefined) {
      window.clearTimeout(advanceTimerId);
      advanceTimerId = undefined;
    }
  };

  const currentCard = createMemo<WordEntry | undefined>(() =>
    roundComplete() ? undefined : roundQueue()[currentIndex()],
  );

  const startRound = (pool: readonly WordEntry[], size: QuizSizeOption): void => {
    clearAdvanceTimer();
    const shuffled = shuffleArray(pool);
    const limit = size === "all" ? shuffled.length : Math.min(size, shuffled.length);
    const nextRound = shuffled.slice(0, limit);
    setRoundQueue(nextRound);
    setCurrentIndex(0);
    setSelectedChoiceIdx(null);
    setScore(0);
    setAnsweredCount(0);
    setRoundComplete(false);
    if (nextRound.length > 0) {
      setChoices(buildQuizChoices(nextRound[0], pool));
    } else {
      setChoices([]);
    }
  };

  const loadQuizWords = async (): Promise<void> => {
    setLoading(true);
    setErrorMessage(null);
    try {
      const payload = await queryWordbook("", "all", 300, 0, undefined, "all", "words");
      if (isDisposed) {
        return;
      }
      const wordsOnly = payload.items.filter((entry) => isWordTerm(entry.term));
      setAllWords(wordsOnly);
      startRound(wordsOnly, quizSize());
    } catch (err: unknown) {
      if (!isDisposed) {
        setErrorMessage(normalizeGlissError(err).message);
      }
    } finally {
      if (!isDisposed) {
        setLoading(false);
      }
    }
  };

  const advanceToNextCard = (): void => {
    clearAdvanceTimer();
    const queue = roundQueue();
    const nextIdx = currentIndex() + 1;
    if (nextIdx >= queue.length) {
      setRoundComplete(true);
      setSelectedChoiceIdx(null);
      setChoices([]);
      return;
    }
    setCurrentIndex(nextIdx);
    setSelectedChoiceIdx(null);
    setChoices(buildQuizChoices(queue[nextIdx], allWords()));
  };

  const handleSelectChoice = (idx: number): void => {
    const card = currentCard();
    const currentChoices = choices();
    if (!card || selectedChoiceIdx() !== null || idx < 0 || idx >= currentChoices.length) {
      return;
    }

    const picked = currentChoices[idx];
    setSelectedChoiceIdx(idx);
    setAnsweredCount((count) => count + 1);
    if (picked.isCorrect) {
      setScore((s) => s + 1);
    }

    void submitWordReview(card.id, picked.isCorrect ? "good" : "again")
      .then(() => {
        if (!isDisposed) {
          props.onReviewed?.();
        }
      })
      .catch(() => {
        // Non-fatal: quiz progress continues smoothly even if background SRS logging fails.
      });

    clearAdvanceTimer();
    advanceTimerId = window.setTimeout(() => {
      advanceTimerId = undefined;
      if (!isDisposed) {
        advanceToNextCard();
      }
    }, AUTO_ADVANCE_DELAY_MS);
  };

  const handleSizeChange = (nextSize: QuizSizeOption): void => {
    setQuizSize(nextSize);
    if (allWords().length > 0) {
      startRound(allWords(), nextSize);
    }
  };

  onMount(() => {
    void loadQuizWords();

    const handleKeyDown = (event: KeyboardEvent): void => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        props.onClose();
        return;
      }

      if (loading()) {
        return;
      }

      const lower = event.key.toLowerCase();
      if (lower === "r" && !event.ctrlKey && !event.metaKey && !event.altKey) {
        if (allWords().length > 0) {
          event.preventDefault();
          startRound(allWords(), quizSize());
        }
        return;
      }

      if (roundComplete()) {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          startRound(allWords(), quizSize());
        }
        return;
      }

      const card = currentCard();
      if (!card) {
        return;
      }

      if (lower === "s" && !event.ctrlKey && !event.metaKey && !event.altKey) {
        event.preventDefault();
        speakCardTerm(card.term, card.sourceLang);
        return;
      }

      if (selectedChoiceIdx() === null) {
        if (event.key === "1") {
          event.preventDefault();
          handleSelectChoice(0);
        } else if (event.key === "2") {
          event.preventDefault();
          handleSelectChoice(1);
        } else if (event.key === "3") {
          event.preventDefault();
          handleSelectChoice(2);
        }
      } else if (event.key === " " || event.key === "Enter") {
        event.preventDefault();
        advanceToNextCard();
      }
    };

    window.addEventListener("keydown", handleKeyDown, true);
    onCleanup(() => {
      isDisposed = true;
      clearAdvanceTimer();
      window.removeEventListener("keydown", handleKeyDown, true);
    });
  });

  return (
    <div data-testid="wb-review-panel" class="flex-1 min-h-0 flex flex-col">
      <Show when={allWords().length > 0}>
        <div
          class="rc-header-pad flex items-center justify-between gap-2 px-5 py-2.5 border-b shrink-0 flex-wrap"
          style={{ "border-color": "var(--divider)" }}
        >
          <div class="flex items-center gap-2 min-w-0">
            <Show when={!roundComplete() && roundQueue().length > 0}>
              <span
                data-testid="review-progress-label"
                class="text-xs font-medium whitespace-nowrap"
                style={{ color: "var(--text-primary)" }}
              >
                {`${currentIndex() + 1} / ${roundQueue().length}`}
              </span>
            </Show>
            <Show when={currentCard()}>
              {(card) => (
                <span class="raycast-lang-pill">
                  {`${getLanguageShortCode(card().sourceLang ?? "en")} -> ${getLanguageShortCode(card().targetLang ?? "id")}`}
                </span>
              )}
            </Show>
            <span
              data-testid="review-score-label"
              class="text-xs whitespace-nowrap"
              style={{ color: "var(--text-muted)" }}
            >
              {`Score ${score()}/${answeredCount()}`}
            </span>
          </div>

          <div class="flex items-center gap-1.5 shrink-0">
            <For each={QUIZ_SIZE_OPTIONS}>
              {(opt) => (
                <button
                  type="button"
                  data-testid={`review-size-${opt.value}`}
                  data-active={String(quizSize() === opt.value)}
                  aria-pressed={quizSize() === opt.value}
                  onClick={() => handleSizeChange(opt.value)}
                  class="rc-lang-chip"
                >
                  {opt.label}
                </button>
              )}
            </For>
            <button
              type="button"
              data-testid="review-shuffle-btn"
              aria-label="Shuffle quiz words"
              title="Shuffle words (R)"
              onClick={() => startRound(allWords(), quizSize())}
              class="hit-44 hit-center hit-compact-y ml-0.5"
            >
              <span
                class="inline-flex items-center justify-center w-7 h-7 rounded-full transition-colors hover:bg-[var(--row-hover)]"
                style={{ color: "var(--text-muted)" }}
              >
                <svg
                  aria-hidden="true"
                  width="13"
                  height="13"
                  viewBox="0 0 16 16"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.5"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                >
                  <path d="M12.5 3.5l2 2-2 2" />
                  <path d="M2 5.5h3.2c1.4 0 2.3.8 3.2 2.2l1.2 1.8c.9 1.4 1.8 2.2 3.2 2.2h1.7" />
                  <path d="M12.5 10.5l2 2-2 2" />
                  <path d="M2 10.5h3.2c1.1 0 1.9-.5 2.7-1.5" />
                  <path d="M9.8 6.5c.6-.7 1.4-1 2.5-1h2.2" />
                </svg>
              </span>
            </button>
          </div>
        </div>
      </Show>

      <ScrollMaskArea
        role="region"
        tabIndex={0}
        ariaLabel="Wordbook Quiz"
        class="px-5 py-4 flex-1 min-h-0 flex flex-col justify-center"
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
            <div role="status" aria-live="polite" class="space-y-3 py-4">
              <div class="rc-skeleton-bar w-32" />
              <div class="rc-skeleton-bar rc-skeleton-delay-1 w-2/3" />
              <div class="rc-skeleton-bar rc-skeleton-delay-2 w-1/2" />
            </div>
          }
        >
          <Show
            when={allWords().length > 0}
            fallback={
              <div data-testid="review-empty-state" class="py-8 text-center space-y-3">
                <div
                  class="text-[14.5px] font-semibold tracking-[-0.01em]"
                  style={{ color: "var(--text-primary)" }}
                >
                  No saved words yet
                </div>
                <p class="text-xs" style={{ color: "var(--text-muted)" }}>
                  Save single words from Translate to practice with randomized meaning quizzes.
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
            <Show
              when={!roundComplete() ? currentCard() : undefined}
              fallback={
                <div data-testid="review-round-complete" class="py-6 text-center space-y-3.5">
                  <div
                    class="text-[16px] font-semibold tracking-[-0.015em]"
                    style={{ color: "var(--text-primary)" }}
                  >
                    Round complete
                  </div>
                  <p class="text-xs" style={{ color: "var(--text-muted)" }}>
                    {`You answered ${score()} of ${roundQueue().length} ${roundQueue().length === 1 ? "word" : "words"} correctly.`}
                  </p>
                  <div class="pt-1 flex items-center justify-center gap-2">
                    <button
                      type="button"
                      data-testid="review-restart-btn"
                      onClick={() => startRound(allWords(), quizSize())}
                      class="rc-pill-btn"
                      data-active="true"
                    >
                      <span>Practice Again</span>
                      <span class="raycast-keycap" aria-hidden="true">
                        Enter
                      </span>
                    </button>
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
                const pickedIdx = () => selectedChoiceIdx();

                return (
                  <div data-testid="review-card" class="flex flex-col gap-4">
                    <div class="flex items-start justify-between gap-3">
                      <div class="min-w-0 space-y-1">
                        <div
                          data-testid="review-card-term"
                          dir="auto"
                          class="text-[21px] font-semibold tracking-[-0.015em] break-words"
                          style={{ color: "var(--text-primary)" }}
                        >
                          {card().term}
                        </div>
                        <Show
                          when={
                            card().phonetic.trim().length > 0 || card().pos.trim().length > 0
                          }
                        >
                          <div class="flex items-center gap-2 flex-wrap">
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

                      <button
                        type="button"
                        data-testid="review-speak-btn"
                        aria-label={`Pronounce ${card().term}`}
                        title="Pronounce (S)"
                        onClick={() => speakCardTerm(card().term, card().sourceLang)}
                        class="rc-pill-btn shrink-0"
                      >
                        <svg
                          aria-hidden="true"
                          width="14"
                          height="14"
                          viewBox="0 0 16 16"
                          fill="none"
                          stroke="currentColor"
                          stroke-width="1.5"
                        >
                          <path d="M2.5 6v4h2.8L9 13V3L5.3 6H2.5z" stroke-linejoin="round" />
                          <path d="M11.5 5.5a3.5 3.5 0 010 5" stroke-linecap="round" />
                        </svg>
                        <span class="raycast-keycap" aria-hidden="true">
                          S
                        </span>
                      </button>
                    </div>

                    <div
                      class="pt-3 border-t space-y-1.5"
                      style={{ "border-color": "var(--divider)" }}
                    >
                      <div
                        class="px-2 pb-1 text-[11.5px] font-medium"
                        style={{ color: "var(--text-muted)" }}
                      >
                        Choose the correct meaning
                      </div>

                      <For each={choices()}>
                        {(choice, idx) => {
                          const isAnswered = () => pickedIdx() !== null;
                          const isSelected = () => pickedIdx() === idx();
                          const isCorrectHighlight = () =>
                            isAnswered() && choice.isCorrect;
                          const isWrongHighlight = () =>
                            isSelected() && !choice.isCorrect;

                          return (
                            <button
                              type="button"
                              data-testid={`review-choice-${idx()}`}
                              data-selected={String(isSelected())}
                              data-correct={String(isCorrectHighlight())}
                              data-wrong={String(isWrongHighlight())}
                              disabled={isAnswered()}
                              onClick={() => handleSelectChoice(idx())}
                              class="rc-command-row w-full text-left"
                              style={
                                isCorrectHighlight()
                                  ? {
                                      "background-color": "rgba(74, 222, 128, 0.14)",
                                      "border-color": "rgba(74, 222, 128, 0.45)",
                                    }
                                  : isWrongHighlight()
                                    ? {
                                        "background-color": "var(--error-bg)",
                                        "border-color": "var(--error-border)",
                                      }
                                    : undefined
                              }
                            >
                              <span
                                dir="auto"
                                class="text-[13.5px] font-medium break-words pr-2"
                                style={{
                                  color: isWrongHighlight()
                                    ? "var(--error-text)"
                                    : "var(--text-primary)",
                                }}
                              >
                                {choice.meaning}
                              </span>
                              <span class="inline-flex items-center gap-2 shrink-0">
                                <Show when={isCorrectHighlight()}>
                                  <span
                                    class="text-[11px] font-medium"
                                    style={{ color: "rgba(134, 239, 172, 0.95)" }}
                                  >
                                    Correct
                                  </span>
                                </Show>
                                <Show when={isWrongHighlight()}>
                                  <span
                                    class="text-[11px] font-medium"
                                    style={{ color: "var(--error-text)" }}
                                  >
                                    Wrong
                                  </span>
                                </Show>
                                <span class="raycast-keycap" aria-hidden="true">
                                  {idx() + 1}
                                </span>
                              </span>
                            </button>
                          );
                        }}
                      </For>
                    </div>

                    <Show when={pickedIdx() !== null}>
                      <div class="flex items-center justify-between gap-3 pt-1">
                        <Show
                          when={(card().exampleSentence ?? "").trim().length > 0}
                          fallback={<span />}
                        >
                          <p
                            data-testid="review-example-sentence"
                            dir="auto"
                            class="text-xs italic leading-relaxed break-words"
                            style={{ color: "var(--text-muted)" }}
                          >
                            {card().exampleSentence}
                          </p>
                        </Show>
                        <button
                          type="button"
                          data-testid="review-next-btn"
                          onClick={advanceToNextCard}
                          class="rc-pill-btn shrink-0"
                        >
                          <span>Next</span>
                          <span class="raycast-keycap" aria-hidden="true">
                            Space
                          </span>
                        </button>
                      </div>
                    </Show>
                  </div>
                );
              }}
            </Show>
          </Show>
        </Show>
      </ScrollMaskArea>
    </div>
  );
};
