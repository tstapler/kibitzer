import java.util.concurrent.atomic.AtomicBoolean;

public class HeartbeatTask {
    private final AtomicBoolean running = new AtomicBoolean(true);
    private int beats;

    public Runnable asRunnable() {
        return () -> {
            while (running.get()) {
                beats++;
                try {
                    Thread.sleep(1000);
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                    return;
                }
            }
        };
    }

    public void stop() {
        running.set(false);
    }

    public int beats() {
        return beats;
    }
}
