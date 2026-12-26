public class PortParser {
    public static int parse(String text, int fallback) {
        int port = fallback;
        try {
            port = Integer.parseInt(text);
        } catch (NumberFormatException ex) {
            System.err.println("bad port '" + text + "', using " + fallback);
        }
        return port;
    }
}
