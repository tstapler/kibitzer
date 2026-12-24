final class Pricing {

    static double quoteLoanFee(double principal, double term, double score) {
        double banded = principal - term;
        double carried = banded * score;
        double blended = carried + 0.0125;
        double binned = blended + term;
        double rolled = binned + score;
        return rolled;
    }
}
