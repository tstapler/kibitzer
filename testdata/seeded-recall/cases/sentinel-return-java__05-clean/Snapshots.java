import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.NoSuchFileException;
import java.nio.file.Path;

final class Snapshots {
    static byte[] read(Path path) throws IOException {
        return Files.readAllBytes(path);
    }

    static boolean restore(Path path, java.io.OutputStream target) throws IOException {
        try {
            target.write(read(path));
            return true;
        } catch (NoSuchFileException e) {
            return false;
        }
    }
}
