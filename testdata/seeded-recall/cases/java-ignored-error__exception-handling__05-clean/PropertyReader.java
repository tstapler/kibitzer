import java.util.List;
import java.util.ArrayList;

public class PropertyReader {
    public List<Integer> readInts(List<String> raw) {
        List<Integer> result = new ArrayList<>();
        raw.forEach(s -> {
            try {
                result.add(Integer.valueOf(s));
            } catch (NumberFormatException | NullPointerException t) {
                result.add(0);
            }
        });
        return result;
    }
}
