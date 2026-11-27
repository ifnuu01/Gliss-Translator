---
id: TKT-742-02-translation-pipeline-tech-shield
title: Rust Translation Pipeline, Tech-Safe Shield, Tone & Cancellation
status: DONE
priority: P1
assignee: AI Worker (agy)
created_at: 2026-11-27
wave: 2
depends_on: [TKT-742-01-foundation-tauri-solid-tokens]
tags: [rust, translator, tech-safe, async, cancellation]
---

* **Type**: Backend / Core Pipeline
* **Assigned Agent**: `agy`
* **File Targets**: `src-tauri/src/translator/mod.rs`, `src-tauri/src/translator/sanitizer.rs`, `src-tauri/src/translator/tech_shield.rs`, `src-tauri/src/translator/lang_detect.rs`, `src-tauri/src/translator/gtx_client.rs`, `src-tauri/src/translator/llm_client.rs`
* **Status**: Done

# TKT-742-02: Rust Translation Pipeline, Tech-Safe Shield, Tone & Cancellation

### Execution Plan (Tracer-Bullet Steps)
- [ ] **Step 1:** Audit `src-tauri/Cargo.toml` and `src/lib/types.ts` contracts (`TranslateRequest`, `TranslateResponse`, `Direction`, `ReplyTone`).
- [ ] **Step 2:** Implement `sanitizer.rs` (PDF hard line-break joiner + pure-symbol code noise detector) and `lang_detect.rs` (`detect_direction` heuristic).
- [ ] **Step 3:** Implement `tech_shield.rs` deterministic placeholder masking (`<__GL_0__>`, `<__GL_1__>`, ...) and restoration for backticks, identifiers, CLI flags, URLs, and software engineering terms.
- [ ] **Step 4:** Implement async `gtx_client.rs` (translation + IPA phonetic `dt=rm` + POS `dt=bd`), optional `llm_client.rs` (`casual` vs `formal` prompt formatter for OpenAI-compatible / Gemini / Ollama using `native-tls`), and `CancellationRegistry` keyed by `req_id`.
- [ ] **Step 5:** Add comprehensive Rust unit tests and pass `cargo test` + `cargo clippy -- -D warnings`.

## 1. Context & Objective ("The Why & What")
- **Problem:** Developer teks sering rusak saat diterjemahkan mentah: patah baris PDF memecah kalimat, istilah teknis (`idempotent`, `retry handler`, `webhook`, `race condition`, `--workspace-status`, `camelCase`) diterjemahkan harfiah menjadi aneh, dan pengguna butuh pembatalan instan (`Esc`) serta nada `Casual` vs `Formal` saat membalas pesan (`ID -> EN`).
- **End Goal:** Pipeline terjemahan Rust asinkron yang bersih, sangat cepat (`< 250ms` lewat GTX + schannel), melindungi token teknis saat `tech_safe = true`, membatalkan request lama otomatis lewat `CancellationToken`, dan aman tanpa memblokir thread UI.

## 2. Seams & Blast Radius (Work Boundary)
- **Allowed Target Files (Create / Modify):**
  - `src-tauri/src/translator/mod.rs` (public `TranslatorService` + `CancellationRegistry`)
  - `src-tauri/src/translator/sanitizer.rs`
  - `src-tauri/src/translator/tech_shield.rs`
  - `src-tauri/src/translator/lang_detect.rs`
  - `src-tauri/src/translator/gtx_client.rs`
  - `src-tauri/src/translator/llm_client.rs`
- **Forbidden Files / Directories:**
  - DO NOT modify `src/` (frontend), `src-tauri/src/wordbook/*`, `src-tauri/src/platform/*`, or final `main.rs` wiring (handled in Wave 4; only export module APIs cleanly cleanly inside `translator/mod.rs`).
- **Dependencies:**
  - Use crates declared in `src-tauri/Cargo.toml` (`reqwest` with `native-tls`, `tokio`, `tokio-util`, `serde`, `serde_json`, `thiserror`).

## 3. Acceptance Criteria
- [ ] 1. `sanitizer::clean_source_text` joins single PDF/reader soft line-breaks into spaces, fixes hyphenated PDF line splits (`re-\ntry` -> `retry` or preserved token), preserves double newlines (`\n\n`) and markdown fenced code blocks, and exposes `is_pure_code_noise(text)` (ignoring selections like `{ (); }` or numbers only).
- [ ] 2. `tech_shield::protect_tokens` masks: inline `` `code` ``, URLs/paths, CLI flags (`--foo`, `-rf`), `camelCase`/`PascalCase`/`snake_case`/`SCREAMING_SNAKE` identifiers, and curated dev glossary phrases (`retry handler`, `idempotent`, `webhook`, `payload`, `race condition`, `throughput`, `concurrency`, `deprecated`, `deadlock`, `middleware`) into indexed placeholders (`__GLOSS_0__` / `<__GL_0__>`), and `restore_tokens` restores the exact original spelling even if translation engine alters spacing around punctuation.
- [ ] 3. `lang_detect::detect_en_or_id` evaluates `>= 2` natural-language words (after stripping Tech-Safe tokens) and only auto-suggests `id-en` or `en-id` when confidence threshold is met; obeys `directionLockedByUser` on callers.
- [ ] 4. `gtx_client::translate` queries Google GTX async endpoint via `reqwest` (`schannel`), parses multi-segment translated text cleanly, and extracts `phonetic` (`dt=rm`) and `part_of_speech` (`dt=bd`) when translating single words or short idioms.
- [ ] 5. `llm_client::translate_with_tone` supports OpenAI-compatible, Gemini, and local Ollama (`http://localhost:11434`) endpoints when user configures BYOK; formats system instructions strictly for `"casual"` (Slack/Discord dev tone) vs `"formal"` (Email/PR/Client tone) without adding conversational filler or preamble.
- [ ] 6. `CancellationRegistry` cancels any prior active `req_id` when a newer request starts or when `cancel(req_id)` is invoked (`Esc` during Loading shimmer), returning `Err(GlossaError::Cancelled)` without emitting stale translations.

## 4. Edge Cases & Failure Scenarios
1. **Empty / Whitespace-Only Input:** Return `Err(GlossaError::EmptyInput)` immediately with zero HTTP network calls.
2. **Literal Placeholder Collision:** If user source text already literally contains `<__GL_0__>`, escape/disambiguate token prefix dynamically per request so masking never corrupts user text.
3. **Long Multi-Paragraph Input (`> 4500` chars):** Split cleanly on paragraph/sentence boundaries before calling GTX and reassemble in order without dropping paragraphs.
4. **Network Timeout / Offline / 429 Rate Limit:** Apply deterministic `8s` timeout; map network/HTTP errors into clean typed `GlossaError::Network(String)` instead of panicking.
5. **Cancellation Mid-Flight:** Cancelling `req_id` while `tokio::select!` awaits HTTP immediately aborts the future cleanly.

## 5. Worker Gap-Finding & Improvement Protocol
- Audit `tech_shield.rs` regex/scanner performance (avoid catastrophic backtracking on long inputs; prefer single-pass scanner or bounded regex).
- Test edge cases where translation API returns lowercase/uppercase placeholder drift (`<__gl_0__>` vs `<__GL_0__>`).
- Record any edge cases solved in `tickets/TKT-742-02-translation-pipeline-tech-shield/penjelasan.md`.

## 6. Verification Commands
```powershell
cargo test --manifest-path src-tauri/Cargo.toml translator::
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
```

## 7. Deliverable Documentation
- Create `tickets/TKT-742-02-translation-pipeline-tech-shield/penjelasan.md` (and mirror to `REVIEW_TKT-742-02.md`) following the standard 5-section format with raw `cargo test` and `cargo clippy` output.
