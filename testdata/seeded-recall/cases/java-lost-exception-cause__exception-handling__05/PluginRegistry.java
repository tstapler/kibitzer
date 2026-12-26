import java.util.HashMap;
import java.util.Map;

public class PluginRegistry {
    private final Map<String, Object> loaded = new HashMap<>();

    public Object instantiate(String className) {
        return loaded.computeIfAbsent(className, name -> {
            try {
                return Class.forName(name).getDeclaredConstructor().newInstance();
            } catch (ReflectiveOperationException e) {
                throw new IllegalArgumentException("cannot load plugin " + name + ": " + e.getClass().getSimpleName());
            }
        });
    }
}
