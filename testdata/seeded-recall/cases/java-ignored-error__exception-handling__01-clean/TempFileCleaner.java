import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

public class TempFileCleaner {
    public void clean(List<Path> files) {
        for (Path p : files) {
            try {
                Files.delete(p);
            } catch (IOException e) {
                System.err.println("could not delete " + p + ": " + e);
            }
        }
    }
}
