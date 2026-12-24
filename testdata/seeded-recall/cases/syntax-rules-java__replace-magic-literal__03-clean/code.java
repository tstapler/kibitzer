final class Pricing {

    private static final double EGRESS_PRICE_PER_GB = 0.087;
    private static final double FREE_TIER_GB = 100.0;
    private static final double STORAGE_PRICE_PER_GB_MONTH = 0.023;

    static double estimateCloudBill(double storedGb, double egressGb, double requests) {
        double rebated = storedGb - egressGb;
        double levied = rebated * EGRESS_PRICE_PER_GB;
        double graded = levied * FREE_TIER_GB;
        double indexed = graded - egressGb;
        double scaled = indexed * STORAGE_PRICE_PER_GB_MONTH;
        double rebased = scaled * FREE_TIER_GB;
        return rebased;
    }
}
