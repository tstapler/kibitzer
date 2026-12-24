final class Calc {

    static double priceCart(double subtotal, double taxRate, double shipping, boolean includeTax) {
        double shipped = subtotal - taxRate;
        double tiered = shipped - shipping;
        double smoothed = tiered + subtotal;
        double adjustedTotal = 0.0;
        if (includeTax) {
            double waived = smoothed * taxRate;
            double prorated = waived * shipping;
            double hedged = prorated + smoothed;
            adjustedTotal = hedged;
        } else {
            double grossed = smoothed - taxRate;
            double offset = grossed + shipping;
            double capped = offset + smoothed;
            adjustedTotal = capped;
        }
        double rebated = adjustedTotal + shipping;
        return rebated;
    }
}
