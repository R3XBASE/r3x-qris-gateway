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
    private LinearLayout root;
    private EditText url, secret;
    private TextView info;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        int pad = (int) (20 * getResources().getDisplayMetrics().density);
        root.setPadding(pad, pad * 2, pad, pad);
        url = field("https://r3x-qris.NAMA.workers.dev", "url", InputType.TYPE_TEXT_VARIATION_URI);
        secret = field("Kunci perangkat dari dashboard", "secret", InputType.TYPE_TEXT_VARIATION_PASSWORD);
        button("1. Simpan & tes koneksi", new View.OnClickListener() {
            public void onClick(View v) {
                Sender.prefs(MainActivity.this).edit()
                    .putString("url", url.getText().toString().trim().replaceAll("/+$", ""))
                    .putString("secret", secret.getText().toString().trim()).commit();
                Sender.IO.execute(new Runnable() {
                    public void run() {
                        Sender.flush(getApplicationContext(), true);
                        runOnUiThread(new Runnable() { public void run() { refresh(); } });
                    }
                });
            }
        });
        button("2. Pilih aplikasi merchant", new View.OnClickListener() {
            public void onClick(View v) { pickApps(); }
        });
        button("3. Izinkan akses notifikasi", new View.OnClickListener() {
            public void onClick(View v) { startActivity(new Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)); }
        });
        button("4. Matikan optimasi baterai", new View.OnClickListener() {
            public void onClick(View v) {
                startActivity(new Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:" + getPackageName())));
            }
        });
        info = new TextView(this);
        info.setTextIsSelectable(true);
        root.addView(info);
        ScrollView scroll = new ScrollView(this);
        scroll.addView(root);
        setContentView(scroll);
    }

    @Override
    protected void onResume() {
        super.onResume();
        refresh();
    }

    private EditText field(String hint, String key, int type) {
        EditText e = new EditText(this);
        e.setHint(hint);
        e.setInputType(InputType.TYPE_CLASS_TEXT | type);
        e.setText(Sender.prefs(this).getString(key, ""));
        root.addView(e);
        return e;
    }

    private void button(String label, View.OnClickListener action) {
        Button b = new Button(this);
        b.setText(label);
        b.setAllCaps(false);
        b.setOnClickListener(action);
        root.addView(b);
    }

    private void refresh() {
        String access = Settings.Secure.getString(getContentResolver(), "enabled_notification_listeners");
        boolean on = access != null && access.contains(getPackageName() + "/");
        StringBuilder apps = new StringBuilder();
        for (String p : Sender.prefs(this).getStringSet("apps", new HashSet<String>())) apps.append('\n').append(p);
        info.setText("\nAkses notifikasi: " + (on ? "AKTIF" : "BELUM") + "\n\nPackage dipantau (salin ke dashboard):" + apps
            + "\n\nStatus terakhir:\n" + Sender.prefs(this).getString("status", "-"));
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
