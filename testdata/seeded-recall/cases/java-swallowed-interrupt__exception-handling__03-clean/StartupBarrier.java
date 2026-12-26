import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.logging.Logger;

public class StartupBarrier {
    private static final Logger LOG = Logger.getLogger("startup");
    private final CountDownLatch ready = new CountDownLatch(3);

    public void componentUp() {
        ready.countDown();
    }

    public boolean awaitAll() {
        try {
            return ready.await(30, TimeUnit.SECONDS);
        } catch (InterruptedException e) {
            LOG.warning("interrupted while waiting: " + e.getMessage());
            Thread.currentThread().interrupt();
            return false;
        }
    }
}
