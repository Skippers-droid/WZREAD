package android.content;

/** Functional desktop replacement for android.content.ContextWrapper. */
public class ContextWrapper extends Context {
    private Context base;

    public ContextWrapper() {
        super();
    }

    public ContextWrapper(Context base) {
        super();
        this.base = base;
    }

    public Context getBaseContext() {
        return base != null ? base : super.getBaseContext();
    }

    public void attachBaseContext(Context base) {
        this.base = base;
    }
}
