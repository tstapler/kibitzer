import java.io.IOException;
import java.io.UncheckedIOException;
import java.io.Writer;
import java.io.StringWriter;
import java.util.List;

public class MetricsExporter {
    public String render(List<String> names) {
        StringWriter sw = new StringWriter();
        names.forEach(n -> write(sw, n));
        return sw.toString();
    }

    private void write(Writer w, String name) {
        try {
            w.write(name + "\n");
        } catch (IOException e) {
            throw new UncheckedIOException("failed to write metric " + name, e);
        }
    }

    public void flushAll(List<Writer> sinks) throws IOException {
        for (Writer w : sinks) {
            try (w) {
                w.flush();
            } catch (IOException e) {
                throw new IOException("flush failed on " + w, e);
            }
        }
    }
}
