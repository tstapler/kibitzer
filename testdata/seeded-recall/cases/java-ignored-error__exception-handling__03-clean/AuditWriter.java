import java.io.IOException;
import java.io.Writer;

public class AuditWriter {
    private final Writer out;

    public AuditWriter(Writer out) {
        this.out = out;
    }

    public void record(String event) {
        try {
            out.write(event);
            out.write('\n');
        } catch (IOException err) {
            throw new IllegalStateException("audit write failed: " + event, err);
        }
    }

    public void close() {
        try {
            out.close();
        } catch (IOException err) {
            throw new IllegalStateException("close failed", err);
        }
    }
}
