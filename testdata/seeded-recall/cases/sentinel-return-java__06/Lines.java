import java.util.List;

final class Lines {
    static int sum(List<String> lines) {
        int total = 0;
        for (String line : lines) {
            try {
                total += Integer.parseInt(line.trim());
            } catch (NumberFormatException e) {
                return -1;
            }
        }
        return total;
    }

    static String report(List<String> lines) {
        int total = sum(lines);
        return total == -1 ? "invalid input" : "total=" + total;
    }
}
