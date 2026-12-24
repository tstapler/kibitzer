import java.util.List;

final class Lines {
    static int sum(List<String> lines) {
        int total = 0;
        int number = 0;
        for (String line : lines) {
            number++;
            try {
                total += Integer.parseInt(line.trim());
            } catch (NumberFormatException e) {
                throw new IllegalArgumentException("line " + number + ": " + line, e);
            }
        }
        return total;
    }

    static String report(List<String> lines) {
        try {
            return "total=" + sum(lines);
        } catch (IllegalArgumentException e) {
            return "invalid input";
        }
    }
}
