import kotlin.coroutines.Continuation;
import kotlin.coroutines.CoroutineContext;
import kotlin.coroutines.EmptyCoroutineContext;
import kotlin.coroutines.intrinsics.IntrinsicsKt;
import kotlin.Result;

import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;

/**
 * Bridges WZREAD (Rust/JNI) to a Tachiyomi extension running on a real JVM.
 * Runs Kotlin suspend functions by blocking on a custom Continuation.
 */
public class Bridge {

    /** Continuation that completes a latch when the coroutine resumes. */
    public static class BlockingContinuation implements Continuation<Object> {
        private final CountDownLatch latch = new CountDownLatch(1);
        private final AtomicReference<Object> value = new AtomicReference<>();
        private final AtomicReference<Throwable> error = new AtomicReference<>();

        @Override
        public CoroutineContext getContext() {
            return EmptyCoroutineContext.INSTANCE;
        }

        @Override
        public void resumeWith(Object outcome) {
            try {
                kotlin.ResultKt.throwOnFailure(outcome);
                value.set(outcome);
            } catch (Throwable t) {
                error.set(t);
            }
            latch.countDown();
        }

        Object await() throws Exception {
            if (!latch.await(120, TimeUnit.SECONDS)) {
                throw new IllegalStateException("coroutine timed out");
            }
            if (error.get() != null) {
                throw new IllegalStateException("coroutine failed", error.get());
            }
            return value.get();
        }
    }

    /** Invoke a suspend method (last parameter Continuation) and block for its result. */
    public static Object callSuspend(Object receiver, String name, Class<?>[] paramTypes, Object[] args)
            throws Exception {
        Class<?>[] full = new Class<?>[paramTypes.length + 1];
        System.arraycopy(paramTypes, 0, full, 0, paramTypes.length);
        full[paramTypes.length] = Continuation.class;
        Method method = findMethod(receiver.getClass(), name, full);
        if (method == null) {
            throw new NoSuchMethodException(receiver.getClass().getName() + "." + name);
        }
        Object[] fullArgs = new Object[args.length + 1];
        System.arraycopy(args, 0, fullArgs, 0, args.length);
        BlockingContinuation continuation = new BlockingContinuation();
        fullArgs[args.length] = continuation;
        Object ret = method.invoke(receiver, fullArgs);
        if (ret == IntrinsicsKt.getCOROUTINE_SUSPENDED()) {
            return continuation.await();
        }
        return ret;
    }

    private static Method findMethod(Class<?> cls, String name, Class<?>[] params) {
        Class<?> current = cls;
        while (current != null) {
            try {
                Method m = current.getDeclaredMethod(name, params);
                m.setAccessible(true);
                return m;
            } catch (NoSuchMethodException ignored) {
                current = current.getSuperclass();
            }
        }
        return null;
    }

    /** Invoke a no-arg or named getter reflectively, bypassing access checks. */
    private static Object invokeGetter(Object target, String name) throws Exception {
        Method m = findMethod(target.getClass(), name, new Class<?>[0]);
        if (m == null) {
            throw new NoSuchMethodException(target.getClass().getName() + "." + name);
        }
        return m.invoke(target);
    }

    /** Load an extension's entry class (from its manifest) and instantiate it. */
    public static Object loadExtension(String className) throws Exception {
        ensureInjektApplication();
        Class<?> cls = Class.forName(className);
        return cls.getDeclaredConstructor().newInstance();
    }

    /** Load an extension through a dedicated class loader (per extension JAR). */
    public static Object loadExtension(ClassLoader loader, String className) throws Exception {
        ensureInjektApplication();
        Class<?> cls = Class.forName(className, true, loader);
        return cls.getDeclaredConstructor().newInstance();
    }

    /** Create a URLClassLoader for one extension JAR, parented to the app loader. */
    public static ClassLoader createExtensionLoader(String jarPath) throws Exception {
        java.net.URL url = new java.io.File(jarPath).toURI().toURL();
        return new java.net.URLClassLoader(new java.net.URL[]{url}, Bridge.class.getClassLoader());
    }

    /** Register an android.app.Application instance in Injekt, as Mihon does on device. */
    private static boolean injektReady = false;

    private static void ensureInjektApplication() throws Exception {
        if (injektReady) {
            return;
        }
        Class<?> appClass = Class.forName("android.app.Application");
        Object app;
        try {
            app = appClass.getDeclaredConstructor().newInstance();
        } catch (Throwable stubConstructor) {
            // Fallback: allocate without running the constructor.
            java.lang.reflect.Field f = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
            f.setAccessible(true);
            sun.misc.Unsafe unsafe = (sun.misc.Unsafe) f.get(null);
            app = unsafe.allocateInstance(appClass);
        }
        uy.kohesive.injekt.api.InjektScope scope = uy.kohesive.injekt.InjektKt.getInjekt();
        uy.kohesive.injekt.api.TypeReference<Object> ref =
                new uy.kohesive.injekt.api.TypeReference<Object>() {
                    @Override
                    public java.lang.reflect.Type getType() {
                        return appClass;
                    }
                };
        scope.addSingleton(ref, app);

        // Register a customized kotlinx.serialization Json instance (ignoreUnknownKeys),
        // matching how Mihon configures it.
        try {
            Class<?> jsonClass = Class.forName("kotlinx.serialization.json.Json");
            Object base = jsonClass.getField("Default").get(null);
            kotlin.jvm.functions.Function1<kotlinx.serialization.json.JsonBuilder, kotlin.Unit> action =
                    builder -> {
                        builder.setIgnoreUnknownKeys(true);
                        return kotlin.Unit.INSTANCE;
                    };
            Object json = kotlinx.serialization.json.JsonKt.Json(
                    (kotlinx.serialization.json.Json) base, action);
            uy.kohesive.injekt.api.TypeReference<Object> jsonRef =
                    new uy.kohesive.injekt.api.TypeReference<Object>() {
                        @Override
                        public java.lang.reflect.Type getType() {
                            return jsonClass;
                        }
                    };
            scope.addSingleton(jsonRef, json);
        } catch (Throwable ignored) {
            // Json registration is best-effort.
        }
        injektReady = true;
    }

    // ---------- JSON helpers (shapes match wzsource app.rs converters) ----------

    /** JSON-escaped string for JNI transport. */
    private static String jsonEscape(Object value) {
        if (value == null) {
            return "null";
        }
        String s = value.toString();
        StringBuilder sb = new StringBuilder("\"");
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
                case '"': sb.append("\\\""); break;
                case '\\': sb.append("\\\\"); break;
                case '\n': sb.append("\\n"); break;
                case '\r': sb.append("\\r"); break;
                case '\t': sb.append("\\t"); break;
                default:
                    if (c < 0x20) {
                        sb.append(String.format("\\u%04x", (int) c));
                    } else {
                        sb.append(c);
                    }
            }
        }
        return sb.append("\"").toString();
    }

    private static void appendJson(StringBuilder sb, Object v) {
        if (v == null) {
            sb.append("null");
        } else if (v instanceof Number || v instanceof Boolean) {
            sb.append(v.toString());
        } else if (v instanceof List) {
            sb.append(listToJson((List<?>) v));
        } else if (v instanceof Map) {
            sb.append(mapToJson((Map<String, Object>) v));
        } else {
            sb.append(jsonEscape(v));
        }
    }

    private static String mapToJson(Map<String, Object> map) {
        StringBuilder sb = new StringBuilder("{");
        boolean first = true;
        for (Map.Entry<String, Object> e : map.entrySet()) {
            if (!first) {
                sb.append(",");
            }
            first = false;
            sb.append(jsonEscape(e.getKey())).append(":");
            appendJson(sb, e.getValue());
        }
        return sb.append("}").toString();
    }

    private static String listToJson(List<?> list) {
        StringBuilder sb = new StringBuilder("[");
        boolean first = true;
        for (Object v : list) {
            if (!first) {
                sb.append(",");
            }
            first = false;
            appendJson(sb, v);
        }
        return sb.append("]").toString();
    }

    /** Invoke a suspend lambda (Function1<Continuation, Object>) and block. */
    private static Object runSupplier(Object supplier) throws Exception {
        try {
            return callSuspend(supplier, "invoke", new Class<?>[0], new Object[0]);
        } catch (NoSuchMethodException notFound) {
            // Obfuscated suspend lambdas may expose invoke(Object) instead of
            // invoke(Continuation); the Object overload still accepts the
            // continuation at runtime and delegates to invokeSuspend.
            Method m = findMethod(supplier.getClass(), "invoke", new Class<?>[] { Object.class });
            if (m == null) {
                throw notFound;
            }
            m.setAccessible(true);
            BlockingContinuation continuation = new BlockingContinuation();
            Object ret = m.invoke(supplier, continuation);
            if (ret == IntrinsicsKt.getCOROUTINE_SUSPENDED()) {
                return continuation.await();
            }
            return ret;
        }
    }

    /**
     * Call a no-arg getter on an SMangaUpdate. The class may expose both a
     * suspend-lambda property getter and a legacy direct getter under the same
     * name, so resolve by iterating declared methods and running the result
     * when it is a suspend lambda.
     */
    private static Object callUpdateGetter(Object update, String name) throws Exception {
        for (Method m : update.getClass().getDeclaredMethods()) {
            if (m.getName().equals(name) && m.getParameterCount() == 0) {
                m.setAccessible(true);
                Object result = m.invoke(update);
                if (result instanceof kotlin.jvm.functions.Function1) {
                    return runSupplier(result);
                }
                return result;
            }
        }
        throw new NoSuchMethodException(update.getClass().getName() + "." + name);
    }

    /** Build an SManga with the given url via the create() factory. */
    private static Object newManga(String url) throws Exception {
        Class<?> smangaClass = Class.forName("eu.kanade.tachiyomi.source.model.SManga");
        Object companion = smangaClass.getField("Companion").get(null);
        Object manga = companion.getClass().getMethod("create").invoke(companion);
        Method setUrl = findMethod(manga.getClass(), "setUrl", new Class<?>[]{String.class});
        setUrl.invoke(manga, url);
        return manga;
    }

    /** Chapters cached per extension instance, keyed by chapter url.
     * The extension embeds routing data (mangaSlug) in each chapter's memo,
     * so page list calls need the original chapter objects. */
    private static final java.util.concurrent.ConcurrentHashMap<Object,
            java.util.concurrent.ConcurrentHashMap<String, Object>> CHAPTER_CACHE =
            new java.util.concurrent.ConcurrentHashMap<>();

    /** Build an SChapter with the given url via the create() factory. */
    private static Object newChapter(Object extension, String url) throws Exception {
        Object cached = CHAPTER_CACHE
                .computeIfAbsent(extension, k -> new java.util.concurrent.ConcurrentHashMap<>())
                .get(url);
        if (cached != null) {
            return cached;
        }
        Class<?> schClass = Class.forName("eu.kanade.tachiyomi.source.model.SChapter");
        Object companion = schClass.getField("Companion").get(null);
        Object chapter = companion.getClass().getMethod("create").invoke(companion);
        Method setUrl = findMethod(chapter.getClass(), "setUrl", new Class<?>[]{String.class});
        setUrl.invoke(chapter, url);
        return chapter;
    }

    /** MangasPage -> {"mangas":[...],"hasNextPage":bool} (normalized by app::page_result). */
    @SuppressWarnings("unchecked")
    private static String mangaPageToJson(Object page) throws Exception {
        Object mangas = invokeGetter(page, "getMangas");
        boolean hasNext = (Boolean) invokeGetter(page, "getHasNextPage");
        List<Map<String, Object>> items = new ArrayList<>();
        for (Object manga : (List<Object>) mangas) {
            Map<String, Object> item = new HashMap<>();
            item.put("url", invokeGetter(manga, "getUrl"));
            item.put("title", invokeGetter(manga, "getTitle"));
            item.put("thumbnail_url", invokeGetter(manga, "getThumbnail_url"));
            item.put("author", invokeGetter(manga, "getAuthor"));
            item.put("artist", invokeGetter(manga, "getArtist"));
            item.put("description", invokeGetter(manga, "getDescription"));
            items.add(item);
        }
        return "{\"mangas\":" + listToJson(items) + ",\"hasNextPage\":" + hasNext + "}";
    }

    /** Popular manga page as JSON. */
    public static String popularJson(Object extension, int page) throws Exception {
        Object result = callSuspend(extension, "getPopularManga",
                new Class<?>[]{int.class}, new Object[]{page});
        return mangaPageToJson(result);
    }

    /** Latest updates page as JSON. */
    public static String latestJson(Object extension, int page) throws Exception {
        Object result = callSuspend(extension, "getLatestUpdates",
                new Class<?>[]{int.class}, new Object[]{page});
        return mangaPageToJson(result);
    }

    /** Search page as JSON. */
    public static String searchJson(Object extension, int page, String query) throws Exception {
        Class<?> filterListClass = Class.forName("eu.kanade.tachiyomi.source.model.FilterList");
        Object filters = filterListClass
                .getDeclaredConstructor(java.util.List.class)
                .newInstance(new ArrayList<>());
        Object result = callSuspend(extension, "getSearchManga",
                new Class<?>[]{int.class, String.class, filterListClass},
                new Object[]{page, query, filters});
        return mangaPageToJson(result);
    }

    /**
     * Manga details + chapters as a BookInfo-shaped JSON object, via the 1.6
     * getMangaUpdate API (fetchDetails + fetchChapters).
     */
    @SuppressWarnings("unchecked")
    public static String mangaInfoJson(Object extension, String mangaUrl) throws Exception {
        Object manga = newManga(mangaUrl);
        Class<?> smangaClass = Class.forName("eu.kanade.tachiyomi.source.model.SManga");
        Object update = callSuspend(extension, "getMangaUpdate",
                new Class<?>[]{smangaClass, java.util.List.class, boolean.class, boolean.class},
                new Object[]{manga, new ArrayList<>(), true, true});
        Object details = callUpdateGetter(update, "getManga");
        Object chapters = callUpdateGetter(update, "getChapters");

        Map<String, Object> book = new HashMap<>();
        book.put("id", invokeGetter(details, "getUrl"));
        book.put("title", invokeGetter(details, "getTitle"));
        book.put("description", invokeGetter(details, "getDescription"));
        book.put("cover", invokeGetter(details, "getThumbnail_url"));
        book.put("author", invokeGetter(details, "getAuthor"));
        book.put("artist", invokeGetter(details, "getArtist"));
        Object status = invokeGetter(details, "getStatus");
        book.put("status", status == null ? null : status.toString());
        book.put("genres", invokeGetter(details, "getGenres"));

        List<Map<String, Object>> chs = new ArrayList<>();
        for (Object chapter : (List<Object>) chapters) {
            String url = (String) invokeGetter(chapter, "getUrl");
            CHAPTER_CACHE
                    .computeIfAbsent(extension, k -> new java.util.concurrent.ConcurrentHashMap<>())
                    .put(url, chapter);
            Map<String, Object> c = new HashMap<>();
            c.put("id", url);
            c.put("url", url);
            c.put("slug", url);
            c.put("title", invokeGetter(chapter, "getName"));
            c.put("number", invokeGetter(chapter, "getChapter_number"));
            Object date = invokeGetter(chapter, "getDate_upload");
            c.put("date", date == null ? null : date.toString());
            chs.add(c);
        }
        book.put("chapters", chs);
        return mapToJson(book);
    }

    /** Chapter pages as {images:[...],total,has_more} JSON. */
    @SuppressWarnings("unchecked")
    public static String pagesJson(Object extension, String chapterUrl) throws Exception {
        Object chapter = newChapter(extension, chapterUrl);
        Class<?> schClass = Class.forName("eu.kanade.tachiyomi.source.model.SChapter");
        Object pages = callSuspend(extension, "getPageList",
                new Class<?>[]{schClass}, new Object[]{chapter});
        List<String> images = new ArrayList<>();
        for (Object page : (List<Object>) pages) {
            Object imageUrl = invokeGetter(page, "getImageUrl");
            if (imageUrl == null) {
                imageUrl = invokeGetter(page, "getUrl");
            }
            images.add((String) imageUrl);
        }
        Map<String, Object> result = new HashMap<>();
        result.put("images", images);
        result.put("total", images.size());
        result.put("has_more", false);
        return mapToJson(result);
    }

    public static void main(String[] args) throws Exception {
        String className = args[0];
        Object extension = loadExtension(className);
        System.out.println("Loaded extension: " + extension.getClass().getName());
        System.out.println("POPULAR: " + popularJson(extension, 1));
        System.out.println("LATEST items: " + latestJson(extension, 1).length());
        System.out.println("SEARCH: " + searchJson(extension, 1, "overgeared"));
        System.out.println("MANGA: " + mangaInfoJson(extension, "/series/overgeared"));
        System.out.println("PAGES: " + pagesJson(extension, "/series/overgeared/chapter/353"));
    }
}
