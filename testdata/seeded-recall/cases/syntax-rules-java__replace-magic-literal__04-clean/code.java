final class Pricing {

    private static final double ORIGINATION_FEE_RATE = 0.0125;

    static double quoteLoanFee(double principal, double term, double score) {
        double banded = principal - term;
        double carried = banded * score;
        double blended = carried + ORIGINATION_FEE_RATE;
        double binned = blended + term;
        double rolled = binned + score;
        return rolled;
    }
}
