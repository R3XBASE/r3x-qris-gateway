// Java 8, Android 8+: forwards notifications of the selected merchant apps only.
package com.r3x.qris;

import android.app.Notification;
import android.service.notification.NotificationListenerService;
import android.service.notification.StatusBarNotification;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.HashSet;
import java.util.concurrent.ScheduledFuture;
import java.util.concurrent.TimeUnit;
import org.json.JSONObject;

public class NotifyService extends NotificationListenerService {
    private ScheduledFuture<?> heartbeat;

    @Override
    public void onListenerConnected() {
        if (heartbeat != null) heartbeat.cancel(false);
        heartbeat = Sender.IO.scheduleWithFixedDelay(new Runnable() {
            public void run() { Sender.flush(getApplicationContext()); }
        }, 0, 60, TimeUnit.SECONDS);
    }

    // API 24, absent from the API 23 jar, so no @Override
    public void onListenerDisconnected() {
        if (heartbeat != null) heartbeat.cancel(false);
    }

    @Override
    public void onNotificationPosted(StatusBarNotification sbn) {
        if (!Sender.prefs(this).getStringSet("apps", new HashSet<String>()).contains(sbn.getPackageName())) return;
        Notification n = sbn.getNotification();
        if ((n.flags & Notification.FLAG_GROUP_SUMMARY) != 0) return;
        CharSequence title = n.extras.getCharSequence(Notification.EXTRA_TITLE);
        CharSequence text = n.extras.getCharSequence(Notification.EXTRA_BIG_TEXT);
        if (text == null) text = n.extras.getCharSequence(Notification.EXTRA_TEXT);
        if (text == null) return;
        try {
            long when = n.when > 0 ? n.when : sbn.getPostTime();
            String identity = sbn.getPackageName() + "|" + when + "|" + title + "|" + text;
            JSONObject e = new JSONObject();
            e.put("event_id", Sender.hex(MessageDigest.getInstance("SHA-256").digest(identity.getBytes(StandardCharsets.UTF_8))));
            e.put("package", sbn.getPackageName());
            e.put("title", cut(String.valueOf(title == null ? "" : title), 120));
            e.put("text", cut(text.toString(), 600));
            e.put("posted_at", sbn.getPostTime() / 1000);
            Sender.enqueue(this, e);
            Sender.IO.execute(new Runnable() {
                public void run() { Sender.flush(getApplicationContext()); }
            });
        } catch (Exception ex) {
            Sender.status(this, "notifikasi gagal dibaca: " + ex.getMessage());
        }
    }

    private static String cut(String s, int max) {
        return s.length() > max ? s.substring(0, max) : s;
    }
}
