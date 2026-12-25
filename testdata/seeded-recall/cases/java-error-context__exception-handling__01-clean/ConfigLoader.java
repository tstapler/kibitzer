import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;

public class ConfigLoader {
    public static String loadMain(Path p) {
        try {
            return Files.readString(p);
        } catch (IOException e) {
            throw new IllegalStateException("cannot read main config " + p, e);
        }
    }

    public static String loadOverrides(Path p) throws IOException {
        try {
            return Files.readString(p);
        } catch (IOException e) {
            throw new IOException("cannot read overrides " + p, e);
        }
    }
}
