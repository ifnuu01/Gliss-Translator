# Glossa: System Design, Code Contracts & Sequence Diagrams

> [!IMPORTANT]
> Dokumen ini telah diselaraskan **100% dengan seluruh revisi desain terbaru** pada [popup_ui_prototype.html](file:///C:/Users/rivol/.gemini/antigravity/brain/edbd8ce9-d6e9-46e0-a418-30923ecb7ec3/popup_ui_prototype.html) dan [DESIGN.md](file:///c:/Users/rivol/Kantor/Translate/design-refs/DESIGN.md). Seluruh fitur lama yang sudah dibatalkan (seperti layar *Quick Reply* terpisah, *Replace/Auto-Paste*, tombol *Lihat Arti / Sembunyikan Arti*, pelacakan nama aplikasi `VS Code`/`Chrome`, serta campur-aduk bahasa menu) telah dihapus bersih dari arsitektur kode.

---

## 1. Ringkasan Fitur Final yang Dikunci ke Arsitektur

| Modul Produk | Spesifikasi Final Hasil Revisi | Implikasi di Arsitektur Kode |
| :--- | :--- | :--- |
| **100% English UI Chrome** | Seluruh label menu, header, placeholder, tooltip, tombol, dan status memakai Bahasa Inggris ringkas (`English to Indonesian`, `Quick Actions`, `Search saved words...`, `[ All \| Today ]`). | Satu kamus konstanta UI berbahasa Inggris statis (`zero i18n runtime overhead`); Bahasa Indonesia hanya berupa data input/terjemahan. |
| **Magnetic Edge Dock (`G`)** | Handle `44x44px` berisi logo **Folded Monolith G** saja; menempel rapat di tepi kiri (`rounded-r-full`) atau kanan (`rounded-l-full`), jadi lingkaran penuh saat di-*drag*, meluncur magnetis ke tepi terdekat, bebas naik-turun, opsi *Idle Edge Peek* (`6px`), dan selalu `HWND_TOPMOST`. | Dirender sebagai **Native Win32 Layered Window (`Direct2D`)** tanpa membuka WebView2 kedua (`< 300 KB` RAM), dikawal oleh `EVENT_SYSTEM_FOREGROUND` Z-Order Keeper. |
| **Selection Mini-Capsule** | Kapsul Smoked Glass `34px` `rounded-full` tepat di bawah teks yang diblok: **`[ G Translate Alt+Q \| Save Word ]`**. Tanpa nama aplikasi sumber. | Dirender sebagai **Native Win32 Layered Window (`WS_EX_NOACTIVATE`)** sehingga fokus dan blok biru teks di aplikasi asal tidak pernah hilang. |
| **Unified Bidirectional Translate** | Satu layar Split Card dua arah (`EN <-> ID`): kolom kiri selalu `<textarea>` yang bisa langsung diedit/diketik, tombol tengah **`⇄` Swap Languages (`Alt+S`)**, kapsul **`[ Casual \| Formal ]` (`28px`)** muncul halus saat `ID -> EN`, kapsul switch **`Tech-Safe` (`28px`)**, dan tombol **`Pin` (`28px`)**. | Satu komponen utama `TranslateView.tsx` di dalam **satu-satunya instance WebView2** (dengan `ICoreWebView2_3::TrySuspend` saat *idle*). |
| **Copy-Only Action Dock** | Tidak ada fitur *auto-paste* ke aplikasi lain. Kapsul kanan bawah (`32px`, `rounded-full`) hanya berisi **`Copy Translation [↵] \| Save [Ctrl][S]`**, dan tombol kiri bawah (`32x32px`) melipat/membuka `Quick Actions` (*Compact Mode*). | Menghapus seluruh kode injeksi `SendInput(Ctrl+V)` yang rawan salah tempel di IDE/Slack. |
| **Lifelong Personal Wordbook** | Menyimpan kosakata secara permanen lintas waktu (`wordbook.db`), dilengkapi pencarian instan (`Search saved words...`), filter geser **`[ All \| Today ]` (`28px`)**, grup kronologis **`Today` / `Yesterday` / `Earlier`**, dan arti langsung tampil (tanpa tombol *Lihat Arti*). | Satu tabel SQLite terindeks pada `saved_at_epoch` dan `source_text_lower` tanpa kolom `source_app` atau `mastered` yang mubazir. |
| **Scrollbar-Free + Shimmer + States** | Tanpa batang *scrollbar* bawaan Windows (`scrollbar-width: none`), diganti **CSS `mask` edge fade** di kedua kolom Translate maupun Wordbook; *Loading* memakai *staggered shimmer skeleton* + `Cancel [Esc]`; *Admin Restriction* memakai kartu peringatan bersih + 1-klik **`Snap OCR [Alt+Shift+Q]`**. | Pembatalan request instan memakai `tokio_util::sync::CancellationToken` di Rust; deteksi jendela Admin memakai pemeriksaan `UIPI` / integritas proses ringan. |

---

## 2. Diagram Arsitektur Komponen & Memori (`< 18 MB` Idle Target)

Untuk mencegah pembengkakan RAM akibat membuka banyak proses Chromium/WebView2, Glossa memisahkan **jendela mikro yang hidup 24/7** (digambar native oleh Win32 Direct2D) dari **jendela utama SolidJS** (satu WebView2 yang otomatis tidur saat tidak dipakai):

```mermaid
flowchart LR
    subgraph OS["Windows 11 Desktop & Win32 Layer"]
        Hook["WinEvent & Hotkey Listener (Alt+Q, Alt+W, Selection)"]
        ZKeep["Foreground Z-Order Keeper (EVENT_SYSTEM_FOREGROUND)"]
        Edge["Native Edge Dock HWND (44x44 Direct2D TOPMOST)"]
        Pill["Native Selection Capsule HWND (Direct2D NOACTIVATE)"]
    end

    subgraph Core["Glossa Rust Core (Tauri v2 Backend)"]
        Ext["Zero-History Text Extractor (UIAutomation + Ctrl+C)"]
        OCR["Native Offline Snap OCR (Windows.Media.Ocr)"]
        Pipe["Translation Pipeline (Sanitizer + Tech-Safe + Tone)"]
        DB[("SQLite Wordbook (wordbook.db)")]
    end

    subgraph UI["Single WebView2 Instance (SolidJS + Tailwind v4)"]
        Shell["Smoked Glass Shell (Acrylic + TrySuspend Idle)"]
        TView["TranslateView.tsx (EN-ID Split Card + Mask Fade)"]
        WView["WordbookView.tsx (Search + All/Today + Date Groups)"]
        SView["SettingsView.tsx (Hotkeys, Edge Dock, AI BYOK)"]
    end

    Hook --> Ext
    ZKeep --> Edge
    Ext --> Pill
    Edge -->|"Click / Drag Snap"| Shell
    Pill -->|"Click Translate"| Shell
    Pill -->|"Click Save Word"| Pipe
    OCR --> Pipe
    Pipe <--> TView
    Pipe --> DB
    DB <--> WView
    Shell --> TView
    Shell --> WView
    Shell --> SView
```

---

## 3. Sequence Diagrams untuk 4 Alur Utama

### Alur 1: Magnetic Edge Dock (`Drag`, `Morphing`, `Z-Order Keeper`, & `Toggle Pop-up`)

Menjelaskan bagaimana tab huruf **G** menempel rapat di tepi kiri/kanan laptop, berubah bentuk mulus, meluncur magnetis, dan tidak pernah tertimpa jendela kerja normal:

```mermaid
sequenceDiagram
    autonumber
    actor User
    participant Win as Windows DWM / Monitor API
    participant Dock as Edge Dock HWND (Direct2D)
    participant Rust as Window Coordinator (Rust)
    participant Web as Main Popup (WebView2 SolidJS)

    Note over Win,Dock: Saat user berpindah aplikasi (VS Code, Chrome, Zoom)
    Win-->>Rust: EVENT_SYSTEM_FOREGROUND
    Rust->>Dock: SetWindowPos(HWND_TOPMOST, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)

    User->>Dock: PointerDown + geser mouse >= 4px (Mulai Drag)
    Dock->>Dock: Morph radius -> 9999px (lingkaran penuh) & ikuti kursor 1:1

    User->>Dock: PointerUp (Lepas mouse di area layar mana pun)
    Dock->>Win: MonitorFromPoint() -> ambil batas kerja rcWork (di atas Taskbar)
    alt Titik lepas berada di belahan KIRI monitor
        Dock->>Dock: Animasi spring (460ms) ke x = rcWork.left
        Dock->>Dock: Morph radius -> 0 9999px 9999px 0 (Rounded-Right)
    else Titik lepas berada di belahan KANAN monitor
        Dock->>Dock: Animasi spring (460ms) ke x = rcWork.right - 44
        Dock->>Dock: Morph radius -> 9999px 0 0 9999px (Rounded-Left)
    end
    Dock->>Rust: Simpan { side, y_ratio } ke config.json (debounced)

    User->>Dock: Klik cepat (< 4px gerakan) pada tab G
    alt Main Popup sedang tertutup / minimized
        Dock->>Rust: Toggle Open dari posisi Edge Dock
        Rust->>Web: Resume WebView2 + posisikan Pop-up di samping Edge Dock
    else Main Popup sedang terbuka dan tidak di-Pin
        Dock->>Rust: Toggle Minimize ke Edge Dock
        Rust->>Web: Animasi tutup halus + jadwalkan TrySuspend timer (3 menit)
    end
```

---

### Alur 2: Global Selection Mini-Capsule (`Translate [Alt+Q] | Save Word`) & Deteksi Admin (`UIPI`)

Menjelaskan bagaimana memblok teks memunculkan kapsul tanpa mencuri fokus, tidak mengotori `Win + V` Clipboard History, tidak mengambil nama aplikasi (`VS Code`), dan menangani jendela *Administrator* secara elegan:

```mermaid
sequenceDiagram
    autonumber
    actor User
    participant Win as Windows OS (UIAutomation / Clipboard)
    participant Rust as Extractor & Selection Hook
    participant Pill as Selection Capsule HWND
    participant Pipe as Translation + Wordbook Engine
    participant Web as Main Popup (SolidJS)

    User->>Win: Blok teks dengan mouse (MouseUp) atau tekan Alt+Q
    Win-->>Rust: EVENT_OBJECT_TEXTSELECTIONCHANGED (debounce 80ms + cek IDC_IBEAM)

    Rust->>Win: Cek integritas jendela aktif (Apakah Elevated / Run as Admin?)
    alt Jendela aktif berstatus Administrator (UIPI Restricted) & User menekan Alt+Q
        Rust->>Web: Buka Pop-up dalam mode "Elevated Window Notice"
        Web-->>User: Kartu peringatan merah halus + tombol [ Snap OCR Alt+Shift+Q ]
    else Jendela aplikasi normal
        Rust->>Win: Coba baca teks via IUIAutomationTextPattern (0 sentuhan clipboard)
        opt Jika aplikasi tidak mendukung UIAutomation
            Rust->>Win: Pasang penanda ExcludeClipboardContentFromMonitorProcessing
            Rust->>Win: Lepas modifier Alt + kirim Ctrl+C + tunggu GetClipboardSequenceNumber()
            Rust->>Win: Pulihkan isi clipboard asli pengguna
        end

        Rust->>Rust: Filter noise (abaikan jika kosong atau murni simbol kode "{ (); }")

        alt Dipicu dari blok mouse biasa (Selection Pill aktif)
            Rust->>Pill: Tampilkan [ G Translate Alt+Q | Save Word ] 6px di bawah seleksi
            alt User klik "Translate"
                Pill->>Rust: Sembunyikan kapsul & kirim teks ke Main Popup
                Rust->>Web: Buka TranslateView (EN -> ID) & mulai terjemahkan
            else User klik "Save Word" (Simpan Cepat 1-Klik tanpa buka jendela besar)
                Pill->>Pipe: Terjemahkan + ambil IPA/POS di background
                Pipe->>Pipe: Upsert ke SQLite wordbook.db (grup "Today")
                Pipe-->>Pill: Ubah label menjadi "Saved" (900ms) lalu tutup halus
            end
        else Dipicu langsung via hotkey Alt+Q
            Rust->>Web: Langsung buka TranslateView & terjemahkan teks terpilih
        end
    end
```

---

### Alur 3: Unified Bidirectional Translate, `Tech-Safe` Shield, Tone (`Casual | Formal`), & `Cancel [Esc]`

Menjelaskan alur satu layar terpadu untuk membaca terjemahan (`EN -> ID`) maupun mengetik balasan kerja (`ID -> EN`) lengkap dengan pelindung istilah teknis koding:

```mermaid
sequenceDiagram
    autonumber
    actor User
    participant UI as TranslateView.tsx (SolidJS)
    participant IPC as Tauri IPC Channel
    participant Shield as Tech-Safe Token Shield (Rust)
    participant Engine as GTX / Optional AI Provider

    User->>UI: Teks masuk ke kolom kiri (dari seleksi atau ketik manual + debounce 220ms)
    UI->>UI: Tampilkan shimmer skeleton (.rc-skeleton-bar) + pulse "Translating text..."
    UI->>IPC: invoke("translate_text", { text, direction, tech_safe, tone, req_id })
    Note over IPC: Batalkan CancellationToken milik req_id sebelumnya jika masih jalan

    IPC->>Shield: Sanitize PDF line-breaks + deteksi istilah teknis (jika tech_safe == true)
    Note over Shield: Mask backticks, camelCase, snake_case, CLI flags, and dev terms ("retry handler", "idempotent", "webhook") as <__GL_0__>

    alt direction == "en-id" (atau "id-en" dengan engine standar gratis)
        Shield->>Engine: Request HTTP async (schannel native-tls) + ambil fonetik/POS jika 1-2 kata
    else direction == "id-en" dengan AI BYOK / Local Ollama aktif
        Shield->>Engine: Format prompt ketat sesuai tone ("casual" Slack vs "formal" Email/PR)
    end

    alt User menekan tombol [Esc] atau klik "Cancel" saat loading
        User->>UI: Tekan Esc
        UI->>IPC: invoke("cancel_translation", { req_id })
        IPC-->>UI: Hentikan request seketika tanpa update teks basi
    else Hasil terjemahan selesai
        Engine-->>Shield: Teks hasil terjemahan mentah
        Shield->>Shield: Kembalikan <__GL_0__> menjadi istilah teknis asli secara utuh
        Shield-->>UI: Return { translated_text, phonetic, part_of_speech }
        UI->>UI: Transisi halus teks ke kolom kanan (rata kiri + mask scroll fade jika panjang)
    end

    opt User klik tombol tengah [⇄] atau tekan Alt+S
        User->>UI: Klik Swap Languages (⇄)
        UI->>UI: Animasi crossfade-glide 135ms, tukar EN <-> ID, buka/tutup kapsul [Casual | Formal]
    end

    opt User tekan [Enter] atau klik "Copy Translation"
        User->>UI: Tekan Enter
        UI->>IPC: invoke("copy_clean_text", { text: translated_text })
        UI->>UI: Ubah label kapsul menjadi "Copied" selama 1000ms
    end
```

---

### Alur 4: Lifelong Personal Wordbook (`Alt+W`), Instant Search & `[ All | Today ]` Filter

Menjelaskan penyimpanan kosakata lintas waktu, pencarian cepat tanpa lag, serta pengelompokan tanggal `Today`, `Yesterday`, dan `Earlier`:

```mermaid
sequenceDiagram
    autonumber
    actor User
    participant UI as WordbookView.tsx (SolidJS)
    participant IPC as Tauri IPC Channel
    participant DB as SQLite (rusqlite)

    User->>UI: Tekan Alt+W atau klik Quick Action "Open Wordbook"
    UI->>IPC: invoke("query_wordbook", { query: "", filter: "all" })
    IPC->>DB: SELECT id, term, phonetic, pos, meaning, saved_at FROM words ORDER BY saved_at DESC LIMIT 300
    DB-->>IPC: Rows (< 0.3ms dari indeks lokal)
    IPC->>IPC: Hitung bucket tanggal lokal ("Today", "Yesterday", "Earlier" + label "Nov 19")
    IPC-->>UI: Return daftar terkelompok + total_count

    UI-->>User: Render baris tanpa scrollbar (CSS mask fade) + fokus langsung ke "Search saved words..."

    par Pencarian Real-Time & Filter Kapsul [ All | Today ]
        User->>UI: Ketik kata kunci atau geser kapsul ke "Today"
        UI->>IPC: invoke("query_wordbook", { query, filter })
        IPC->>DB: Query terindeks (WHERE saved_date = today AND term/meaning LIKE %q%)
        DB-->>UI: Update daftar secara in-place + reset baris terpilih ke indeks 0
    and Navigasi Keyboard & Pelafalan Audio
        User->>UI: Tekan ArrowDown / ArrowUp
        UI->>UI: Pindahkan highlight baris + scrollIntoView({ block: "nearest" })
        User->>UI: Klik ikon Speaker pada kata
        UI->>UI: Putar pelafalan en-US (Web Speech / WinRT SpeechSynthesis)
    end
```

---

## 4. Kontrak Kode & Skema Data (Acuan Eksak Implementasi Tiket)

### A. Skema Tabel SQLite (`%APPDATA%\Glossa\wordbook.db`)
Hanya satu tabel ramping tanpa `source_app` dan tanpa kolom *flashcard hide/reveal*:

```sql
CREATE TABLE IF NOT EXISTS saved_words (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    term            TEXT NOT NULL,
    term_lower      TEXT NOT NULL UNIQUE,
    phonetic        TEXT NOT NULL DEFAULT '',
    part_of_speech  TEXT NOT NULL DEFAULT '',
    meaning         TEXT NOT NULL,
    saved_date      TEXT NOT NULL,          -- Format lokal 'YYYY-MM-DD' untuk filter [Today] cepat
    saved_at_epoch  INTEGER NOT NULL        -- Unix timestamp (detik) untuk urutan kronologis
);

CREATE INDEX IF NOT EXISTS idx_saved_words_date  ON saved_words(saved_date, saved_at_epoch DESC);
CREATE INDEX IF NOT EXISTS idx_saved_words_epoch ON saved_words(saved_at_epoch DESC);
```
> *Catatan Upsert:* Jika pengguna menyimpan kata yang sudah pernah disimpan sebelumnya (`ON CONFLICT(term_lower)`), Glossa memperbarui `meaning` dan mengangkat `saved_date` / `saved_at_epoch` ke hari ini agar kata yang sedang dipelajari ulang naik ke grup `Today`.

---

### B. Kontrak Tauri v2 IPC (`Rust <-> TypeScript SolidJS`)

```typescript
// src/lib/types.ts
export type Direction = "en-id" | "id-en";
export type ReplyTone = "casual" | "formal";
export type DockSide = "left" | "right";
export type WordbookFilter = "all" | "today";
export type DateBucket = "Today" | "Yesterday" | "Earlier";

export interface TranslateRequest {
  reqId: number;
  text: string;
  direction: Direction;
  techSafe: boolean;
  tone: ReplyTone;
}

export interface TranslateResponse {
  reqId: number;
  translatedText: string;
  detectedDirection?: Direction;
  phonetic?: string;
  partOfSpeech?: string;
}

export interface WordEntry {
  id: number;
  term: string;
  phonetic: string;
  pos: string;
  meaning: string;
  group: DateBucket;
  dateLabel: string; // "Today", "Yesterday", "Nov 19"
}

export interface EdgeDockConfig {
  enabled: boolean;
  side: DockSide;
  yRatio: number;     // 0.05 .. 0.92 dari tinggi rcWork monitor
  idleEdgePeek: boolean;
}
```

Daftar `#[tauri::command]` di sisi Rust (`src-tauri/src/ipc.rs`):
1. `translate_text(req: TranslateRequest) -> Result<TranslateResponse, GlossaError>`
2. `cancel_translation(req_id: u64) -> ()`
3. `copy_clean_text(text: String) -> Result<(), GlossaError>`
4. `save_word(term: String, meaning: String, phonetic: Option<String>, pos: Option<String>) -> Result<WordEntry, GlossaError>`
5. `query_wordbook(query: String, filter: WordbookFilter) -> Result<WordbookPayload, GlossaError>`
6. `delete_word(id: i64) -> Result<(), GlossaError>`
7. `get_edge_dock_state() -> EdgeDockConfig` / `set_edge_dock_state(cfg: EdgeDockConfig) -> Result<(), GlossaError>`
8. `set_window_pinned(pinned: bool) -> ()` / `minimize_to_edge_dock() -> ()`
9. `trigger_snap_ocr() -> Result<String, GlossaError>`

---

## 5. Struktur Folder Kode Final (`Tauri v2 + SolidJS + Rust Win32`)

```text
c:\Users\rivol\Kantor\Translate\
├── design-refs/                       # Referensi visual resmi, glossa-logo.svg, & DESIGN.md
├── tickets/                           # Spesifikasi tiket terstruktur untuk Orca Child Worktrees
├── src/                               # Frontend SolidJS + TypeScript + Tailwind CSS v4 (~7 KB runtime)
│   ├── index.tsx                      # Entry point tunggal
│   ├── App.tsx                        # Shell Smoked Glass + router in-memory (Translate | Wordbook | Error | Empty)
│   ├── lib/
│   │   ├── types.ts                   # Kontrak tipe IPC & state aplikasi
│   │   └── ipc.ts                     # Wrapper invoke() & listener event Tauri
│   ├── components/
│   │   ├── HeaderBar.tsx              # [Folded Monolith G] + Mode Title + [Casual|Formal] + [Tech-Safe] + [Pin]
│   │   ├── BottomCapsuleBar.tsx       # Left circle toggle (Compact Mode) + Right [Copy Translation | Save]
│   │   ├── GlidingSegmented.tsx       # Kapsul 28px serbaguna ([Casual|Formal], [All|Today], [Dock Left|Dock Right])
│   │   └── ScrollMaskArea.tsx         # Kontainer scrollbar-width: none + CSS @property mask fade
│   ├── views/
│   │   ├── TranslateView.tsx          # Split card 2-arah, textarea auto-grow, tombol ⇄, shimmer skeleton
│   │   ├── WordbookView.tsx           # Search instan, filter [All|Today], grup Today/Yesterday/Earlier, Arrow nav
│   │   ├── StatusNoticeView.tsx       # Ready to Translate (Empty) & Elevated Window Notice (Admin Snap OCR)
│   │   └── SettingsView.tsx           # Konfigurasi hotkey, Edge Dock, Idle Edge Peek, & opsional AI BYOK
│   └── styles/
│       └── app.css                    # Token monokrom murni (#252525 -> #141414), .hit-44::after, mask fades
│
└── src-tauri/                         # Backend Rust (< 5 MB rilis .exe, native-tls schannel, LTO fat)
    ├── Cargo.toml
    └── src/
        ├── main.rs
        ├── ipc.rs                     # Handler 9 command IPC & CancellationToken registry
        ├── config.rs                  # Persistensi ringan %APPDATA%/Glossa/config.json
        ├── platform/
        │   ├── edge_dock.rs           # Native Win32 Direct2D Edge Dock (44x44, spring snap, left/right morph)
        │   ├── z_order_keeper.rs      # EVENT_SYSTEM_FOREGROUND watcher menjaga HWND_TOPMOST tetap paling atas
        │   ├── selection_hook.rs      # EVENT_OBJECT_TEXTSELECTIONCHANGED + IDC_IBEAM + filter simbol kode
        │   ├── mini_capsule.rs        # Native Win32 Smoked Glass Capsule [G Translate Alt+Q | Save Word]
        │   ├── extractor.rs           # UIAutomation -> Ctrl+C No-History + deteksi UIPI Admin window
        │   ├── window_shell.rs        # DWM Acrylic, penempatan relatif terhadap Edge Dock/kursor, TrySuspend
        │   └── ocr_win.rs             # Overlay seleksi area layar + Windows.Media.Ocr offline
        ├── translator/
        │   ├── sanitizer.rs           # Perbaikan patah baris PDF & trim whitespace
        │   ├── tech_shield.rs         # Masking <__GL_n__> istilah koding, backticks, camelCase, CLI flags
        │   ├── gtx_client.rs          # Engine gratis super cepat + ekstraksi IPA phonetic & part of speech
        │   └── llm_client.rs          # Opsional BYOK (OpenAI-compatible / Gemini / Local Ollama) untuk Tone
        └── wordbook/
            └── db.rs                  # SQLite rusqlite: upsert kata, pencarian cepat, bucketing Today/Yesterday/Earlier
```
---

## 6. Catatan Audit Alur & Edge-Case Guardrails (Pre-Execution Lock)

Audit teknis terhadap alur UI, Windows Win32 API, dan environment host mengunci 6 aturan wajib berikut sebelum implementasi dimulai:

1. **Toolchain Prerequisite Check & MockBridge Fallback (TKT-742-01)**:
   - Host saat ini memiliki 
ode v24.21.0 dan 
pm 11.19.0, sedangkan ustc/cargo belum terpasang di PATH. Wave 1 wajib memverifikasi/memasang Rust (winget install Rustlang.Rustup) sekaligus menyediakan MockBridge deterministik di src/lib/ipc.ts saat !("__TAURI_INTERNALS__" in window) agar worktree frontend tetap dapat menjalankan 
pm run test dan 
pm run build secara independen.
2. **Prioritas Penempatan Pop-up Deterministik (WindowCoordinator)**:
   - Prioritas berurutan: **Pinned** (pertahankan koordinat (x, y) pengguna, hanya perbarui teks) > **Edge Dock** (Alt+W atau klik tab G membuka pop-up 12px ke arah dalam dari sisi Dock di dalam batas cWork monitor DPI-aware) > **Selection Cursor** (10px di bawah area teks terpilih, tetap terjepit di dalam cWork).
3. **Anti Double-Toggle Race (Blur Auto-Hide vs Edge Dock)**:
   - Selain memakai WS_EX_NOACTIVATE pada Edge Dock, WindowCoordinator wajib menerapkan jeda pengaman last_blur_hide_ms selama 150ms agar klik cepat pada Edge Dock sesaat setelah window kehilangan fokus tidak menutup-lalu-membuka ulang secara kacau, serta melarang auto-hide saat pinned == true.
4. **Auto-Detect Bahasa vs Kunci Manual Swap Languages (Alt+S)**:
   - Deteksi arah otomatis (en-id vs id-en, minimal 2 kata dengan skor keyakinan tinggi) hanya berjalan ketika directionLockedByUser == false. Begitu pengguna menekan ⇄ atau Alt+S, arah dikunci untuk sesi jendela aktif tersebut.
5. **Sub-Selection Aware Save [Ctrl+S]**:
   - Di dalam TranslateView, jika pengguna menyorot 1-3 kata tertentu di dalam <textarea> kiri saat menekan Ctrl+S atau klik Save, Glossa menyimpan potongan kata tersebut ke Wordbook (bukan seluruh paragraf); jika tidak ada sub-seleksi, simpan teks sumber yang dipangkas bersih maksimal 240 karakter.
6. **Zero Global Low-Level Hooks (WH_MOUSE_LL / WH_KEYBOARD_LL Terlarang)**:
   - Dilarang keras memasang WH_MOUSE_LL atau WH_KEYBOARD_LL karena berisiko lag kursor dan false-positive anti-cheat/AV. Gunakan hanya SetWinEventHook (EVENT_OBJECT_TEXTSELECTIONCHANGED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_SCROLLINGSTART) serta RegisterHotKey.