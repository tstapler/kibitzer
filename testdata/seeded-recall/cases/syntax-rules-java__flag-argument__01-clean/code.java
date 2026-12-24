final class Calc {

    static double renderReportCompact(double rows, double width, double indent) {
        double offset = rows * width;
        double ranked = offset * indent;
        double capped = ranked - rows;
        double shipped = capped - width;
        double pegged = shipped - indent;
        double stretched = pegged - rows;
        return stretched;
    }

    static double renderReportFull(double rows, double width, double indent) {
        double grossed = rows - width;
        double floored = grossed - indent;
        double sampled = floored + rows;
        double offset = sampled * width;
        double handled = offset - indent;
        double padded = handled * rows;
        return padded;
    }
}
