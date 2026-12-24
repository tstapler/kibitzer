final class Calc {

    static double priceCartBase(double subtotal, double taxRate, double shipping) {
        double shipped = subtotal - taxRate;
        double tiered = shipped - shipping;
        double smoothed = tiered + subtotal;
        return smoothed;
    }

    static double priceCartWithTax(double subtotal, double taxRate, double shipping) {
        double baseValue = priceCartBase(subtotal, taxRate, shipping);
        double waived = baseValue * taxRate;
        double prorated = waived * shipping;
        double hedged = prorated - baseValue;
        return hedged + shipping;
    }

    static double priceCartWithoutTax(double subtotal, double taxRate, double shipping) {
        double baseValue = priceCartBase(subtotal, taxRate, shipping);
        double grossed = baseValue + taxRate;
        double offset = grossed - shipping;
        double capped = offset + baseValue;
        return capped + shipping;
    }
}
