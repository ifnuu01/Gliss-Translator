# Glossa Design System & Anti-Stiffness CSS Spec (`design-refs/DESIGN.md`)

> **Design Read:** `Reading this as: ultra-lightweight Windows floating translator, selection mini-pill, and daily vocabulary trainer (Glossa) for developers and remote workers, in a Raycast Smoked Glass HUD style, dial ENERGY 1 / RHYTHM 2 / MOTION 1.`

Dokumen ini mengunci aturan visual **Glossa** agar implementasi di Tauri v2 benar-benar halus, modern, dan presisi seperti referensi di folder ini (tidak tampak kaku seperti kotak web biasa).

---

## 1. Mengapa UI Web Sering Terlihat "Kaku" dibanding Raycast (dan Cara Mengatasinya)

Implementasi kode **wajib** mematuhi 5 aturan CSS berikut agar tidak terlihat kaku:

1. **Pisahkan Ukuran Visual Kapsul (`28px`) dari Area Sentuh (`44px`):**
   Jangan pernah memberi `height: 44px` beserta `border` tebal langsung pada kotak tombol di dalam pop-up karena akan membuat tombol terlihat gemuk dan kaku. Gunakan `<button>` transparan berukuran minimal `44x44px` sebagai area klik (*hit-box*), lalu letakkan kapsul visual tipis (`height: 28px`, `padding: 0 10px`) di dalamnya.
2. **Gunakan Specular Rim Tipis, Bukan Garis Abu-Abu Kapur:**
   Hindari `border: 1px solid #636870` pada panel non-interaktif. Gunakan kombinasi bingkai luar tipis `1px solid rgba(255, 255, 255, 0.11)` dan pantulan cahaya atas `box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.14)` seperti kaca *anodized* pada `01-raycast-translate-split-card.png`.
3. **Permukaan Bergradasi Cahaya Halus + Windows 11 Acrylic:**
   Cangkang luar tidak menggunakan hitam rata, melainkan gradasi diagonal tipis (`rgba(38, 40, 46, 0.88)` di kiri atas menuju `rgba(18, 19, 22, 0.96)` di kanan bawah) dipadukan dengan efek `Acrylic` native Windows 11.
4. **Floating Capsule Dock di Pojok Kanan Bawah:**
   Ikuti persis pojok kanan bawah `01-raycast-translate-split-card.png`: satukan aksi utama `Copy Translation [↵]` dan aksi pendamping `Simpan Kata [Ctrl+S]` di dalam satu kapsul mengambang (`border-radius: 9999px`) yang elegan, bukan tombol kotak terpisah.
5. **Teks Terjemahan Wajib Rata Kiri (`text-left`) & Proporsional:**
   Jangan pernah membuat teks bacaan atau kalimat terjemahan rata tengah (`text-center`). Seluruh kalimat sumber maupun hasil terjemahan wajib **rata kiri (`text-left`)** dengan `line-height: 1.62` agar multi-baris nyaman dibaca, sementara kapsul nama bahasa (`English` / `Indonesian`) tanpa garis batas (`background: #3B3B3B`) diletakkan di bagian bawah tiap kolom, serta panah kecil `->` berada tepat di tengah garis pembatas vertikal sesuai `01-raycast-translate-split-card.png`.
6. **Palet Netral Murni Tanpa Bias Biru (`R == G == B`):**
   Hasil sampling piksel langsung pada `01-raycast-translate-split-card.png` menunjukkan Raycast memakai abu-abu karbon netral murni (`#252525` di atas menuju `#141414` di bawah, tanpa campuran warna biru `slate` maupun lencana kuning mencolok di header).
7. **Tanpa Scrollbar Bawaan Windows (`scrollbar-width: none`) + Mask Fade Halus di Semua Panel Scroll:**
   Sesuai `06-raycast-windows-settings-dark.png`, seluruh kontainer daftar maupun teks panjang (baik daftar **Kosakata**, kolom sumber `<textarea>`, maupun kolom hasil terjemahan pada Split Card) dilarang menampilkan batang scrollbar abu-abu kaku beserta panah atas/bawah bawaan browser. Kedua kolom Split Card dibatasi tinggi maksimum seragam (`max-height: 196px`) di dalam `.rc-scroll-area` dengan `scrollbar-width: none` dan efek memudar halus di tepi atas/bawah berbasis CSS `mask` (`scroll(self block)`), sehingga saat paragraf panjang ditempel, baris bawah memudar lembut tepat di atas kapsul bahasa `[ English ]` / `[ Indonesian ]` sebagai penanda jelas bahwa teks masih bisa di-scroll.

---

## 2. Identitas Logo Resmi & Lima Komponen Inti Glossa (100% English UI Chrome)

> **Aturan Konsistensi Bahasa Antarmuka:** Seluruh teks menu, header, placeholder, tombol aksi, tooltip, filter, dan pesan status di dalam Glossa **wajib 100% menggunakan Bahasa Inggris yang ringkas dan konsisten** (`English to Indonesian`, `Quick Actions`, `Save to Wordbook`, `Search saved words...`, `[ All | Today ]`, `Copy Translation`, `Save`, `Edge Dock`). Bahasa Indonesia hanya muncul sebagai konten input pengguna atau hasil terjemahan/arti kata.

0. **Logo Resmi Glossa (`glossa-logo.svg` - Folded Monolith G):**
   - Menggunakan bentuk pita geometris bersudut tajam membentuk siluet huruf **G** monokrom di atas cangkang gelap `#2E2E2E` ke `#121212` agar tetap tajam sempurna baik pada ukuran `18px` di header pop-up, `20px` di Edge Dock, maupun `16px` di System Tray Windows.
1. **Windows 11 Always-on-Top Magnetic Edge Dock (`WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`):**
   - Tab melayang mungil (`44x44px` Smoked Glass) berisi ikon **Folded Monolith G** saja (tanpa teks) yang menempel rata di tepi layar laptop seperti *Game Booster / Slide-Over handle*.
   - **Dynamic Shape Morphing:** Saat menempel di **tepi kiri** layar berbentuk **`rounded-full right`** (`border-radius: 0 9999px 9999px 0`, sisi kiri rata); saat menempel di **tepi kanan** layar berbentuk **`rounded-full left`** (`border-radius: 9999px 0 0 9999px`, sisi kanan rata); dan saat sedang di-*drag* di tengah layar berubah mulus menjadi lingkaran penuh (`border-radius: 9999px`) sebelum meluncur magnetis (`cubic-bezier(0.22, 1, 0.36, 1)`) ke tepi terdekat begitu dilepas, serta bebas digeser naik-turun sepanjang `rcWork` monitor.
   - **Z-Order Paling Atas (`HWND_TOPMOST` + Foreground Z-Order Keeper):** Dipasang dengan `SetWindowPos(..., HWND_TOPMOST, ..., SWP_NOACTIVATE)` dan di-*refresh* otomatis melalui `EVENT_SYSTEM_FOREGROUND` agar selalu berada di atas aplikasi kerja harian yang di-*maximize* tanpa mencuri fokus ketikan atau muncul di `Alt+Tab`, ditambah opsi **Idle Edge Peek** (masuk halus `6px` saat tidak disentuh) agar tidak menutupi *scrollbar* editor.
2. **Global Selection Mini-Capsule (`08-selection-mini-pill-agy.png` diselaraskan ke Smoked Glass):**
   - Muncul halus (`scale 0.96 -> 1.0`, `180ms` spring) tepat `6px` di bawah teks yang diblok tanpa mencuri fokus jendela asal.
   - Menggunakan bahasa desain **Smoked Glass Capsule (`height: 34px`, `border-radius: 9999px`)** yang 100% seragam dengan kapsul bawah Glossa: berisi ikon logo **Glossa + `Translate [Alt+Q]`** di sisi kiri, garis pemisah tipis `1px`, dan ikon **Bookmark + `Save Word`** di sisi kanan.
3. **Pop-up Terjemahan Terpadu (`01-raycast-translate-split-card.png` - Baca & Ketik Balasan dalam Satu Layar):**
   - **Tidak ada pemisahan halaman antara Translate dan Quick Reply.** Panel kiri pada Split Card selalu berupa `<textarea>` bersih (`Select text anywhere or type here...`) yang bisa langsung diedit atau diketik kapan saja, sementara panel kanan menampilkan hasil terjemahan rata kiri (`text-left`).
   - Di tengah garis pembatas vertikal terdapat tombol bundar **`⇄` Swap Languages** untuk menukar arah **`English to Indonesian`** menjadi **`Indonesian to English`** secara instan.
   - Seluruh kontrol di sisi kanan header (`[ Casual | Formal ]`, kapsul `[ Tech-Safe (●) ]`, dan tombol bundar `Pin`) diseragamkan ke tinggi visual eksak **`28px`**, `border-radius: 9999px`, permukaan kaca gelap `--capsule-bg`, serta warna aktif abu-abu karbon `#3B3B3B` (`--lang-pill-bg`) sehingga tidak ada switch putih menyilaukan yang bertabrakan gaya.
   - Header tidak mengulang kata `"Glossa"` maupun nama proses aplikasi (`VS Code`) karena sudah diwakili oleh ikon **Folded Monolith G**.
   - Margin luar di sekeliling Split Card wajib simetris (`16px` atas, kiri, kanan, bawah), dan padding vertikal di dalam tiap kolom Split Card diselaraskan secara optik (`pt-[18px] pb-[20px]`).
   - Bilah bawah menjaga keseimbangan mewah ala Raycast: tombol bundar `32x32px` di kiri bawah (*Compact Mode*) dan kapsul `Copy Translation [↵] | Save [Ctrl][S]` di kanan bawah.
4. **Personal Wordbook (`Wordbook` Permanen):**
   - Menyimpan seluruh riwayat kosakata pengguna secara permanen lintas waktu di SQLite lokal (`wordbook.db`).
   - Header dilengkapi kolom pencarian instan (`Search saved words...`) dan kapsul filter geser `28px` **`[ All | Today ]`**.
   - Daftar kosakata dikelompokkan rapi berdasarkan seksi waktu (**`Today`**, **`Yesterday`**, **`Earlier`**) dengan arti yang langsung tampil bersih tanpa tombol buka-tutup tambahan.
5. **Jendela Settings (`06-raycast-windows-settings-dark.png`):**
   - Pengaturan pintasan global (`Alt+Q` buka/terjemahkan seleksi, `Alt+W` Wordbook, `Alt+Shift+Q` Snap OCR), posisi/visibilitas Edge Dock & Selection Pill, serta konfigurasi opsional AI BYOK / Ollama lokal.

---

## 3. Token Warna Terverifikasi WCAG AA

Seluruh pasangan teks dan permukaan telah diuji dengan `contrast-check.py`:

| Token CSS | Smoked Glass (Dark - Pure Neutral `R==G==B`) | Kontras Dark | Daylight Glass (Light) | Kontras Light |
| :--- | :--- | :--- | :--- | :--- |
| `--win-bg` | `#252525` -> `#141414` | Dasar | `#FFFFFF` -> `#F6F6F7` | Dasar |
| `--pane-bg` | `#262626` (frosted radial) | Dasar | `#FFFFFF` | Dasar |
| `--lang-pill-bg` | `#3B3B3B` | Dasar | `#EAEAEA` | Dasar |
| `--text-primary` | `#F5F5F5` | **13.88:1** (pane) / **16.44:1** (shell) | `#171717` | **16.47:1** |
| `--text-muted` | `#9E9E9E` | **5.80:1** (pane) | `#595959` | **7.00:1** |
| `--lang-pill-text` | `#E5E5E5` | **8.89:1** (pill) | `#262626` | **12.15:1** |
| `--interactive-rim` | `#666666` | **3.12:1** (>= 3:1) | `#767676` | **4.48:1** (>= 3:1) |

---

## 4. Alasan Satu Baris untuk Setiap Keputusan Visual (R-31)

- **Mengapa memakai gradasi monokrom tipis pada cangkang luar:** Meniru pantulan kaca gelap pada referensi Raycast (`01`) agar jendela mengambang terlihat berdimensi di atas kode editor tanpa warna mencolok.
- **Mengapa memakai blur maksimal pada 1 cangkang utama:** Memisahkan pop-up dari teks aplikasi di belakangnya sesuai batas dosis R-10 (maksimal 1-2 elemen).
- **Mengapa ukuran kapsul visual 28px di dalam area klik 44px:** Menjaga proporsi mikro khas aplikasi desktop modern sekaligus memenuhi standar kemudahan klik/sentuh R-03.
- **Mengapa tangga radius 16px (cangkang), 10px (panel bacaan), 9999px (dock aksi bawah), dan 5px (tuts keycap):** Membedakan fungsi setiap komponen secara instan, mulai dari kontainer bacaan, kapsul aksi mengambang, hingga indikator tombol fisik papan ketik.
- **Mengapa memilih font `Segoe UI Variable Display/Text` dan `Cascadia Mono`:** Sudah terpasang di Windows 11 sehingga menambah 0 KB pada installer dan merender ketajaman piksel terbaik pada ukuran kecil.
- **Mengapa hanya memakai 3 ikon SVG relevan (Speaker, Bookmark/Simpan, Pin):** Masing-masing mewakili aksi audio, simpan ke kamus harian, dan kunci posisi jendela tanpa tambahan ikon hiasan.
