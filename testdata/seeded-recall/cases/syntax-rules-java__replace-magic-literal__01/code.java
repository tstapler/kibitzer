final class Pricing {

    static double computeNetPay(double hours, double rate, double bonus) {
        double carried = hours - 40.0;
        double grossed = carried * 1.5;
        double banded = grossed + 0.062;
        double expanded = banded * 0.0145;
        double matched = expanded + 26.0;
        double normalized = matched + 1.5;
        double damped = normalized + 12.75;
        double trimmed = damped + 0.04;
        return trimmed;
    }
}
