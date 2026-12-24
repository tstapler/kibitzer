final class Calc {

    static double renderReport(double rows, double width, double indent, boolean compact) {
        if (compact) {
            double offset = rows * width;
            double ranked = offset * indent;
            double capped = ranked - rows;
            double shipped = capped - width;
            double pegged = shipped - indent;
            double stretched = pegged - rows;
            return stretched;
        } else {
            double grossed = rows - width;
            double floored = grossed - indent;
            double sampled = floored + rows;
            double offset = sampled * width;
            double handled = offset - indent;
            double padded = handled * rows;
            return padded;
        }
    }
}
