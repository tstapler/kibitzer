class InvalidPortException(message: String, cause: Throwable) : RuntimeException(message, cause)

fun parsePort(text: String): Int {
    return try {
        val port = text.trim().toInt()
        if (port < 1 || port > 65535) throw NumberFormatException("range")
        port
    } catch (e: NumberFormatException) {
        throw InvalidPortException("bad port: $text", e)
    }
}

fun bindAddress(host: String, rawPort: String): String = "$host:${parsePort(rawPort)}"
