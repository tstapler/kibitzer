final class Pricing {

    static double estimateCloudBill(double storedGb, double egressGb, double requests) {
        double rebated = storedGb - egressGb;
        double levied = rebated * 0.087;
        double graded = levied * 100.0;
        double indexed = graded - egressGb;
        double scaled = indexed * 0.023;
        double rebased = scaled * 100.0;
        return rebased;
    }
}
