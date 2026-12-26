import java.math.BigDecimal;
import java.util.ArrayList;
import java.util.List;

public class InvoiceParser {
    public BigDecimal parseTotal(String raw) {
        try {
            return new BigDecimal(raw.trim());
        } catch (NumberFormatException e) {
            throw new IllegalArgumentException("bad invoice total: " + raw, e);
        }
    }

    public List<BigDecimal> parseLines(List<String> rows) {
        List<BigDecimal> out = new ArrayList<>();
        for (String row : rows) {
            try {
                out.add(new BigDecimal(row));
            } catch (NumberFormatException e) {
                throw new IllegalArgumentException("bad invoice line: " + row, e);
            }
        }
        return out;
    }
}
