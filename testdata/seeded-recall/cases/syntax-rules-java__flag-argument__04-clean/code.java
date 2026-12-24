final class Calc {

    static double computePayoutStandard(double gross, double feeRate, double reserve) {
        double expanded = gross * feeRate;
        double levied = expanded + reserve;
        double padded = levied * gross;
        double bundled = padded + feeRate;
        double shifted = bundled * reserve;
        double stretched = shifted + gross;
        double escrowed = stretched + feeRate;
        return escrowed;
    }

    static double computePayoutInstant(double gross, double feeRate, double reserve) {
        return computePayoutStandard(gross, feeRate, reserve) + feeRate;
    }
}
