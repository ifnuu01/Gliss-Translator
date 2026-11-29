import {
  For,
  Show,
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  onMount,
  type Component,
} from "solid-js";
import { BrandMark } from "../components/BrandMark";
import {
  GlidingSegmented,
  type SegmentedOption,
} from "../components/GlidingSegmented";
import { ScrollMaskArea } from "../components/ScrollMaskArea";
import { WordbookReviewPanel } from "../components/WordbookReviewPanel";
import {
  bulkDeleteWords,
  deleteWord,
  exportWordbookJson,
  exportWordbookTsv,
  getDueReviewCards,
  getStudyPulse,
  importWordbookJson,
  listWordbookLanguages,
  normalizeGlossaError,
  queryWordbook,
  updateWordNotes,
} from "../lib/ipc";
import {
  getLanguageName,
  getLanguageShortCode,
  getTtsLangTag,
} from "../lib/languages";
import type {
  DateBucket,
  MasteryFilter,
  StudyPulse,
  WordEntry,
  WordbookFilter,
} from "../lib/types";
import { startWindowDragFromMouseDown } from "../lib/windowControls";

const SEARCH_DEBOUNCE_MS = 120;
const WORDBOOK_PAGE_SIZE = 25;
const INFINITE_SCROLL_THRESHOLD_PX = 140;
const DATE_BUCKET_ORDER: readonly DateBucket[] = ["Today", "Yesterday", "Earlier"];

const FILTER_OPTIONS: readonly [
  SegmentedOption<WordbookFilter>,
  SegmentedOption<WordbookFilter>,
] = [
  { value: "all", label: "All", id: "wb-filter-all" },
  { value: "today", label: "Today", id: "wb-filter-today" },
];

const MASTERY_FILTER_OPTIONS: ReadonlyArray<{ value: MasteryFilter; label: string }> = [
  { value: "all", label: "All" },
  { value: "learning", label: "Learning" },
  { value: "mastered", label: "Mastered" },
  { value: "due", label: "Due" },
];

function triggerTextDownload(filename: string, content: string, mimeType: string): void {
  if (typeof document === "undefined" || typeof URL === "undefined") {
    return;
  }
  const blob = new Blob([content], { type: mimeType });
  const href = typeof URL.createObjectURL === "function" ? URL.createObjectURL(blob) : "";
  if (href === "") {
    return;
  }
  const anchor = document.createElement("a");
  anchor.href = href;
  anchor.download = filename;
  anchor.style.display = "none";
  document.body.appendChild(anchor);
  anchor.click();
  document.body.removeChild(anchor);
  if (typeof URL.revokeObjectURL === "function") {
    URL.revokeObjectURL(href);
  }
}

function parseEntryTags(tags: string | undefined): string[] {
  return (tags ?? "")
    .split(",")
    .map((part) => part.trim())
    .filter((part) => part.length > 0);
}

interface IndexedWordRow {
  entry: WordEntry;
  flatIndex: number;
}

interface GroupedWordSection {
  bucket: DateBucket;
  rows: IndexedWordRow[];
}

type DeleteConfirmTarget =
  | { kind: "single"; entry: WordEntry }
  | { kind: "bulk"; ids: number[] };

export interface WordbookViewProps {
  onBack: () => void;
  initialFilter?: WordbookFilter;
  onTotalCountChange?: (totalCount: number) => void;
  class?: string;
}

function speakTermSafely(term: string, sourceLang?: string): boolean {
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

const WordbookSkeletonCard: Component<{ index: number }> = (cardProps) => {
  const delayClass =
    cardProps.index % 2 === 1 ? "rc-skeleton-delay-1" : "rc-skeleton-delay-2";
  return (
    <div
      class="rounded-[9px] px-3.5 py-2.5 space-y-2 border"
      style={{
        "background-color": "var(--capsule-bg)",
        "border-color": "var(--pane-border)",
      }}
    >
      <div class="flex items-center gap-2">
        <div class="rc-skeleton-bar w-28" />
        <div class={`rc-skeleton-bar w-14 ${delayClass}`} />
      </div>
      <div class={`rc-skeleton-bar w-11/12 ${delayClass}`} />
      <div class="rc-skeleton-bar w-2/3" />
    </div>
  );
};

export const WordbookView: Component<WordbookViewProps> = (props) => {
  const [query, setQuery] = createSignal("");
  const [filter, setFilter] = createSignal<WordbookFilter>(
    props.initialFilter ?? "all",
  );
  const [items, setItems] = createSignal<WordEntry[]>([]);
  const [totalCount, setTotalCount] = createSignal(0);
  const [loading, setLoading] = createSignal(true);
  const [loadingMore, setLoadingMore] = createSignal(false);
  const [hasMore, setHasMore] = createSignal(false);
  const [errorMessage, setErrorMessage] = createSignal<string | null>(null);
  const [selectedIndex, setSelectedIndex] = createSignal(0);
  const [deletingId, setDeletingId] = createSignal<number | null>(null);
  const [selectMode, setSelectMode] = createSignal(false);
  const [selectedIds, setSelectedIds] = createSignal<ReadonlySet<number>>(new Set());
  const [isBulkDeleting, setIsBulkDeleting] = createSignal(false);
  const [confirmDelete, setConfirmDelete] = createSignal<DeleteConfirmTarget | null>(null);
  const [reviewMode, setReviewMode] = createSignal(false);
  const [dueCount, setDueCount] = createSignal(0);
  const [masteryFilter, setMasteryFilter] = createSignal<MasteryFilter>("all");
  const [langFilter, setLangFilter] = createSignal<string>("all");
  const [availableLanguages, setAvailableLanguages] = createSignal<string[]>([]);
  const [studyPulse, setStudyPulse] = createSignal<StudyPulse>({
    savedToday: 0,
    streakDays: 0,
  });
  const [editingEntryId, setEditingEntryId] = createSignal<number | null>(null);
  const [draftNotes, setDraftNotes] = createSignal("");
  const [draftTags, setDraftTags] = createSignal("");
  const [savingNoteId, setSavingNoteId] = createSignal<number | null>(null);
  const [statusMessage, setStatusMessage] = createSignal("");
  const [scrollContainerEl, setScrollContainerEl] = createSignal<HTMLDivElement | undefined>(
    undefined,
  );
  const [sentinelEl, setSentinelEl] = createSignal<HTMLDivElement | undefined>(undefined);

  let searchInputRef: HTMLInputElement | undefined;
  let importInputRef: HTMLInputElement | undefined;
  let noteInputRef: HTMLInputElement | undefined;
  let debounceTimerId: number | undefined;
  let activeRequestSeq = 0;
  let isDisposed = false;
  const rowRefs = new Map<number, HTMLDivElement>();

  const groupedSections = createMemo<GroupedWordSection[]>(() => {
    const buckets = new Map<DateBucket, WordEntry[]>([
      ["Today", []],
      ["Yesterday", []],
      ["Earlier", []],
    ]);

    for (const entry of items()) {
      const target = buckets.get(entry.group);
      if (target) {
        target.push(entry);
      } else {
        buckets.get("Earlier")?.push(entry);
      }
    }

    const sections: GroupedWordSection[] = [];
    let flatIndex = 0;

    for (const bucket of DATE_BUCKET_ORDER) {
      const bucketEntries = buckets.get(bucket) ?? [];
      if (bucketEntries.length === 0) {
        continue;
      }
      const rows: IndexedWordRow[] = bucketEntries.map((entry) => ({
        entry,
        flatIndex: flatIndex++,
      }));
      sections.push({ bucket, rows });
    }

    return sections;
  });

  const flatRows = createMemo<IndexedWordRow[]>(() =>
    groupedSections().flatMap((section) => section.rows),
  );

  const hasActiveFilter = createMemo(
    () =>
      query().trim().length > 0 ||
      filter() === "today" ||
      masteryFilter() !== "all" ||
      langFilter() !== "all",
  );

  const clearPendingDebounce = (): void => {
    if (debounceTimerId !== undefined) {
      window.clearTimeout(debounceTimerId);
      debounceTimerId = undefined;
    }
  };

  const runQuery = async (
    nextQuery: string,
    nextFilter: WordbookFilter,
    preserveSelection = false,
    nextLang = langFilter(),
    nextMastery = masteryFilter(),
  ): Promise<void> => {
    const reqSeq = ++activeRequestSeq;
    setLoading(true);
    setLoadingMore(false);
    setErrorMessage(null);

    try {
      const payload = await (nextLang === "all" && nextMastery === "all"
        ? queryWordbook(nextQuery, nextFilter, WORDBOOK_PAGE_SIZE, 0)
        : queryWordbook(
            nextQuery,
            nextFilter,
            WORDBOOK_PAGE_SIZE,
            0,
            nextLang === "all" ? undefined : nextLang,
            nextMastery,
          ));
      if (isDisposed || reqSeq !== activeRequestSeq) {
        return;
      }

      setItems(payload.items);
      setTotalCount(payload.totalCount);
      setHasMore(Boolean(payload.hasMore));
      props.onTotalCountChange?.(payload.totalCount);

      if (payload.items.length === 0) {
        setSelectedIndex(0);
      } else if (preserveSelection) {
        setSelectedIndex((prev) =>
          Math.max(0, Math.min(prev, payload.items.length - 1)),
        );
      } else {
        setSelectedIndex(0);
      }
    } catch (err: unknown) {
      if (isDisposed || reqSeq !== activeRequestSeq) {
        return;
      }
      const normalized = normalizeGlossaError(err);
      setErrorMessage(normalized.message);
    } finally {
      if (!isDisposed && reqSeq === activeRequestSeq) {
        setLoading(false);
      }
    }
  };

  const loadMore = async (): Promise<void> => {
    if (isDisposed || loading() || loadingMore() || !hasMore()) {
      return;
    }

    const reqSeq = activeRequestSeq;
    const nextQuery = query();
    const nextFilter = filter();
    const offset = items().length;
    setLoadingMore(true);

    try {
      const curLang = langFilter();
      const curMastery = masteryFilter();
      const payload = await (curLang === "all" && curMastery === "all"
        ? queryWordbook(nextQuery, nextFilter, WORDBOOK_PAGE_SIZE, offset)
        : queryWordbook(
            nextQuery,
            nextFilter,
            WORDBOOK_PAGE_SIZE,
            offset,
            curLang === "all" ? undefined : curLang,
            curMastery,
          ));
      if (isDisposed || reqSeq !== activeRequestSeq) {
        return;
      }

      setItems((prev) => {
        const seenIds = new Set(prev.map((entry) => entry.id));
        const appended = payload.items.filter((entry) => !seenIds.has(entry.id));
        return appended.length > 0 ? [...prev, ...appended] : prev;
      });
      setTotalCount(payload.totalCount);
      props.onTotalCountChange?.(payload.totalCount);
      setHasMore(payload.items.length > 0 && Boolean(payload.hasMore));
    } catch (err: unknown) {
      if (isDisposed || reqSeq !== activeRequestSeq) {
        return;
      }
      const normalized = normalizeGlossaError(err);
      setErrorMessage(normalized.message);
    } finally {
      if (!isDisposed && reqSeq === activeRequestSeq) {
        setLoadingMore(false);
      }
    }
  };

  createEffect(() => {
    const sentinel = sentinelEl();
    const root = scrollContainerEl() ?? null;
    if (!sentinel || !hasMore() || loading() || typeof IntersectionObserver === "undefined") {
      return;
    }

    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          void loadMore();
        }
      },
      {
        root,
        rootMargin: `0px 0px ${INFINITE_SCROLL_THRESHOLD_PX}px 0px`,
        threshold: 0,
      },
    );
    observer.observe(sentinel);
    onCleanup(() => {
      observer.disconnect();
    });
  });

  const handleSearchInput = (nextValue: string): void => {
    setQuery(nextValue);
    clearPendingDebounce();
    debounceTimerId = window.setTimeout(() => {
      debounceTimerId = undefined;
      void runQuery(nextValue, filter());
    }, SEARCH_DEBOUNCE_MS);
  };

  const handleFilterChange = (nextFilter: WordbookFilter): void => {
    if (nextFilter === filter()) {
      return;
    }
    clearPendingDebounce();
    setFilter(nextFilter);
    void runQuery(query(), nextFilter);
  };

  const handleResetFilters = (): void => {
    clearPendingDebounce();
    setQuery("");
    setFilter("all");
    setLangFilter("all");
    setMasteryFilter("all");
    void runQuery("", "all", false, "all", "all");
    searchInputRef?.focus();
  };

  const handleMasteryFilterChange = (nextMastery: MasteryFilter): void => {
    if (nextMastery === masteryFilter()) {
      return;
    }
    clearPendingDebounce();
    setMasteryFilter(nextMastery);
    void runQuery(query(), filter(), false, langFilter(), nextMastery);
  };

  const handleLangFilterChange = (nextLang: string): void => {
    if (nextLang === langFilter()) {
      return;
    }
    clearPendingDebounce();
    setLangFilter(nextLang);
    void runQuery(query(), filter(), false, nextLang, masteryFilter());
  };

  const openNoteEditor = (entry: WordEntry): void => {
    setEditingEntryId(entry.id);
    setDraftNotes(entry.notes ?? "");
    setDraftTags(entry.tags ?? "");
    queueMicrotask(() => {
      noteInputRef?.focus();
    });
  };

  const closeNoteEditor = (): void => {
    setEditingEntryId(null);
    setDraftNotes("");
    setDraftTags("");
  };

  const handleSaveNote = async (entryId: number): Promise<void> => {
    if (savingNoteId() === entryId) {
      return;
    }
    setSavingNoteId(entryId);
    setErrorMessage(null);
    try {
      const updated = await updateWordNotes(entryId, draftNotes(), draftTags());
      if (isDisposed) {
        return;
      }
      setItems((prev) => prev.map((item) => (item.id === entryId ? updated : item)));
      closeNoteEditor();
      setStatusMessage(`Saved note for ${updated.term}`);
    } catch (err: unknown) {
      if (!isDisposed) {
        setErrorMessage(normalizeGlossaError(err).message);
      }
    } finally {
      if (!isDisposed) {
        setSavingNoteId(null);
      }
    }
  };

  const handleExportTsv = async (): Promise<void> => {
    try {
      const tsv = await exportWordbookTsv();
      triggerTextDownload("glossa-anki.tsv", tsv, "text/tab-separated-values;charset=utf-8");
      setStatusMessage("Exported Anki (.tsv)");
    } catch (err: unknown) {
      setErrorMessage(normalizeGlossaError(err).message);
    }
  };

  const handleExportJson = async (): Promise<void> => {
    try {
      const json = await exportWordbookJson();
      triggerTextDownload("glossa-wordbook.json", json, "application/json;charset=utf-8");
      setStatusMessage("Exported Wordbook (.json)");
    } catch (err: unknown) {
      setErrorMessage(normalizeGlossaError(err).message);
    }
  };

  const handleImportFile = async (file: File | undefined): Promise<void> => {
    if (!file) {
      return;
    }
    setErrorMessage(null);
    try {
      const rawJson = await file.text();
      const result = await importWordbookJson(rawJson);
      if (isDisposed) {
        return;
      }
      setStatusMessage(`Imported ${result.imported}, updated ${result.updated}`);
      await runQuery(query(), filter());
      void refreshWordbookMeta();
    } catch (err: unknown) {
      if (!isDisposed) {
        setErrorMessage(normalizeGlossaError(err).message);
      }
    }
  };

  const handleArrowNavigation = (event: KeyboardEvent): void => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") {
      return;
    }
    const rows = flatRows();
    if (rows.length === 0) {
      return;
    }

    event.preventDefault();
    const nextIndex =
      event.key === "ArrowDown"
        ? Math.min(rows.length - 1, selectedIndex() + 1)
        : Math.max(0, selectedIndex() - 1);

    setSelectedIndex(nextIndex);
    const targetEl = rowRefs.get(nextIndex);
    targetEl?.scrollIntoView?.({ block: "nearest" });

    if (
      event.key === "ArrowDown" &&
      hasMore() &&
      !loading() &&
      !loadingMore() &&
      nextIndex >= rows.length - 5
    ) {
      void loadMore();
    }
  };

  const handleListScroll = (event: Event): void => {
    const el = event.currentTarget;
    if (!(el instanceof HTMLElement)) {
      return;
    }
    if (
      hasMore() &&
      !loading() &&
      !loadingMore() &&
      el.scrollHeight > 0 &&
      el.clientHeight > 0 &&
      el.scrollHeight - el.clientHeight - el.scrollTop <= INFINITE_SCROLL_THRESHOLD_PX
    ) {
      void loadMore();
    }
  };

  const handleSpeak = (term: string, sourceLang?: string): void => {
    const spoke = speakTermSafely(term, sourceLang);
    if (spoke) {
      setStatusMessage(`Pronouncing ${term}`);
    } else {
      setStatusMessage("Speech playback unavailable");
    }
  };

  const handleDelete = async (entry: WordEntry): Promise<void> => {
    if (deletingId() === entry.id) {
      return;
    }
    setDeletingId(entry.id);
    setErrorMessage(null);

    try {
      await deleteWord(entry.id);
      if (isDisposed) {
        return;
      }
      setSelectedIds((prev) => {
        if (!prev.has(entry.id)) {
          return prev;
        }
        const next = new Set(prev);
        next.delete(entry.id);
        return next;
      });
      setStatusMessage(`Deleted ${entry.term}`);
      const nextItems = items().filter((item) => item.id !== entry.id);
      setItems(nextItems);
      const nextTotal = Math.max(0, totalCount() - 1);
      setTotalCount(nextTotal);
      props.onTotalCountChange?.(nextTotal);
      setSelectedIndex((prev) =>
        nextItems.length === 0 ? 0 : Math.max(0, Math.min(prev, nextItems.length - 1)),
      );
      if (nextItems.length >= nextTotal) {
        setHasMore(false);
      }
      if (nextItems.length < WORDBOOK_PAGE_SIZE && nextItems.length < nextTotal && hasMore()) {
        void loadMore();
      }
    } catch (err: unknown) {
      if (isDisposed) {
        return;
      }
      const normalized = normalizeGlossaError(err);
      setErrorMessage(normalized.message);
    } finally {
      if (!isDisposed) {
        setDeletingId(null);
      }
    }
  };

  const handleBulkDelete = async (ids: number[]): Promise<void> => {
    if (ids.length === 0 || isBulkDeleting()) {
      return;
    }
    setIsBulkDeleting(true);
    setErrorMessage(null);

    try {
      const deletedCount = await bulkDeleteWords(ids);
      if (isDisposed) {
        return;
      }
      setSelectedIds(new Set<number>());
      setSelectMode(false);
      setStatusMessage(
        `Deleted ${deletedCount} ${deletedCount === 1 ? "word" : "words"}`,
      );
      const deletedSet = new Set(ids);
      const prevLen = items().length;
      const nextItems = items().filter((item) => !deletedSet.has(item.id));
      const effectiveRemoved = deletedCount > 0 ? deletedCount : prevLen - nextItems.length;
      setItems(nextItems);
      const nextTotal = Math.max(0, totalCount() - effectiveRemoved);
      setTotalCount(nextTotal);
      props.onTotalCountChange?.(nextTotal);
      setSelectedIndex((prev) =>
        nextItems.length === 0 ? 0 : Math.max(0, Math.min(prev, nextItems.length - 1)),
      );
      if (nextItems.length >= nextTotal) {
        setHasMore(false);
      }
      if (nextItems.length < WORDBOOK_PAGE_SIZE && nextItems.length < nextTotal && hasMore()) {
        void loadMore();
      }
    } catch (err: unknown) {
      if (isDisposed) {
        return;
      }
      const normalized = normalizeGlossaError(err);
      setErrorMessage(normalized.message);
    } finally {
      if (!isDisposed) {
        setIsBulkDeleting(false);
      }
    }
  };

  const toggleSelectMode = (): void => {
    if (selectMode()) {
      setSelectMode(false);
      setSelectedIds(new Set<number>());
      return;
    }
    setSelectMode(true);
  };

  const toggleRowSelection = (id: number): void => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  };

  const handleSelectAllVisible = (): void => {
    const visibleIds = flatRows().map((row) => row.entry.id);
    setSelectedIds(new Set(visibleIds));
  };

  const handleClearSelection = (): void => {
    setSelectedIds(new Set<number>());
  };

  const handleConfirmDeleteAction = async (): Promise<void> => {
    const target = confirmDelete();
    if (target === null) {
      return;
    }
    setConfirmDelete(null);
    if (target.kind === "single") {
      await handleDelete(target.entry);
    } else {
      await handleBulkDelete(target.ids);
    }
  };

  const refreshDueCount = async (): Promise<void> => {
    try {
      const payload = await getDueReviewCards(1);
      if (!isDisposed) {
        setDueCount(payload.dueCount);
      }
    } catch {
      // Non-fatal: keep previous due count when offline/empty.
    }
  };

  const refreshWordbookMeta = async (): Promise<void> => {
    try {
      const [langs, pulse] = await Promise.all([
        listWordbookLanguages(),
        getStudyPulse(),
      ]);
      if (!isDisposed) {
        setAvailableLanguages(langs);
        setStudyPulse(pulse);
      }
    } catch {
      // Non-fatal metadata refresh.
    }
  };

  onMount(() => {
    searchInputRef?.focus();
    void runQuery(query(), filter());
    void refreshDueCount();
    void refreshWordbookMeta();

    const handleGlobalKeyDown = (event: KeyboardEvent): void => {
      if (event.altKey && !event.ctrlKey && !event.metaKey && event.key.toLowerCase() === "r") {
        event.preventDefault();
        setReviewMode((prev) => !prev);
        return;
      }

      if (event.key === "Escape") {
        event.preventDefault();
        if (editingEntryId() !== null) {
          closeNoteEditor();
          return;
        }
        if (reviewMode()) {
          setReviewMode(false);
          void refreshDueCount();
          void refreshWordbookMeta();
          return;
        }
        if (confirmDelete() !== null) {
          setConfirmDelete(null);
          return;
        }
        props.onBack();
        return;
      }

      if (
        !event.ctrlKey &&
        !event.metaKey &&
        !event.altKey &&
        event.key.toLowerCase() === "e" &&
        !reviewMode() &&
        confirmDelete() === null &&
        editingEntryId() === null
      ) {
        const activeTag = document.activeElement?.tagName;
        if (activeTag === "INPUT" || activeTag === "TEXTAREA" || activeTag === "SELECT") {
          return;
        }
        const selectedRow = flatRows()[selectedIndex()];
        if (selectedRow) {
          event.preventDefault();
          openNoteEditor(selectedRow.entry);
        }
      }
    };

    window.addEventListener("keydown", handleGlobalKeyDown);
    onCleanup(() => {
      isDisposed = true;
      clearPendingDebounce();
      window.removeEventListener("keydown", handleGlobalKeyDown);
    });
  });

  return (
    <section
      aria-label="Wordbook"
      class={
        props.class
          ? `raycast-window relative w-full h-full flex flex-col overflow-hidden ${props.class}`
          : "raycast-window relative w-full h-full flex flex-col overflow-hidden"
      }
    >
      <header class="border-b shrink-0" style={{ "border-color": "var(--divider)" }}>
        <div
          data-testid="wordbook-drag-region"
          data-tauri-drag-region=""
          onMouseDown={startWindowDragFromMouseDown}
          class="rc-drag-region rc-header-pad flex items-center justify-between gap-3 px-5 py-3 border-b select-none"
          style={{ "border-color": "var(--divider)" }}
        >
          <div class="flex items-center gap-2.5 min-w-0">
            <span class="inline-flex items-center justify-center shrink-0" style={{ color: "var(--text-primary)" }}>
              <BrandMark size={18} />
            </span>
            <h1 class="text-[13.5px] font-semibold tracking-[-0.01em] truncate" style={{ color: "var(--text-primary)" }}>
              Wordbook
            </h1>
            <span
              data-testid="wb-count-badge"
              class="raycast-lang-pill"
              aria-label={`${totalCount()} saved words`}
            >
              {totalCount()}
            </span>
          </div>

          <div class="flex items-center gap-2 shrink-0">
            <button
              type="button"
              data-testid="wb-review-btn"
              aria-pressed={reviewMode()}
              data-active={String(reviewMode())}
              title="Practice flashcards (Alt+R)"
              onClick={() => {
                const next = !reviewMode();
                setReviewMode(next);
                if (!next) {
                  void refreshDueCount();
                }
              }}
              class="rc-pill-btn"
            >
              {dueCount() > 0 ? `Review (${dueCount()})` : "Review"}
            </button>
            <Show when={!reviewMode()}>
              <button
                type="button"
                data-testid="wb-select-mode-btn"
                aria-pressed={selectMode()}
                data-active={String(selectMode())}
                onClick={toggleSelectMode}
                class="rc-pill-btn"
              >
                Select
              </button>
              <GlidingSegmented
                id="wb-filter-seg"
                ariaLabel="Filter wordbook by date"
                options={FILTER_OPTIONS}
                value={filter()}
                onChange={handleFilterChange}
              />
            </Show>
          </div>
        </div>

        <Show when={!reviewMode()}>
          <div class="rc-header-pad rc-search-bar flex items-center gap-2.5 px-5 py-2.5">
          <svg
            aria-hidden="true"
            width="14"
            height="14"
            viewBox="0 0 16 16"
            fill="none"
            stroke="currentColor"
            stroke-width="1.6"
            stroke-linecap="round"
            stroke-linejoin="round"
            class="shrink-0"
            style={{ color: "var(--text-muted)" }}
          >
            <circle cx="7.2" cy="7.2" r="4.6" />
            <path d="M10.8 10.8L13.8 13.8" />
          </svg>
          <label for="wb-search-input" class="sr-only">
            Search saved words
          </label>
          <input
            ref={(el) => {
              searchInputRef = el;
            }}
            id="wb-search-input"
            type="text"
            value={query()}
            placeholder="Search saved words..."
            autocomplete="off"
            spellcheck={false}
            onInput={(event) => handleSearchInput(event.currentTarget.value)}
            onKeyDown={handleArrowNavigation}
            class="rc-clean-input w-full bg-transparent border-0 p-0 text-[14px] focus:outline-none"
            style={{ color: "var(--text-primary)" }}
          />
          <Show when={query().length > 0}>
            <button
              type="button"
              aria-label="Clear search"
              onClick={() => handleSearchInput("")}
              class="hit-44 hit-center hit-compact-y shrink-0"
            >
              <span class="raycast-keycap">Clear</span>
            </button>
          </Show>
          </div>

          <div
            data-testid="wb-filter-bar"
            class="rc-header-pad flex items-center justify-between gap-2 px-5 py-2 border-t flex-wrap"
            style={{ "border-color": "var(--divider)" }}
          >
            <div class="flex items-center gap-1.5 flex-wrap min-w-0">
              <For each={MASTERY_FILTER_OPTIONS}>
                {(opt) => (
                  <button
                    type="button"
                    data-testid={`wb-mastery-${opt.value}`}
                    data-active={String(masteryFilter() === opt.value)}
                    aria-pressed={masteryFilter() === opt.value}
                    onClick={() => handleMasteryFilterChange(opt.value)}
                    class="rc-lang-chip"
                  >
                    {opt.label}
                  </button>
                )}
              </For>

              <Show when={availableLanguages().length > 0}>
                <span
                  aria-hidden="true"
                  class="mx-1 h-3.5 w-[1px]"
                  style={{ "background-color": "var(--divider)" }}
                />
                <button
                  type="button"
                  data-testid="wb-lang-chip-all"
                  data-active={String(langFilter() === "all")}
                  aria-pressed={langFilter() === "all"}
                  onClick={() => handleLangFilterChange("all")}
                  class="rc-lang-chip"
                >
                  All Langs
                </button>
                <For each={availableLanguages()}>
                  {(code) => (
                    <button
                      type="button"
                      data-testid={`wb-lang-chip-${code}`}
                      data-active={String(langFilter() === code)}
                      aria-pressed={langFilter() === code}
                      title={getLanguageName(code)}
                      onClick={() => handleLangFilterChange(code)}
                      class="rc-lang-chip"
                    >
                      {getLanguageShortCode(code)}
                    </button>
                  )}
                </For>
              </Show>
            </div>

            <div class="flex items-center gap-1.5 shrink-0">
              <button
                type="button"
                data-testid="wb-export-tsv-btn"
                title="Export Anki flashcards (.tsv)"
                onClick={() => {
                  void handleExportTsv();
                }}
                class="rc-pill-btn"
              >
                Anki .tsv
              </button>
              <button
                type="button"
                data-testid="wb-export-json-btn"
                title="Export Wordbook backup (.json)"
                onClick={() => {
                  void handleExportJson();
                }}
                class="rc-pill-btn"
              >
                JSON
              </button>
              <button
                type="button"
                data-testid="wb-import-json-btn"
                title="Import Wordbook backup (.json)"
                onClick={() => importInputRef?.click()}
                class="rc-pill-btn"
              >
                Import
              </button>
              <input
                ref={(el) => {
                  importInputRef = el;
                }}
                type="file"
                data-testid="wb-import-file-input"
                accept=".json,application/json"
                class="sr-only"
                onChange={(event) => {
                  const file = event.currentTarget.files?.[0];
                  event.currentTarget.value = "";
                  void handleImportFile(file);
                }}
              />
            </div>
          </div>
        </Show>

        <Show when={!reviewMode() && selectMode()}>
          <div
            data-testid="wb-bulk-action-bar"
            class="rc-header-pad flex items-center justify-between gap-2 px-5 py-2 border-t"
            style={{ "border-color": "var(--divider)" }}
          >
            <div class="flex items-center gap-2 min-w-0">
              <button
                type="button"
                data-testid="wb-select-all-btn"
                onClick={handleSelectAllVisible}
                disabled={flatRows().length === 0}
                class="rc-pill-btn"
              >
                Select All
              </button>
              <Show when={selectedIds().size > 0}>
                <button
                  type="button"
                  data-testid="wb-clear-selection-btn"
                  onClick={handleClearSelection}
                  class="rc-pill-btn"
                >
                  Clear
                </button>
              </Show>
              <span
                data-testid="wb-selected-count"
                class="text-xs whitespace-nowrap"
                style={{ color: "var(--text-muted)" }}
              >
                {selectedIds().size} selected
              </span>
            </div>

            <div class="flex items-center gap-1.5 shrink-0">
              <button
                type="button"
                data-testid="wb-bulk-delete-btn"
                disabled={selectedIds().size === 0 || isBulkDeleting()}
                onClick={() =>
                  setConfirmDelete({
                    kind: "bulk",
                    ids: Array.from(selectedIds()),
                  })
                }
                class="rc-pill-btn rc-pill-btn-danger"
              >
                Delete Selected
              </button>
              <button
                type="button"
                data-testid="wb-select-done-btn"
                onClick={toggleSelectMode}
                class="rc-pill-btn"
              >
                Done
              </button>
            </div>
          </div>
        </Show>
      </header>

      <Show when={errorMessage()}>
        {(msg) => (
          <div class="px-4 pt-3">
            <div
              role="alert"
              class="rounded-[10px] px-3.5 py-2.5 border text-xs"
              style={{
                "background-color": "var(--error-bg)",
                "border-color": "var(--error-border)",
                color: "var(--error-text)",
              }}
            >
              {msg()}
            </div>
          </div>
        )}
      </Show>

      <Show
        when={!reviewMode()}
        fallback={
          <WordbookReviewPanel
            onClose={() => {
              setReviewMode(false);
              void refreshDueCount();
            }}
            onReviewed={() => {
              void refreshDueCount();
            }}
          />
        }
      >
      <ScrollMaskArea
        id="wb-rows-container"
        role="region"
        tabIndex={0}
        ariaLabel="Saved vocabulary list"
        class="px-3.5 py-2.5 flex-1 min-h-0"
        ref={(el) => setScrollContainerEl(el)}
        onScroll={handleListScroll}
        onKeyDown={handleArrowNavigation}
      >
        <Show
          when={flatRows().length > 0}
          fallback={
            <Show
              when={!loading()}
              fallback={
                <div
                  role="status"
                  aria-live="polite"
                  data-testid="wb-initial-skeleton"
                  class="space-y-2 py-1"
                >
                  <span class="sr-only">Loading saved words...</span>
                  <WordbookSkeletonCard index={0} />
                  <WordbookSkeletonCard index={1} />
                  <WordbookSkeletonCard index={2} />
                </div>
              }
            >
              <div class="raycast-split-pane p-6 text-center my-2">
                <div class="text-[13.5px] font-medium" style={{ color: "var(--text-primary)" }}>
                  No matching words
                </div>
                <p class="text-xs mt-1" style={{ color: "var(--text-muted)" }}>
                  {hasActiveFilter()
                    ? "Try a different keyword or view all saved words."
                    : "Save translations from Translate to build your personal wordbook."}
                </p>
                <Show when={hasActiveFilter()}>
                  <div class="mt-3.5 flex justify-center">
                    <button
                      type="button"
                      id="wb-reset-filters-btn"
                      onClick={handleResetFilters}
                      class="hit-44 hit-center hit-compact-y"
                    >
                      <span
                        class="rc-header-capsule !px-3.5 text-xs font-medium"
                        style={{ color: "var(--text-primary)" }}
                      >
                        Show All Words
                      </span>
                    </button>
                  </div>
                </Show>
              </div>
            </Show>
          }
        >
          <For each={groupedSections()}>
            {(section) => (
              <div class="pt-1 pb-1.5" data-wb-group={section.bucket}>
                <div
                  class="px-2.5 pb-1 text-[11.5px] font-medium"
                  style={{ color: "var(--text-muted)" }}
                >
                  {section.bucket}
                </div>
                <div class="space-y-0.5">
                  <For each={section.rows}>
                    {(row) => {
                      const isSelected = () => selectedIndex() === row.flatIndex;
                      const isDeleting = () => deletingId() === row.entry.id;
                      const isChecked = () => selectedIds().has(row.entry.id);

                      return (
                        <div
                          ref={(el) => {
                            rowRefs.set(row.flatIndex, el);
                            onCleanup(() => {
                              if (rowRefs.get(row.flatIndex) === el) {
                                rowRefs.delete(row.flatIndex);
                              }
                            });
                          }}
                          data-wb-idx={row.flatIndex}
                          data-wb-id={row.entry.id}
                          data-selected={isSelected() ? "true" : "false"}
                          onMouseEnter={() => setSelectedIndex(row.flatIndex)}
                          onClick={() => {
                            if (selectMode()) {
                              toggleRowSelection(row.entry.id);
                            }
                          }}
                          class={[
                            "rc-command-row wb-item-row !items-start !py-2.5 !px-3.5 group",
                            selectMode() ? "cursor-pointer" : "",
                            row.flatIndex >= 10 ? "wb-row-deferred" : "",
                          ]
                            .filter(Boolean)
                            .join(" ")}
                        >
                          <Show when={selectMode()}>
                            <div class="pt-1 shrink-0">
                              <input
                                type="checkbox"
                                data-testid={`wb-select-row-${row.entry.id}`}
                                aria-label={`Select ${row.entry.term}`}
                                checked={isChecked()}
                                onClick={(event) => event.stopPropagation()}
                                onChange={() => toggleRowSelection(row.entry.id)}
                                class="rc-checkbox"
                              />
                            </div>
                          </Show>

                          <div class="min-w-0 flex-1">
                            <div class="flex items-center gap-2 flex-wrap">
                              <span
                                class="text-[14.5px] font-medium break-words"
                                style={{ color: "var(--text-primary)" }}
                              >
                                {row.entry.term}
                              </span>
                              <Show when={row.entry.phonetic.trim().length > 0}>
                                <span
                                  class="text-xs font-mono"
                                  style={{ color: "var(--text-muted)" }}
                                >
                                  {row.entry.phonetic}
                                </span>
                              </Show>
                              <Show when={row.entry.pos.trim().length > 0}>
                                <span class="raycast-lang-pill">{row.entry.pos}</span>
                              </Show>
                              <span
                                data-testid="wordbook-lang-badge"
                                class="raycast-lang-pill"
                              >
                                {`${getLanguageShortCode(row.entry.sourceLang ?? "en")} -> ${getLanguageShortCode(row.entry.targetLang ?? "id")}`}
                              </span>
                            </div>
                            <p
                              class="mt-1 text-[13.5px] leading-relaxed text-left break-words"
                              style={{ color: "var(--text-muted)" }}
                            >
                              {row.entry.meaning}
                            </p>
                            <Show when={(row.entry.exampleSentence ?? "").trim().length > 0}>
                              <p
                                data-testid="wordbook-example-sentence"
                                dir="auto"
                                class="mt-1 text-xs italic leading-relaxed text-left break-words"
                                style={{ color: "var(--text-muted)" }}
                              >
                                {row.entry.exampleSentence}
                              </p>
                            </Show>
                            <Show
                              when={
                                editingEntryId() !== row.entry.id &&
                                ((row.entry.notes ?? "").trim().length > 0 ||
                                  parseEntryTags(row.entry.tags).length > 0)
                              }
                            >
                              <div class="mt-1.5 space-y-1">
                                <Show when={(row.entry.notes ?? "").trim().length > 0}>
                                  <p
                                    data-testid="wb-row-notes"
                                    dir="auto"
                                    class="text-xs leading-relaxed text-left break-words"
                                    style={{ color: "var(--text-muted)" }}
                                  >
                                    {`Note: ${row.entry.notes}`}
                                  </p>
                                </Show>
                                <Show when={parseEntryTags(row.entry.tags).length > 0}>
                                  <div
                                    data-testid="wb-row-tags"
                                    class="flex items-center gap-1 flex-wrap"
                                  >
                                    <For each={parseEntryTags(row.entry.tags)}>
                                      {(tag) => <span class="raycast-lang-pill">{tag}</span>}
                                    </For>
                                  </div>
                                </Show>
                              </div>
                            </Show>
                            <Show when={editingEntryId() === row.entry.id}>
                              <div
                                data-testid="wb-note-editor"
                                onClick={(event) => event.stopPropagation()}
                                class="mt-2 rounded-[9px] p-2.5 border space-y-2"
                                style={{
                                  "background-color": "var(--capsule-bg)",
                                  "border-color": "var(--interactive-rim)",
                                }}
                              >
                                <input
                                  ref={(el) => {
                                    noteInputRef = el;
                                  }}
                                  type="text"
                                  data-testid="wb-note-input"
                                  value={draftNotes()}
                                  placeholder="Personal note (where you encountered this)..."
                                  onInput={(event) => setDraftNotes(event.currentTarget.value)}
                                  onKeyDown={(event) => {
                                    if (event.key === "Enter") {
                                      event.preventDefault();
                                      void handleSaveNote(row.entry.id);
                                    } else if (event.key === "Escape") {
                                      event.preventDefault();
                                      event.stopPropagation();
                                      closeNoteEditor();
                                    }
                                  }}
                                  class="rc-clean-input w-full bg-transparent border-0 p-0 text-xs focus:outline-none"
                                  style={{ color: "var(--text-primary)" }}
                                />
                                <input
                                  type="text"
                                  data-testid="wb-tags-input"
                                  value={draftTags()}
                                  placeholder="Tags (comma separated)..."
                                  onInput={(event) => setDraftTags(event.currentTarget.value)}
                                  onKeyDown={(event) => {
                                    if (event.key === "Enter") {
                                      event.preventDefault();
                                      void handleSaveNote(row.entry.id);
                                    } else if (event.key === "Escape") {
                                      event.preventDefault();
                                      event.stopPropagation();
                                      closeNoteEditor();
                                    }
                                  }}
                                  class="rc-clean-input w-full bg-transparent border-t pt-1.5 text-xs focus:outline-none"
                                  style={{
                                    "border-color": "var(--divider)",
                                    color: "var(--text-muted)",
                                  }}
                                />
                                <div class="flex items-center justify-end gap-1.5">
                                  <button
                                    type="button"
                                    data-testid="wb-cancel-note-btn"
                                    onClick={closeNoteEditor}
                                    class="rc-pill-btn"
                                  >
                                    Cancel
                                  </button>
                                  <button
                                    type="button"
                                    data-testid="wb-save-note-btn"
                                    disabled={savingNoteId() === row.entry.id}
                                    onClick={() => {
                                      void handleSaveNote(row.entry.id);
                                    }}
                                    class="rc-pill-btn"
                                    data-active="true"
                                  >
                                    Save Note
                                  </button>
                                </div>
                              </div>
                            </Show>
                          </div>

                          <div class="flex items-center gap-1 shrink-0 pt-0.5">
                            <Show
                              when={
                                row.entry.dateLabel.trim().length > 0 &&
                                row.entry.dateLabel !== section.bucket
                              }
                            >
                              <span
                                class="rc-row-subtitle text-xs mr-1 whitespace-nowrap"
                                style={{ color: "var(--text-muted)" }}
                              >
                                {row.entry.dateLabel}
                              </span>
                            </Show>

                            <button
                              type="button"
                              data-testid={`wb-edit-note-btn-${row.entry.id}`}
                              aria-label={`Edit note for ${row.entry.term}`}
                              title={`Edit note for ${row.entry.term} (E)`}
                              onClick={(event) => {
                                event.stopPropagation();
                                if (editingEntryId() === row.entry.id) {
                                  closeNoteEditor();
                                } else {
                                  openNoteEditor(row.entry);
                                }
                              }}
                              class="hit-44 hit-center hit-compact-y opacity-65 group-hover:opacity-100 focus-visible:opacity-100 transition-opacity"
                            >
                              <span
                                class="inline-flex items-center justify-center w-7 h-7 rounded-full"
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
                                  <path d="M11.8 2.5a1.5 1.5 0 012.1 2.1L6 12.5 2.5 13.5l1-3.5 8.3-7.5z" />
                                </svg>
                              </span>
                            </button>

                            <button
                              type="button"
                              aria-label={`Pronounce ${row.entry.term}`}
                              title={`Pronounce ${row.entry.term}`}
                              onClick={(event) => {
                                event.stopPropagation();
                                handleSpeak(row.entry.term, row.entry.sourceLang);
                              }}
                              class="hit-44 hit-center hit-compact-y"
                            >
                              <span
                                class="inline-flex items-center justify-center w-7 h-7 rounded-full transition-colors"
                                style={{ color: "var(--text-muted)" }}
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
                                  <path
                                    d="M2.5 6v4h2.8L9 13V3L5.3 6H2.5z"
                                    stroke-linejoin="round"
                                  />
                                  <path
                                    d="M11.5 5.5a3.5 3.5 0 010 5"
                                    stroke-linecap="round"
                                  />
                                </svg>
                              </span>
                            </button>

                            <button
                              type="button"
                              aria-label={`Delete ${row.entry.term}`}
                              title={`Delete ${row.entry.term}`}
                              disabled={isDeleting()}
                              onClick={(event) => {
                                event.stopPropagation();
                                setConfirmDelete({ kind: "single", entry: row.entry });
                              }}
                              class="hit-44 hit-center hit-compact-y opacity-65 group-hover:opacity-100 focus-visible:opacity-100 transition-opacity"
                            >
                              <span
                                class="inline-flex items-center justify-center w-7 h-7 rounded-full"
                                style={{ color: "var(--text-muted)" }}
                              >
                                <svg
                                  aria-hidden="true"
                                  width="13.5"
                                  height="13.5"
                                  viewBox="0 0 16 16"
                                  fill="none"
                                  stroke="currentColor"
                                  stroke-width="1.5"
                                  stroke-linecap="round"
                                  stroke-linejoin="round"
                                >
                                  <path d="M3.2 4.5h9.6" />
                                  <path d="M6.2 4.5V3.1a.8.8 0 01.8-.8h2a.8.8 0 01.8.8v1.4" />
                                  <path d="M4.6 4.5l.6 8.1a1 1 0 001 .9h3.6a1 1 0 001-.9l.6-8.1" />
                                </svg>
                              </span>
                            </button>
                          </div>
                        </div>
                      );
                    }}
                  </For>
                </div>
              </div>
            )}
          </For>

          <Show when={loadingMore()}>
            <div
              role="status"
              aria-live="polite"
              data-testid="wb-infinite-skeleton"
              class="space-y-2 pt-1.5"
            >
              <span class="sr-only">Loading more words...</span>
              <WordbookSkeletonCard index={0} />
              <WordbookSkeletonCard index={1} />
            </div>
          </Show>

          <Show when={hasMore()}>
            <div
              ref={(el) => {
                setSentinelEl(el);
                onCleanup(() => {
                  if (sentinelEl() === el) {
                    setSentinelEl(undefined);
                  }
                });
              }}
              data-testid="wb-scroll-sentinel"
              aria-hidden="true"
              class="h-1 w-full shrink-0"
            />
          </Show>
        </Show>
      </ScrollMaskArea>
      </Show>

      <footer
        class="rc-footer-pad flex items-center justify-between gap-2 px-4 py-3 border-t shrink-0"
        style={{ "border-color": "var(--divider)" }}
      >
        <div class="flex items-center gap-3 min-w-0">
          <button
            type="button"
            id="wb-circle-back"
            aria-label="Back to Translate"
            onClick={() => props.onBack()}
            class="circle-btn-wrap hit-44 hit-center hit-compact-y -ml-0.5 relative"
          >
            <span class="raycast-circle-btn">
              <svg
                aria-hidden="true"
                width="13"
                height="13"
                viewBox="0 0 16 16"
                fill="none"
                stroke="currentColor"
                stroke-width="1.6"
                stroke-linecap="round"
                stroke-linejoin="round"
              >
                <path d="M10 3.5L5.5 8L10 12.5" />
              </svg>
            </span>
            <span class="rc-tooltip rc-tooltip-start z-20" aria-hidden="true">
              Back to Translate
            </span>
          </button>

          <span
            data-testid="wb-study-pulse"
            class="text-xs truncate"
            style={{ color: "var(--text-muted)" }}
          >
            {`${studyPulse().savedToday} saved today \u00B7 ${studyPulse().streakDays}-day streak`}
          </span>
          <Show when={statusMessage().trim().length > 0}>
            <span
              role="status"
              aria-live="polite"
              class="text-xs truncate"
              style={{ color: "var(--text-primary)" }}
            >
              {statusMessage()}
            </span>
          </Show>
        </div>

        <div class="raycast-bottom-capsule shrink-0">
          <button
            type="button"
            id="wb-back-btn"
            onClick={() => props.onBack()}
            class="hit-44 hit-center hit-compact-y px-2.5"
          >
            <span
              class="inline-flex items-center gap-2 text-[12.5px] font-medium whitespace-nowrap"
              style={{ color: "var(--text-primary)" }}
            >
              <span>Back to Translate</span>
              <span class="raycast-keycap" aria-hidden="true">
                Esc
              </span>
            </span>
          </button>
        </div>
      </footer>

      <Show when={confirmDelete()}>
        {(target) => {
          const modalTitle = (): string => {
            const current = target();
            if (current.kind === "single") {
              return "Delete word?";
            }
            const count = current.ids.length;
            return `Delete ${count} ${count === 1 ? "word" : "words"}?`;
          };

          const modalDescription = (): string => {
            const current = target();
            if (current.kind === "single") {
              return `"${current.entry.term}" will be permanently removed from your wordbook.`;
            }
            const count = current.ids.length;
            return `${count} selected ${count === 1 ? "word" : "words"} will be permanently removed from your wordbook.`;
          };

          return (
            <div
              class="rc-modal-backdrop"
              onClick={() => setConfirmDelete(null)}
            >
              <div
                role="alertdialog"
                aria-modal="true"
                aria-labelledby="wb-delete-confirm-title"
                data-testid="wb-delete-confirm-modal"
                class="rc-modal-card space-y-3"
                onClick={(event) => event.stopPropagation()}
              >
                <div class="space-y-1.5">
                  <h2
                    id="wb-delete-confirm-title"
                    class="text-[14.5px] font-semibold tracking-[-0.01em]"
                    style={{ color: "var(--text-primary)" }}
                  >
                    {modalTitle()}
                  </h2>
                  <p
                    class="text-[12.5px] leading-relaxed break-words"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {modalDescription()}
                  </p>
                </div>

                <div class="flex items-center justify-end gap-2 pt-1">
                  <button
                    type="button"
                    data-testid="wb-cancel-delete-btn"
                    onClick={() => setConfirmDelete(null)}
                    class="rc-pill-btn"
                  >
                    <span>Cancel</span>
                    <span class="raycast-keycap" aria-hidden="true">
                      Esc
                    </span>
                  </button>
                  <button
                    type="button"
                    data-testid="wb-confirm-delete-btn"
                    onClick={() => {
                      void handleConfirmDeleteAction();
                    }}
                    class="rc-pill-btn rc-pill-btn-danger"
                  >
                    Delete
                  </button>
                </div>
              </div>
            </div>
          );
        }}
      </Show>
    </section>
  );
};
