# TKT-742-55 — Rotate Updater Signing Pubkey in `tauri.conf.json`

## 📌 Feature Overview
Memperbarui `plugins.updater.pubkey` di `src-tauri/tauri.conf.json` dari public key lama hasil `--ci` tanpa passphrase (`37D114E99F10F557`) ke public key baru dari keypair ber-passphrase 32-byte (`9322E3A2A4A8306D`) di `%USERPROFILE%\.tauri\gliss.key.pub`. Private key dan passphrase baru (`TAURI_SIGNING_PRIVATE_KEY` & `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) sudah diunggah ke GitHub Actions, sehingga perubahan ini menyelaraskan verifikasi signature auto-updater di binary rilis berikutnya.

---

## 🔍 Changes Breakdown

| File | Aksi | Ringkasan Perubahan |
|------|------|---------------------|
| `src-tauri/tauri.conf.json` | Diubah | Mengganti nilai `plugins.updater.pubkey` (`1 insertion, 1 deletion`) ke public key minisign `9322E3A2A4A8306D`. |
| `tickets/TKT-742-55-rotate-updater-signing-pubkey/penjelasan.md` | Baru | Dokumentasi penyelesaian tiket (fitur, perubahan, alasan arsitektur, bukti verifikasi, dan pemeriksaan keamanan). |
| `REVIEW_TKT-742-55.md` | Baru | Mirror dokumentasi review untuk TKT-742-55. |

Diff stat pada file konfigurasi:
```text
 src-tauri/tauri.conf.json | 2 +-
 1 file changed, 1 insertion(+), 1 deletion(-)
```

---

## 💡 Architectural Rationale ("The Why")
1. **Proteksi Keypair Signing dengan Passphrase:** Keypair sebelumnya dibuat dengan `--ci` (tanpa passphrase). Rotasi ke keypair ber-passphrase 32-byte meningkatkan keamanan apabila file private key pernah terekspos.
2. **Pemisahan Public vs Private Key:** Hanya public key (`gliss.key.pub`) yang di-commit ke `src-tauri/tauri.conf.json` agar aplikasi desktop dapat memverifikasi signature update dari GitHub Releases. Private key (`gliss.key`) dan passphrase (`gliss.key.pass`) hanya berada di mesin lokal `%USERPROFILE%\.tauri\` dan GitHub Actions Secrets.
3. **Minimal Blast Radius:** Hanya satu baris (`plugins.updater.pubkey`) yang diubah di `src-tauri/tauri.conf.json` tanpa memodifikasi formatting, Rust/TS, workflow CI, atau lockfile.

---

## 🧪 Testing & Verification Evidence

### 1. Validasi JSON & Kecocokan `pubkey` (PowerShell `ConvertFrom-Json`)
```text
MatchesPubFile=True
MatchesExpected=True
Length=152
```
Dekode komentar public key minisign:
```text
OLD=untrusted comment: minisign public key: 37D114E99F10F557
NEW=untrusted comment: minisign public key: 9322E3A2A4A8306D
```

### 2. Build Check (`cargo check -p gliss --locked`)
`node_modules` tidak tersedia di worktree ini (`HasNodeModules=False`), sehingga verifikasi dilakukan dengan `cargo check -p gliss --locked` (exit code `0`):
```text
   Compiling gliss v0.1.2 (C:\Users\rivol\orca\workspaces\Translate\tkt-742-55-rotate-updater-signing-pubkey\src-tauri)
   Compiling tauri-macros v2.8.1
    Checking rusqlite v0.32.1
    Checking gliss-core v0.1.2 (C:\Users\rivol\orca\workspaces\Translate\tkt-742-55-rotate-updater-signing-pubkey\crates\gliss-core)
    Checking tauri-plugin-single-instance v2.5.5
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 4m 22s
```

### 3. Diff & Scope Audit
```text
 src-tauri/tauri.conf.json | 2 +-
 1 file changed, 1 insertion(+), 1 deletion(-)
diff --git a/src-tauri/tauri.conf.json b/src-tauri/tauri.conf.json
index 47c3abb..e473f99 100644
--- a/src-tauri/tauri.conf.json
+++ b/src-tauri/tauri.conf.json
@@ -63,7 +63,7 @@
   },
   "plugins": {
     "updater": {
-      "pubkey": "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDM3RDExNEU5OUYxMEY1NTcKUldSWDlSQ2Y2UlRSTjQ3TUVGaG9MdTg2UVZWQ2xPRVVqMkNRNkdaenNnRWNxa3hDd1labHdvUGMK",
+      "pubkey": "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDkzMjJFM0EyQTRBODMwNkQKUldSdE1LaWtvdU1pazRUaUd4TWdxQVFSUU9peHlSZ3U4cUVkL0dFVExqNElyVmZjQmlsQ0MxQi8K",
       "endpoints": [
         "https://github.com/ifnuu01/Gliss-Translator/releases/latest/download/latest.json"
       ]
```
`git status --short` sebelum penambahan file dokumentasi:
```text
 M src-tauri/tauri.conf.json
```

---

## 🛡️ Security & Breaking Changes Check
- **Zero Private Material Touched:** Tidak ada file `.key` atau `.pass` yang dibaca, disalin, dicetak, atau di-stage ke git.
- **Zero Unrelated Changes:** Tidak ada perubahan pada file Rust, TypeScript, workflow CI, `Cargo.lock`, maupun `package-lock.json`.
- **Breaking Change bagi Instalasi Lama:** Build lama yang memuat pubkey `37D114E99F10F557` tidak akan bisa memverifikasi update otomatis dari rilis baru yang ditandatangani dengan key `9322E3A2A4A8306D`. Pengguna pada instalasi lama perlu menginstal rilis baru secara manual satu kali untuk berpindah ke pubkey hasil rotasi; setelah itu auto-updater berjalan normal kembali.
