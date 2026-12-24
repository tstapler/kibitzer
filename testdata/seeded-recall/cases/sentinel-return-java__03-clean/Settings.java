import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Properties;

final class Settings {
    static Properties load(Path path) {
        try (InputStream in = Files.newInputStream(path)) {
            Properties props = new Properties();
            props.load(in);
            return props;
        } catch (IOException e) {
            throw new UncheckedIOException("cannot load " + path, e);
        }
    }

    static int workerCount(Path path) {
        try {
            return Integer.parseInt(load(path).getProperty("workers", "4"));
        } catch (UncheckedIOException e) {
            return 1;
        }
    }
}
