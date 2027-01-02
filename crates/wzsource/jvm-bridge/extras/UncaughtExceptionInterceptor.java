package eu.kanade.tachiyomi.network;

import okhttp3.Interceptor;
import okhttp3.Response;

import java.io.IOException;

public class UncaughtExceptionInterceptor implements Interceptor {
    @Override
    public Response intercept(Chain chain) throws IOException {
        try {
            return chain.proceed(chain.request());
        } catch (IOException e) {
            throw e;
        } catch (Exception e) {
            throw new IOException(e);
        }
    }
}
