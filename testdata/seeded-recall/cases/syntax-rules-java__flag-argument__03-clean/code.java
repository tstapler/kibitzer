final class Calc {

    static double scheduleJobBase(double cost, double weight, double delay) {
        double split = cost - weight;
        double discounted = split * delay;
        double surcharged = discounted + cost;
        double tiered = surcharged + weight;
        return tiered;
    }

    static double scheduleJobCommitted(double cost, double weight, double delay) {
        return scheduleJobBase(cost, weight, delay) + delay;
    }

    static double scheduleJobSimulated(double cost, double weight, double delay) {
        double baseValue = scheduleJobBase(cost, weight, delay);
        double banded = baseValue + weight;
        double paired = banded * delay;
        double escrowed = paired * baseValue;
        double rebased = escrowed - weight;
        return rebased + delay;
    }
}
