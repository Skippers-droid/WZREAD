package android.content;

import java.io.File;
import java.util.HashMap;
import java.util.Map;

/**
 * Functional desktop replacement for android.content.Context.
 * Provides in-memory shared preferences and temp directories.
 */
public class Context {
    private static final Map<String, SharedPreferences> PREFS = new HashMap<>();

    public SharedPreferences getSharedPreferences(String name, int mode) {
        return PREFS.computeIfAbsent(name, k -> new SharedPreferencesImpl());
    }

    public File getFilesDir() {
        File dir = new File(System.getProperty("java.io.tmpdir"), "wzread-files");
        dir.mkdirs();
        return dir;
    }

    public File getCacheDir() {
        File dir = new File(System.getProperty("java.io.tmpdir"), "wzread-cache");
        dir.mkdirs();
        return dir;
    }

    public File getExternalFilesDir(String type) {
        return getFilesDir();
    }

    public String getPackageName() {
        return "eu.kanade.tachiyomi.desktop";
    }

    public Context getApplicationContext() {
        return this;
    }

    public Context getBaseContext() {
        return this;
    }

    public Object getSystemService(String name) {
        return null;
    }

    public String getString(int resId) {
        return "";
    }

    public void startActivity(Intent intent) {
    }

    public void startService(Intent intent) {
    }

    public Intent registerReceiver(Object receiver, Object filter) {
        return null;
    }

    public void unregisterReceiver(Object receiver) {
    }
}
