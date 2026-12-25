import java.util.concurrent.ExecutionException;
import java.util.concurrent.Future;

public class PriceFetcher {
    private final java.util.function.Supplier<Future<Double>> source;

    public PriceFetcher(java.util.function.Supplier<Future<Double>> source) {
        this.source = source;
    }

    public double priceOrDefault(double fallback) {
        Future<Double> f = source.get();
        try {
            return f.get();
        } catch (InterruptedException | ExecutionException e) {
            if (e instanceof InterruptedException) {
                Thread.currentThread().interrupt();
            }
            System.out.println("price lookup failed: " + e);
            return fallback;
        }
    }
}
