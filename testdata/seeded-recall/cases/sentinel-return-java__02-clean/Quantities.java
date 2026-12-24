import java.util.List;

final class Quantities {
    static final class BadQuantityException extends Exception {
        BadQuantityException(String cell, Throwable cause) {
            super("bad quantity: " + cell, cause);
        }
    }

    static int readQuantity(String cell) throws BadQuantityException {
        try {
            return Integer.parseInt(cell.trim());
        } catch (NumberFormatException e) {
            throw new BadQuantityException(cell, e);
        }
    }

    static int totalUnits(List<String> row) {
        int total = 0;
        for (String cell : row) {
            try {
                total += readQuantity(cell);
            } catch (BadQuantityException e) {
                continue;
            }
        }
        return total;
    }
}
