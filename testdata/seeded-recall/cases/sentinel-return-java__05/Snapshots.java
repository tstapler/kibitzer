import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.NoSuchFileException;
import java.nio.file.Path;

final class Snapshots {
    static byte[] read(Path path) throws IOException {
        try {
            return Files.readAllBytes(path);
        } catch (NoSuchFileException e) {
            return null;
        }
    }

    static boolean restore(Path path, java.io.OutputStream target) throws IOException {
        byte[] data = read(path);
        if (data == null) {
            return false;
        }
        target.write(data);
        return true;
    }
}
