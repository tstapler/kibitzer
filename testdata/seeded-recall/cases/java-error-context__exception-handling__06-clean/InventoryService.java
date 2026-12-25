import java.util.HashMap;
import java.util.Map;

public class InventoryService {
    private final Map<String, Integer> stock = new HashMap<>();

    public int reserve(String sku, int qty) {
        try {
            return decrement(sku, qty);
        } catch (IllegalStateException e) {
            throw new IllegalStateException("reserve failed for sku " + sku, e);
        }
    }

    public int release(String sku, int qty) {
        try {
            try {
                return decrement(sku, -qty);
            } catch (NullPointerException npe) {
                return 0;
            }
        } catch (IllegalStateException e) {
            throw new IllegalStateException("release failed for sku " + sku, e);
        }
    }

    private int decrement(String sku, int qty) {
        int cur = stock.get(sku);
        if (cur < qty) throw new IllegalStateException("insufficient stock");
        stock.put(sku, cur - qty);
        return cur - qty;
    }
}
