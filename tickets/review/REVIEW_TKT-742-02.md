# TKT-742-02: Rust Translation Pipeline, Tech-Safe Shield, Tone & Cancellation

## 1. Feature Overview

Implemented the complete asynchronous Rust translation pipeline inside `src-tauri/src/translator/` for Glossa without modifying shared foundation files or adding new Cargo dependencies. The module delivers:

- **PDF Source Sanitizer (`sanitizer.rs`)**: Joins single soft PDF/reader line-breaks into spaces, repairs hyphenated line splits (`re-\ntry` -> `retry`, `UTF-\n8` -> `UTF-8`, and Unicode soft hyphen `U+00AD`), preserves paragraph breaks (`\n\n`) and markdown fenced code blocks verbatim, and exposes `is_pure_code_noise(text)` to filter pure symbol/numeric selections.
- **Single-Pass Tech-Safe Shield (`tech_shield.rs`)**: Linear-time scanner (zero regex backtracking) that masks fenced code blocks, inline backticks, URLs, Windows/Unix file paths, CLI flags (`--foo`, `--manifest-path=...`, `-rf`), `camelCase`/`PascalCase`/`snake_case`/`SCREAMING_SNAKE`/scoped identifiers, and curated developer glossary phrases (`retry handler`, `idempotent`, `webhook`, `payload`, `race condition`, `throughput`, `concurrency`, `deprecated`, `deadlock`, `middleware`) into dynamically disambiguated placeholders (`<__GL_0__>`, `<__GL1_0__>`, etc.). Restoration tolerates engine-induced case drift and spacing around brackets or underscores.
- **Language Auto-Detection (`lang_detect.rs`)**: Strips Tech-Safe tokens before scoring English vs Indonesian natural-language words, enforces a minimum of 2 natural-language words plus dominance and margin confidence thresholds, and respects `direction_locked_by_user` via `suggest_direction`.
- **Async GTX & BYOK/Local LLM Clients (`gtx_client.rs`, `llm_client.rs`)**: Uses `reqwest` (`native-tls` / Windows schannel) with an 8-second timeout, cleanly chunks multi-paragraph and oversized single-paragraph text above 4500 characters along paragraph/sentence/word/UTF-8 boundaries, parses Google GTX multi-segment output plus phonetic (`dt=rm`) and part-of-speech (`dt=bd`) metadata for short queries, and supports `OpenaiCompatible`, `Gemini`, and local `Ollama` (`http://localhost:11434`) with strict `Casual` vs `Formal` zero-filler prompts.
- **Service Orchestration & Cancellation (`mod.rs`)**: Exposes `TranslatorService` and `CancellationRegistry` keyed by `req_id` using `tokio_util::sync::CancellationToken` with RAII `RegistrationGuard` cleanup, cancelling prior active requests automatically and aborting in-flight `tokio::select!` futures cleanly into `ErrorCode::Cancelled`.

## 2. Changes Breakdown

All changes remain strictly within the ticket blast radius:

- `src-tauri/src/translator/sanitizer.rs` (created): Implements `clean_source_text`, `is_pure_code_noise`, fenced code block preservation, hyphenated line-break repair, and 7 unit tests.
- `src-tauri/src/translator/tech_shield.rs` (created): Implements `ProtectedText`, `protect_tokens`, `restore_tokens`, `strip_tech_tokens`, dynamic placeholder prefix disambiguation, and 7 unit tests.
- `src-tauri/src/translator/lang_detect.rs` (created): Implements `detect_en_or_id`, `suggest_direction`, Indonesian/English high-signal lexicons and morphological scoring, and 5 unit tests.
- `src-tauri/src/translator/gtx_client.rs` (created): Implements `GtxClient`, `GtxOutput`, `TextChunk`, `build_http_client`, `build_gtx_url`, `parse_gtx_response`, `split_into_chunks`, `reassemble_chunks`, HTTP/transport error mappers, and 6 offline unit tests.
- `src-tauri/src/translator/llm_client.rs` (created): Implements `LlmClient`, `PreparedLlmRequest`, `translate_with_tone`, `build_system_prompt`, `prepare_request`, `parse_llm_response` for OpenAI-compatible, Gemini, and Ollama providers, and 5 offline unit tests.
- `src-tauri/src/translator/mod.rs` (updated): Adds `#![allow(dead_code)] // Wired into ipc.rs/main.rs in TKT-742-08`, re-exports all five submodules, implements `CancellationRegistry`, `RegistrationGuard`, `ProviderTranslation`, `TranslatorService`, and 4 async unit tests.

## 3. Architectural Rationale ("The Why")

- **Single-Pass Scanner Instead of Regex**: `src-tauri/Cargo.toml` intentionally avoids the `regex` crate to keep binary size small and eliminate catastrophic backtracking risks on arbitrary clipboard or PDF text. A monotonic byte-index scanner processes input in `O(n)` time while respecting UTF-8 boundaries and token priority (fences > inline backticks > URLs > file paths > CLI flags > glossary phrases > code identifiers).
- **Dynamic Prefix Disambiguation**: Checking the lowercased input before selecting `__GL_` (falling back to `__GL1_`, `__GL2_`, etc.) guarantees that literal occurrences of `<__GL_0__>` in user text never collide with generated placeholders even when a translation engine lowercases placeholder text.
- **Edge Cases Caught and Resolved During Verification**:
  1. Unbracketed placeholder restoration initially allowed leading space skipping before the first underscore, which merged the preceding word into the restored token (`dan __GL_1__` -> `danretry handler`). Tightening `match_placeholder` so spaces are only skipped after `<` or after the first matched prefix byte eliminated the bug.
  2. Literal `<__GL_0__>` in user input contains `__GL_0__` (a snake-like token), which is safely masked under the disambiguated `__GL1_` prefix and restored back to literal `<__GL_0__>` without corruption.
  3. Reusing `tech_shield::strip_tech_tokens` inside `lang_detect` prevents technical English terms (`retry handler`, `webhook`, `camelCase`, URLs) from skewing Indonesian developer messages toward English detection.
- **Deterministic Offline Testability**: Separating request preparation (`build_gtx_url`, `prepare_request`), response parsing (`parse_gtx_response`, `parse_llm_response`), chunking (`split_into_chunks`), and injectable async execution (`TranslatorService::translate_with_runner`) keeps all 34 translator unit tests fast, deterministic, and completely offline.
- **Race-Free Cancellation Cleanup**: Storing a monotonic `generation` ID alongside `req_id` inside `CancellationRegistry` ensures a dropped `RegistrationGuard` from a cancelled older request can never clear a newer request's active registration.

## 4. Testing & Verification Evidence

All verification commands were executed in `C:/Users/rivol/orca/workspaces/Translate/tkt-742-02-translator-shield` with zero failures and zero clippy warnings:

### `cargo test --manifest-path src-tauri/Cargo.toml translator::`

```text
running 34 tests
test translator::lang_detect::tests::detects_indonesian_prose_even_with_tech_tokens ... ok
test translator::lang_detect::tests::detects_english_prose_even_with_tech_tokens ... ok
test translator::llm_client::tests::prepares_ollama_request_without_api_key_and_parses_response ... ok
test translator::gtx_client::tests::rejects_malformed_or_empty_gtx_payload ... ok
test translator::llm_client::tests::rejects_missing_api_key_for_remote_providers ... ok
test translator::gtx_client::tests::chunks_long_multi_paragraph_input_preserving_order_and_boundaries ... ok
test translator::llm_client::tests::prepares_openai_compatible_request_and_parses_response ... ok
test translator::gtx_client::tests::builds_expected_gtx_url_and_query_params ... ok
test translator::gtx_client::tests::maps_http_rate_limit_and_error_statuses_to_network_error ... ok
test translator::lang_detect::tests::respects_user_direction_lock ... ok
test translator::lang_detect::tests::returns_none_for_fewer_than_two_natural_words ... ok
test translator::gtx_client::tests::chunks_oversized_single_paragraph_on_sentence_and_utf8_boundaries ... ok
test translator::llm_client::tests::builds_strict_casual_and_formal_prompts_without_filler ... ok
test translator::llm_client::tests::prepares_gemini_request_and_parses_response ... ok
test translator::gtx_client::tests::parses_multi_segment_gtx_response_with_phonetic_and_pos ... ok
test translator::lang_detect::tests::returns_none_when_confidence_threshold_not_met ... ok
test translator::tech_shield::tests::disambiguates_placeholder_prefix_on_literal_collision ... ok
test translator::sanitizer::tests::preserves_markdown_fenced_code_blocks_verbatim ... ok
test translator::sanitizer::tests::repairs_hyphenated_pdf_line_splits ... ok
test translator::tech_shield::tests::strips_tech_tokens_cleanly_for_language_detection ... ok
test translator::sanitizer::tests::detects_pure_code_noise ... ok
test translator::sanitizer::tests::does_not_flag_natural_language_as_code_noise ... ok
test translator::sanitizer::tests::keeps_spaced_dash_as_normal_soft_break ... ok
test translator::sanitizer::tests::preserves_double_newlines_and_normalizes_crlf ... ok
test translator::tech_shield::tests::masks_windows_and_unix_file_paths ... ok
test translator::tech_shield::tests::restores_placeholders_with_case_and_spacing_drift ... ok
test translator::tech_shield::tests::masks_all_required_dev_glossary_terms_preserving_original_case ... ok
test translator::tests::empty_or_whitespace_input_returns_empty_input_without_calling_provider ... ok
test translator::tests::pipeline_sanitizes_protects_and_restores_tokens_with_drift ... ok
test translator::tests::newer_request_cancels_prior_in_flight_request ... ok
test translator::tech_shield::tests::does_not_mask_ordinary_capitalized_words_or_prose_slashes ... ok
test translator::sanitizer::tests::joins_single_pdf_soft_line_breaks ... ok
test translator::tests::explicit_cancel_aborts_in_flight_request_cleanly ... ok
test translator::tech_shield::tests::masks_and_restores_all_technical_token_classes ... ok

test result: ok. 34 passed; 0 failed; 0 ignored; 0 measured; 22 filtered out; finished in 0.01s
```

### `cargo test --manifest-path src-tauri/Cargo.toml`

```text
running 56 tests
...
test result: ok. 56 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
```

### `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`

```text
    Checking glossa v0.1.0 (C:\Users\rivol\orca\workspaces\Translate\tkt-742-02-translator-shield\src-tauri)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 10.10s
```

## 5. Security & Breaking Changes Check

- **API Key Hygiene**: Gemini API keys are transmitted via the `x-goog-api-key` HTTP header rather than URL query parameters to avoid credential leakage in URL logs; remote OpenAI-compatible and Gemini endpoints validate non-empty API keys before issuing any network request.
- **Transport & Timeout Safety**: All HTTP requests use `reqwest` with Windows `native-tls` (`schannel`) and a hard 8-second timeout; empty/whitespace inputs short-circuit with `ErrorCode::EmptyInput` before any network call.
- **No Unbounded Backtracking or Panics**: All text scanning and chunking operates in linear time on valid UTF-8 boundaries without `unwrap()` on untrusted network data; malformed JSON and HTTP 429/5xx errors map cleanly to `GlossaError { code: ErrorCode::Network, .. }`.
- **Zero Breaking Changes**: Reused existing `crate::config::{Direction, ReplyTone, TranslationProvider, AiProviderConfig}` and `crate::ipc::{TranslateRequest, TranslateResponse, ErrorCode, GlossaError}` types without touching `Cargo.toml`, `Cargo.lock`, `main.rs`, `ipc.rs`, `config.rs`, `wordbook/*`, `platform/*`, or `src/*`.
