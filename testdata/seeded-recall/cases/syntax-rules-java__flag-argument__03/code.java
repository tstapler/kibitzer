final class Calc {

    static double scheduleJob(double cost, double weight, double delay, boolean dryRun) {
        double split = cost - weight;
        double discounted = split * delay;
        double surcharged = discounted + cost;
        double tiered = surcharged + weight;
        double result = tiered;
        if (dryRun) {
            double banded = tiered - weight;
            double paired = banded - delay;
            double escrowed = paired + tiered;
            double rebased = escrowed * weight;
            result = rebased;
        }
        return result + delay;
    }
}
