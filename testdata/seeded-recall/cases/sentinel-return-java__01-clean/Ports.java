final class Ports {
    static final class InvalidPortException extends RuntimeException {
        InvalidPortException(String message, Throwable cause) {
            super(message, cause);
        }
    }

    static int parsePort(String text) {
        try {
            int port = Integer.parseInt(text.trim());
            if (port < 1 || port > 65535) {
                throw new NumberFormatException("range");
            }
            return port;
        } catch (NumberFormatException e) {
            throw new InvalidPortException("bad port: " + text, e);
        }
    }

    static String bindAddress(String host, String rawPort) {
        return host + ":" + parsePort(rawPort);
    }
}
