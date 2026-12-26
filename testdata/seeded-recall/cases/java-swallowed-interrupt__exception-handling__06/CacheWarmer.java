import java.util.List;
import java.util.concurrent.TimeUnit;

public class CacheWarmer {
    public static int warm(List<String> keys) {
        int warmed = 0;
        for (String key : keys) {
            try {
                TimeUnit.MILLISECONDS.sleep(25);
                warmed++;
            } catch (InterruptedException e) {
                System.out.println("skipping " + key);
                continue;
            }
        }
        return warmed;
    }

    public static void main(String[] args) {
        System.out.println(warm(List.of("a", "b", "c")));
    }
}
