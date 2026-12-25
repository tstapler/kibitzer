import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeoutException;
import java.util.concurrent.Callable;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;

public class SessionStore {
    private final Map<String, String> sessions = new ConcurrentHashMap<>();
    private final ExecutorService pool = Executors.newFixedThreadPool(2);

    public String warm(String id, Callable<String> loader) {
        Future<String> f = pool.submit(loader);
        try {
            return f.get(2, TimeUnit.SECONDS);
        } catch (Exception e) {
            throw new RuntimeException("session warmup failed for " + id, e);
        }
    }

    public String fetch(String id, Callable<String> loader) throws TimeoutException {
        Future<String> f = pool.submit(loader);
        try {
            return f.get(2, TimeUnit.SECONDS);
        } catch (TimeoutException e) {
            throw new TimeoutException("session " + id + " load timed out: " + e);
        } catch (Exception e) {
            throw new RuntimeException("session fetch failed for " + id, e);
        }
    }
}
