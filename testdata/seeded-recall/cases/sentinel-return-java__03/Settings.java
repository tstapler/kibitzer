import java.io.IOException;
import java.io.InputStream;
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
            System.err.println("cannot load " + path + ": " + e.getMessage());
            return null;
        }
    }

    static int workerCount(Path path) {
        Properties props = load(path);
        if (props == null) {
            return 1;
        }
        return Integer.parseInt(props.getProperty("workers", "4"));
    }
}
