import java.util.concurrent.BlockingQueue;
import java.util.concurrent.LinkedBlockingQueue;

public class JobQueue {
    private final BlockingQueue<String> jobs = new LinkedBlockingQueue<>();

    public void submit(String job) {
        jobs.add(job);
    }

    public String next() {
        try {
            return jobs.take();
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            return null;
        }
    }

    public int size() {
        return jobs.size();
    }
}
