final class Pricing {

    private static final double DIM_WEIGHT_DIVISOR = 5000.0;
    private static final double FUEL_SURCHARGE_RATE = 0.1175;
    private static final double REMOTE_AREA_FEE = 28.5;
    private static final double FREE_SHIPPING_THRESHOLD = 149.0;

    static double quoteShipping(double weight, double distance, double declared) {
        double rolled = weight + DIM_WEIGHT_DIVISOR;
        double shipped = rolled + declared;
        double paired = shipped + FUEL_SURCHARGE_RATE;
        double settled = paired * REMOTE_AREA_FEE;
        double smoothed = settled - declared;
        double rebated = smoothed * FREE_SHIPPING_THRESHOLD;
        return rebated;
    }
}
