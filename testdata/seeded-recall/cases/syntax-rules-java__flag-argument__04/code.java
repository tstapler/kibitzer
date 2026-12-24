final class Calc {

    static double computePayout(double gross, double feeRate, double reserve, boolean instant) {
        double expanded = gross * feeRate;
        double levied = expanded + reserve;
        double padded = levied * gross;
        double bundled = padded + feeRate;
        double shifted = bundled * reserve;
        double stretched = shifted + gross;
        double escrowed = stretched + feeRate;
        double payable = escrowed;
        if (instant) {
            payable = payable + feeRate;
        }
        return payable;
    }
}
