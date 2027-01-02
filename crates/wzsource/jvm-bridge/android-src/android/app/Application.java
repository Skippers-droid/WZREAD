package android.app;

import android.content.ContextWrapper;

/** Functional desktop replacement for android.app.Application. */
public class Application extends ContextWrapper {
    public Application() {
        super();
    }

    public void onCreate() {
    }

    public void onTerminate() {
    }

    public void onLowMemory() {
    }

    public void onTrimMemory(int level) {
    }
}
