import java.util.List;

final class Quantities {
    static int readQuantity(String cell) {
        try {
            return Integer.parseInt(cell.trim());
        } catch (NumberFormatException e) {
            return -1;
        }
    }

    static int totalUnits(List<String> row) {
        int total = 0;
        for (String cell : row) {
            int qty = readQuantity(cell);
            if (qty < 0) {
                continue;
            }
            total += qty;
        }
        return total;
    }
}
