final class Ports {
    static int parsePort(String text) {
        try {
            int port = Integer.parseInt(text.trim());
            if (port < 1 || port > 65535) {
                throw new NumberFormatException("range");
            }
            return port;
        } catch (NumberFormatException e) {
            return -1;
        }
    }

    static String bindAddress(String host, String rawPort) {
        int port = parsePort(rawPort);
        if (port == -1) {
            return null;
        }
        return host + ":" + port;
    }
}
