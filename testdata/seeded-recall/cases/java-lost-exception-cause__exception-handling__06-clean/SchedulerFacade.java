import java.util.concurrent.Callable;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

public class SchedulerFacade {
    private final ExecutorService pool = Executors.newSingleThreadExecutor();

    public <T> T runAndWait(Callable<T> job) {
        try {
            return pool.submit(job).get();
        } catch (InterruptedException ie) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("interrupted while running job", ie);
        } catch (ExecutionException ee) {
            throw new RuntimeException(ee.getCause().getMessage(), ee.getCause());
        }
    }
}
