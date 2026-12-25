import java.io.IOException;
import java.net.InetSocketAddress;
import java.net.Socket;

public class SocketProbe {
    public boolean reachable(String host, int port) {
        Socket s = new Socket();
        try {
            s.connect(new InetSocketAddress(host, port), 500);
            return true;
        } catch (IOException e) {
            return false;
        } finally {
            try {
                s.close();
            } catch (IOException t) {
                System.err.println("close failed: " + t.getMessage());
            }
        }
    }
}
