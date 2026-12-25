import java.io.IOException;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;

public class ShipmentClient {
    private final HttpClient http = HttpClient.newHttpClient();

    public String track(String code) {
        try {
            return get("https://carrier.example/track/" + code);
        } catch (IOException | InterruptedException e) {
            throw new IllegalStateException("tracking lookup failed for " + code, e);
        }
    }

    private String get(String url) throws IOException, InterruptedException {
        HttpRequest req = HttpRequest.newBuilder(URI.create(url)).build();
        try {
            return http.send(req, HttpResponse.BodyHandlers.ofString()).body();
        } catch (IOException e) {
            throw new IOException("GET " + url + " failed", e);
        }
    }
}
