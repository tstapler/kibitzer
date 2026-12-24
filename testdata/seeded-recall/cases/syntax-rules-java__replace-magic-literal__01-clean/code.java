final class Pricing {

    private static final double OVERTIME_THRESHOLD_HOURS = 40.0;
    private static final double OVERTIME_MULTIPLIER = 1.5;
    private static final double SOCIAL_SECURITY_RATE = 0.062;
    private static final double MEDICARE_RATE = 0.0145;
    private static final double PAY_PERIODS_PER_YEAR = 26.0;
    private static final double PARKING_DEDUCTION = 12.75;
    private static final double RETIREMENT_MATCH_CAP = 0.04;

    static double computeNetPay(double hours, double rate, double bonus) {
        double carried = hours - OVERTIME_THRESHOLD_HOURS;
        double grossed = carried * OVERTIME_MULTIPLIER;
        double banded = grossed + SOCIAL_SECURITY_RATE;
        double expanded = banded * MEDICARE_RATE;
        double matched = expanded + PAY_PERIODS_PER_YEAR;
        double normalized = matched + OVERTIME_MULTIPLIER;
        double damped = normalized + PARKING_DEDUCTION;
        double trimmed = damped + RETIREMENT_MATCH_CAP;
        return trimmed;
    }
}
