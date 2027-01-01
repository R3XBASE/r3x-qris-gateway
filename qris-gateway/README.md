# R3X QRIS Gateway

QRIS statis merchant diubah jadi QRIS dinamis bernominal unik. Lunas terdeteksi dari notifikasi aplikasi merchant.

Alur: toko membuat invoice → pembeli scan di `pay_url` → HP meneruskan notifikasi → gateway menandai lunas → webhook ke toko.

Halaman ini juga tersedia di `/docs`.

## Mulai pakai (3 langkah)

1. Buka web gateway, isi email dan password, klik **Daftar**.
2. Unggah foto QRIS statis merchant.
3. [Download APK listener](/download/apk), lalu pasang di HP yang ada aplikasi merchantnya, masuk dengan email dan password yang sama, pilih aplikasi merchant, izinkan akses notifikasi, dan matikan optimasi baterai.

Build APK: isi variabel repo GitHub `QRIS_GATEWAY_URL` (atau env `GATEWAY_URL` untuk `build.sh`) dengan URL gateway agar aplikasi tidak menanyakan URL.

Selesai. Tanpa coding: isi nominal di **Buat link bayar**, kirim link ke pembeli.
Tes dulu dengan nominal kecil; notifikasi harus bertanda `COCOK`.

Belum ada reset password dan verifikasi email, jadi simpan password baik-baik.
Batas: 200 invoice per akun per 24 jam.

## Deploy (khusus pemilik gateway): Cloudflare dari GitHub

1. Push folder `qris-gateway/` dan `.github/workflows/build-apk.yml` ke repo GitHub.
2. Cloudflare > Storage & Databases > D1 > Create, nama `r3x-qris`. Salin Database ID ke `database_id` di `qris-gateway/wrangler.toml`, commit.
3. Cloudflare > My Profile > API Tokens: buat token dari template **Edit Cloudflare Workers**, tambahkan izin Account > D1 > Edit.
4. Workers & Pages > Create > Import a repository, pilih repo, lalu isi:

| Pengaturan | Nilai |
| --- | --- |
| Project name | `r3x-qris` |
| Root directory | `qris-gateway` |
| Build command | kosongkan |
| Deploy command | `npx wrangler@4.177.0 d1 migrations apply DB --remote -c wrangler.toml && npx wrangler@4.177.0 deploy -c wrangler.toml` |
| API token | token dari langkah 3 |

5. Setelah deploy pertama: Worker > Settings > Variables and Secrets > Add, tipe **Secret**, nama `AUTH_PEPPER`, isi teks acak minimal 32 karakter. Jangan pernah diganti, semua password jadi tidak berlaku.
6. APK: di GitHub buat secret `QRIS_KEYSTORE_B64` (isi `android/keystore-base64.txt`), jalankan **Build QRIS listener APK**.

Kuota Workers Free dipakai bersama semua akun: 100.000 request per hari. Tiap HP aktif memakai sekitar 300 per hari, halaman bayar dan dashboard menambah lagi.

Tabel database dibuat otomatis saat request API pertama. Kalau token custom sulit dibuat, pakai token otomatis Cloudflare dan Deploy command `npx wrangler@4.177.0 deploy -c wrangler.toml`.

## 5. API

Semua body berupa JSON. Error berbentuk `{"ok":false,"error":"..."}`.

### POST /api/v1/invoices

Header: `Authorization: Bearer <API key dari dashboard>`

| Field | Wajib | Aturan |
| --- | --- | --- |
| `order_ref` | ya | 1–80 karakter, unik per pesanan |
| `amount` | ya | 1–9999000 rupiah |
| `provider` | tidak | `dana`, `gopay`, `shopeepay`, `lainnya`; kosong = provider pertama menurut abjad |
| `callback_url` | tidak | https, maksimal 300 karakter |

    curl -X POST $URL/api/v1/invoices \
      -H "Authorization: Bearer $API_KEY" -H "Content-Type: application/json" \
      -d '{"order_ref":"INV-1","amount":15000,"provider":"dana","callback_url":"https://toko.example/api/paid"}'

Respons 200:

    {"ok":true,"id":"<32 hex>","order_ref":"INV-1","provider":"dana","amount":15000,"total":15123,
     "status":"open","expires_at":1798790400,"paid_at":null,"qris":"000201...","pay_url":"https://.../pay/<id>"}

`total` = `amount` + 1..100, dan itu yang harus dibayar. Maksimal 100 invoice belum lunas dengan nominal sama per akun; selebihnya 503 sampai ada yang lunas atau kedaluwarsa (sekitar 20 menit). Waktu dalam detik Unix. `order_ref` yang sama mengembalikan invoice lama, termasuk jika sudah kedaluwarsa, jadi pesanan baru butuh `order_ref` baru.

| Kode | Arti |
| --- | --- |
| 400 | input tidak valid |
| 401 | API_KEY salah |
| 409 | `order_ref` sudah dipakai dengan nominal lain |
| 422 | merchant belum diatur atau QRIS bermasalah |
| 429 | batas 200 invoice per 24 jam |
| 503 | kode unik penuh, coba lagi |

### GET /api/status/{id}

Tanpa auth; `id` invoice berfungsi sebagai kunci. Respons: `{"status":"open|paid|expired","expires_at":...,"now":...}`. 404 jika tidak ada.

### GET /pay/{id}

Halaman bayar berisi QR, nominal, dan hitung mundur.

### Webhook (gateway → toko)

Dikirim ke `callback_url` setelah lunas:

    {"event":"invoice.paid","id":"...","order_ref":"INV-1","amount":15000,"total":15123,"paid_at":1798790000}

Header: `X-R3X-Timestamp` dan `X-R3X-Signature = hex(HMAC_SHA256(webhook secret akunmu, timestamp + "." + body))`.
Balas 2xx. Kalau gagal, dikirim ulang dengan jeda berlipat (30 detik, 60, 120, ...) sampai total 8 percobaan. Proses harus idempoten per `order_ref`.

### API listener (dipakai APK)

Header: `X-R3X-Timestamp` (selisih maksimal 5 menit) dan `X-R3X-Signature = hex(HMAC_SHA256(kunci perangkat, timestamp + "." + body))`. Body maksimal 4096 byte.

- `POST /api/listener/notify` dengan `{"event_id","package","title","text","posted_at"}`. Respons `{"ok":true,"matched":true|false}`.
- `POST /api/listener/ping` dengan `{}`. Respons `{"ok":true}`.

Header `X-R3X-Device` berisi bagian kunci perangkat sebelum titik. Error: 400 body salah, 401 signature atau jam salah.

## 6. Pasang di web sendiri

Server kamu cukup melakukan dua hal. Contoh PHP:

```php
// buat tagihan lalu arahkan pembeli
$c = curl_init("https://GATEWAY/api/v1/invoices");
curl_setopt_array($c, [CURLOPT_RETURNTRANSFER => true, CURLOPT_POST => true,
  CURLOPT_HTTPHEADER => ["Authorization: Bearer API_KEY", "Content-Type: application/json"],
  CURLOPT_POSTFIELDS => json_encode(["order_ref" => $orderId, "amount" => $harga,
    "callback_url" => "https://webkamu.com/paid.php"])]);
$inv = json_decode(curl_exec($c), true);
header("Location: " . $inv["pay_url"]);
```

```php
// paid.php
$body = file_get_contents("php://input");
$ts = $_SERVER["HTTP_X_R3X_TIMESTAMP"] ?? "0";
$sig = hash_hmac("sha256", "$ts.$body", "WEBHOOK_SECRET");
if (abs(time() - (int)$ts) > 300 || !hash_equals($sig, $_SERVER["HTTP_X_R3X_SIGNATURE"] ?? "")) { http_response_code(401); exit; }
$e = json_decode($body, true);
// tandai pesanan $e["order_ref"] lunas (sekali saja), cek $e["amount"] sama dengan harga pesanan
echo "ok";
```

Web di Cloudflare Workers: pakai pola yang sama dengan `fetch`, verifikasi dengan `crypto.subtle`, dan tambahkan flag `global_fetch_strictly_public`.

## 7. Masalah umum

| Gejala | Cek |
| --- | --- |
| `HTTP 401` di HP | kunci perangkat benar? Jam HP otomatis? |
| Listener OFFLINE | akses notifikasi aktif, optimasi baterai mati, internet |
| `diabaikan` | sesuaikan `parse_amount` di `src/core.rs`, tambahkan teks asli ke test |
| `tidak cocok` | pembeli membayar nominal lain, atau invoice sudah lewat |
| Webhook belum terkirim | `callback_url` https dan membalas 2xx; flag `global_fetch_strictly_public` |

Notifikasi yang dikirim aplikasi setelah `expires_at` tidak dicocokkan; periksa mutasi merchant dan proses manual.

## 8. Tes lokal

    cargo test
    # .dev.vars: AUTH_PEPPER=local-pepper-0000000000
    wrangler dev -c wrangler.toml --test-scheduled
    node e2e.mjs
