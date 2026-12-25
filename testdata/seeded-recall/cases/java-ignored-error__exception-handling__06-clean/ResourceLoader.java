import java.io.IOException;
import java.io.InputStream;

public class ResourceLoader {
    public byte[] load(String name) {
        try (InputStream in = getClass().getResourceAsStream(name)) {
            if (in == null) {
                return new byte[0];
            }
            return in.readAllBytes();
        } catch (IOException e) {
            throw new IllegalStateException("failed to read " + name, e);
        }
    }

    public void preload(String... names) {
        for (String n : names) {
            try {
                load(n);
            } catch (IllegalStateException ex) {
                throw new IllegalStateException("preload aborted at " + n, ex);
            }
        }
    }
}
