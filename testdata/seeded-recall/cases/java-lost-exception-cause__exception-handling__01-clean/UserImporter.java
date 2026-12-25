import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

public class UserImporter {
    public List<String> readUsers(Path csv) {
        try {
            return Files.readAllLines(csv);
        } catch (IOException e) {
            throw new IllegalStateException("cannot import users: " + e.getMessage(), e);
        }
    }
}
