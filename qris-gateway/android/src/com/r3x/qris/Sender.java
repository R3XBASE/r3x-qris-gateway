// Java 8, Android 8+: persisted, signed, retrying delivery of payment notifications.
package com.r3x.qris;

import android.content.Context;
import android.content.SharedPreferences;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;
import org.json.JSONArray;
import org.json.JSONObject;

final class Sender {
    static final ScheduledExecutorService IO = Executors.newSingleThreadScheduledExecutor();

    static SharedPreferences prefs(Context c) {
        return c.getSharedPreferences("cfg", Context.MODE_PRIVATE);
    }

    static String hex(byte[] bytes) {
        StringBuilder out = new StringBuilder();
        for (byte b : bytes) out.append(String.format("%02x", b & 0xff));
        return out.toString();
    }

    /** Same PBKDF2 parameters as the web dashboard. Call on IO only. */
    static void login(Context c, String base, String email, String password) throws Exception {
        if (!base.startsWith("https://")) throw new IllegalStateException("URL gateway harus https");
        if (email.isEmpty() || password.length() < 8) throw new IllegalStateException("Isi email dan password (minimal 8 karakter)");
        javax.crypto.spec.PBEKeySpec spec = new javax.crypto.spec.PBEKeySpec(password.toCharArray(), ("r3xqris:" + email).getBytes(StandardCharsets.UTF_8), 600000, 256);
        String key = hex(javax.crypto.SecretKeyFactory.getInstance("PBKDF2WithHmacSHA256").generateSecret(spec).getEncoded());
        HttpURLConnection h = (HttpURLConnection) new URL(base + "/api/listener/login").openConnection();
        try {
            h.setConnectTimeout(15000);
            h.setReadTimeout(15000);
            h.setInstanceFollowRedirects(false);
            h.setRequestMethod("POST");
            h.setDoOutput(true);
            h.setRequestProperty("Content-Type", "application/json");
            h.setRequestProperty("X-R3X", "1");
            try (OutputStream o = h.getOutputStream()) {
                o.write(new JSONObject().put("email", email).put("key", key).toString().getBytes(StandardCharsets.UTF_8));
            }
            int code = h.getResponseCode();
            java.io.InputStream in = code < 400 ? h.getInputStream() : h.getErrorStream();
            String body = in == null ? "" : new java.util.Scanner(in, "UTF-8").useDelimiter("\\A").next();
            if (code != 200) throw new IllegalStateException(new JSONObject(body).optString("error", "HTTP " + code));
            prefs(c).edit().putString("url", base).putString("email", email)
                .putString("secret", new JSONObject(body).getString("device")).remove("queue").putLong("ping", 0).commit();
        } finally {
            h.disconnect();
        }
    }

    static int post(Context c, String path, String body) throws Exception {
        String base = prefs(c).getString("url", "");
        String secret = prefs(c).getString("secret", "");
        if (!base.startsWith("https://") || secret.isEmpty()) throw new IllegalStateException("URL/secret belum diisi");
        String ts = String.valueOf(System.currentTimeMillis() / 1000);
        Mac mac = Mac.getInstance("HmacSHA256");
        mac.init(new SecretKeySpec(secret.getBytes(StandardCharsets.UTF_8), "HmacSHA256"));
        String signature = hex(mac.doFinal((ts + "." + body).getBytes(StandardCharsets.UTF_8)));
        HttpURLConnection h = (HttpURLConnection) new URL(base + path).openConnection();
        try {
            h.setConnectTimeout(15000);
            h.setReadTimeout(15000);
            h.setInstanceFollowRedirects(false);
            h.setRequestMethod("POST");
            h.setDoOutput(true);
            h.setRequestProperty("Content-Type", "application/json");
            h.setRequestProperty("X-R3X-Device", secret.split("\\.")[0]);
            h.setRequestProperty("X-R3X-Timestamp", ts);
            h.setRequestProperty("X-R3X-Signature", signature);
            try (OutputStream o = h.getOutputStream()) {
                o.write(body.getBytes(StandardCharsets.UTF_8));
            }
            return h.getResponseCode();
        } finally {
            h.disconnect();
        }
    }

    static synchronized void enqueue(Context c, JSONObject event) {
        try {
            JSONArray q = new JSONArray(prefs(c).getString("queue", "[]"));
            for (int i = 0; i < q.length(); i++) {
                if (q.getJSONObject(i).getString("event_id").equals(event.getString("event_id"))) return;
            }
            q.put(event);
            while (q.length() > 200) q.remove(0);
            prefs(c).edit().putString("queue", q.toString()).commit();
        } catch (Exception e) {
            status(c, "antrian rusak: " + e.getMessage());
        }
    }

    private static synchronized JSONObject head(Context c) throws Exception {
        return new JSONArray(prefs(c).getString("queue", "[]")).optJSONObject(0);
    }

    private static synchronized void pop(Context c) throws Exception {
        JSONArray q = new JSONArray(prefs(c).getString("queue", "[]"));
        q.remove(0);
        prefs(c).edit().putString("queue", q.toString()).commit();
    }

    /** Newest first, last 30 lines. */
    static synchronized void status(Context c, String message) {
        String time = new java.text.SimpleDateFormat("dd/MM HH:mm:ss", java.util.Locale.US).format(new java.util.Date());
        String[] old = prefs(c).getString("log", "").split("\n");
        StringBuilder log = new StringBuilder(time + "  " + message);
        for (int i = 0; i < old.length && i < 29; i++) if (!old[i].isEmpty()) log.append('\n').append(old[i]);
        prefs(c).edit().putString("log", log.toString()).apply();
    }

    /** Call on IO only. Keeps an event until the server has accepted or rejected it as malformed. */
    static void flush(Context c) {
        flush(c, false);
    }

    static void flush(Context c, boolean forcePing) {
        try {
            for (JSONObject e = head(c); e != null; e = head(c)) {
                int code = post(c, "/api/listener/notify", e.toString());
                status(c, "kirim notifikasi: HTTP " + code);
                if (code != 200 && code != 400) return;
                pop(c);
                if (code == 200) prefs(c).edit().putInt("sent", prefs(c).getInt("sent", 0) + 1).apply();
            }
            long now = System.currentTimeMillis();
            if (!forcePing && now - prefs(c).getLong("ping", 0) < 290000) return;
            int code = post(c, "/api/listener/ping", "{}");
            prefs(c).edit().putLong("ping", code == 200 ? now : 0).putBoolean("online", code == 200).apply();
            status(c, "ping: HTTP " + code);
        } catch (Exception e) {
            prefs(c).edit().putBoolean("online", false).apply();
            status(c, "gagal: " + e.getMessage());
        }
    }
}
