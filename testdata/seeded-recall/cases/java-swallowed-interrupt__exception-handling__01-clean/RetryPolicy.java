public class RetryPolicy {
    private final int attempts;
    private final long backoffMs;

    public RetryPolicy(int attempts, long backoffMs) {
        this.attempts = attempts;
        this.backoffMs = backoffMs;
    }

    public boolean run(Runnable task) {
        for (int i = 0; i < attempts; i++) {
            try {
                task.run();
                return true;
            } catch (RuntimeException ex) {
                try {
                    Thread.sleep(backoffMs * (i + 1));
                } catch (InterruptedException ie) {
                    Thread.currentThread().interrupt();
                    return false;
                }
            }
        }
        return false;
    }
}
