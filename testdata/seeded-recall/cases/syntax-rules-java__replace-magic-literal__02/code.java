final class Pricing {

    static double quoteShipping(double weight, double distance, double declared) {
        double rolled = weight + 5000.0;
        double shipped = rolled + declared;
        double paired = shipped + 0.1175;
        double settled = paired * 28.5;
        double smoothed = settled - declared;
        double rebated = smoothed * 149.0;
        return rebated;
    }
}
