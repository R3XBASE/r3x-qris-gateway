// Java 8, Android 8+: setup screen.
package com.r3x.qris;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.DialogInterface;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.net.Uri;
import android.os.Bundle;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.provider.Settings;
import android.text.InputType;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;

public class MainActivity extends Activity {
    private static final int INK = 0xFF0C1F19, MUTE = 0xFF5B7068, BRAND = 0xFF06362B, GO = 0xFF0A8A5F, SOFT = 0xFFE2F4EC, BG = 0xFFEEF3F1;
    private LinearLayout root;
    private EditText url, secret;
    private TextView state, detail, apps, log;
    private Button access, battery;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        getWindow().setStatusBarColor(BRAND);
        root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(dp(16), dp(16), dp(16), dp(24));

        LinearLayout hero = card(BRAND);
        text(hero, "R3X QRIS Listener", 14, 0xFFB7E4D2, false);
        state = text(hero, "", 28, Color.WHITE, true);
        detail = text(hero, "", 13, 0xFFB7E4D2, false);

        LinearLayout server = card(Color.WHITE);
        title(server, "Hubungkan server", R.drawable.ic_link);
        url = field(server, "URL gateway (https://...)", "url", InputType.TYPE_TEXT_VARIATION_URI);
        secret = field(server, "Kunci perangkat dari dashboard", "secret", InputType.TYPE_TEXT_VARIATION_PASSWORD);
        button(server, "Simpan dan tes koneksi", true, new View.OnClickListener() {
            public void onClick(View v) {
                Sender.prefs(MainActivity.this).edit()
                    .putString("url", url.getText().toString().trim().replaceAll("/+$", ""))
                    .putString("secret", secret.getText().toString().trim()).commit();
                state.setText("Menghubungi...");
                Sender.IO.execute(new Runnable() {
                    public void run() {
                        Sender.flush(getApplicationContext(), true);
                        runOnUiThread(new Runnable() { public void run() { refresh(); } });
                    }
                });
            }
        });

        LinearLayout merchant = card(Color.WHITE);
        title(merchant, "Aplikasi merchant", R.drawable.ic_store);
        apps = text(merchant, "", 13, MUTE, false);
        apps.setTextIsSelectable(true);
        button(merchant, "Pilih aplikasi", false, new View.OnClickListener() {
            public void onClick(View v) { pickApps(); }
        });

        LinearLayout permission = card(Color.WHITE);
        title(permission, "Izin", R.drawable.ic_bell);
        access = button(permission, "", false, new View.OnClickListener() {
            public void onClick(View v) { startActivity(new Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)); }
        });
        battery = button(permission, "", false, new View.OnClickListener() {
            public void onClick(View v) {
                startActivity(new Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:" + getPackageName())));
            }
        });

        LinearLayout history = card(Color.WHITE);
        title(history, "Aktivitas", R.drawable.ic_battery);
        log = text(history, "", 12, MUTE, false);

        ScrollView scroll = new ScrollView(this);
        scroll.setBackgroundColor(BG);
        scroll.addView(root);
        setContentView(scroll);
    }

    private final Runnable ticker = new Runnable() {
        public void run() {
            refresh();
            root.postDelayed(this, 3000);
        }
    };

    @Override
    protected void onResume() {
        super.onResume();
        ticker.run();
    }

    @Override
    protected void onPause() {
        root.removeCallbacks(ticker);
        super.onPause();
    }

    private int dp(int v) {
        return (int) (v * getResources().getDisplayMetrics().density);
    }

    private GradientDrawable round(int color, int radius) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(color);
        d.setCornerRadius(dp(radius));
        return d;
    }

    private LinearLayout card(int color) {
        LinearLayout c = new LinearLayout(this);
        c.setOrientation(LinearLayout.VERTICAL);
        c.setPadding(dp(18), dp(18), dp(18), dp(18));
        c.setBackground(round(color, 20));
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(-1, -2);
        p.bottomMargin = dp(12);
        root.addView(c, p);
        return c;
    }

    private TextView text(LinearLayout into, String value, int size, int color, boolean bold) {
        TextView t = new TextView(this);
        t.setText(value);
        t.setTextSize(size);
        t.setTextColor(color);
        if (bold) t.setTypeface(Typeface.DEFAULT_BOLD);
        into.addView(t);
        return t;
    }

    private void title(LinearLayout into, String value, int icon) {
        TextView t = text(into, value, 16, INK, true);
        t.setCompoundDrawablesWithIntrinsicBounds(icon, 0, 0, 0);
        t.setCompoundDrawablePadding(dp(10));
    }

    private EditText field(LinearLayout into, String hint, String key, int type) {
        EditText e = new EditText(this);
        e.setHint(hint);
        e.setTextSize(14);
        e.setTextColor(INK);
        e.setHintTextColor(MUTE);
        e.setInputType(InputType.TYPE_CLASS_TEXT | type);
        e.setText(Sender.prefs(this).getString(key, ""));
        into.addView(e);
        return e;
    }

    private Button button(LinearLayout into, String label, boolean primary, View.OnClickListener action) {
        Button b = new Button(this);
        b.setText(label);
        b.setAllCaps(false);
        b.setStateListAnimator(null);
        b.setTextColor(primary ? Color.WHITE : INK);
        b.setBackground(round(primary ? GO : SOFT, 14));
        b.setOnClickListener(action);
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(-1, dp(50));
        p.topMargin = dp(10);
        into.addView(b, p);
        return b;
    }

    private void refresh() {
        String enabled = Settings.Secure.getString(getContentResolver(), "enabled_notification_listeners");
        boolean allowed = enabled != null && enabled.contains(getPackageName() + "/");
        boolean unrestricted = getSystemService(android.os.PowerManager.class).isIgnoringBatteryOptimizations(getPackageName());
        Set<String> chosen = Sender.prefs(this).getStringSet("apps", new HashSet<String>());
        boolean online = Sender.prefs(this).getBoolean("online", false);
        state.setText(online && allowed && !chosen.isEmpty() ? "Siap menerima" : online ? "Perlu dilengkapi" : "Belum terhubung");
        detail.setText(Sender.prefs(this).getInt("sent", 0) + " notifikasi terkirim");
        access.setText(allowed ? "Akses notifikasi aktif" : "Izinkan akses notifikasi");
        battery.setText(unrestricted ? "Optimasi baterai sudah mati" : "Matikan optimasi baterai");
        StringBuilder list = new StringBuilder(chosen.isEmpty() ? "Belum ada yang dipilih." : "Salin package ke dashboard:");
        for (String p : chosen) list.append('\n').append(p);
        if (!list.toString().contentEquals(apps.getText())) apps.setText(list);
        log.setText(Sender.prefs(this).getString("log", "Belum ada aktivitas."));
    }

    private void pickApps() {
        PackageManager pm = getPackageManager();
        Map<String, String> found = new TreeMap<String, String>(String.CASE_INSENSITIVE_ORDER);
        for (ResolveInfo r : pm.queryIntentActivities(new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER), 0)) {
            found.put(r.loadLabel(pm) + " (" + r.activityInfo.packageName + ")", r.activityInfo.packageName);
        }
        final String[] labels = found.keySet().toArray(new String[0]);
        final String[] packages = found.values().toArray(new String[0]);
        final Set<String> chosen = new HashSet<String>(Sender.prefs(this).getStringSet("apps", new HashSet<String>()));
        boolean[] checked = new boolean[packages.length];
        for (int i = 0; i < packages.length; i++) checked[i] = chosen.contains(packages[i]);
        new AlertDialog.Builder(this)
            .setTitle("Aplikasi merchant")
            .setMultiChoiceItems(labels, checked, new DialogInterface.OnMultiChoiceClickListener() {
                public void onClick(DialogInterface d, int i, boolean on) {
                    if (on) chosen.add(packages[i]); else chosen.remove(packages[i]);
                }
            })
            .setPositiveButton("Simpan", new DialogInterface.OnClickListener() {
                public void onClick(DialogInterface d, int which) {
                    Sender.prefs(MainActivity.this).edit().putStringSet("apps", chosen).commit();
                    refresh();
                }
            })
            .show();
    }
}
