fun parsePort(text: String): Int {
    return try {
        val port = text.trim().toInt()
        if (port < 1 || port > 65535) throw NumberFormatException("range")
        port
    } catch (e: NumberFormatException) {
        return -1
    }
}

fun bindAddress(host: String, rawPort: String): String? {
    val port = parsePort(rawPort)
    if (port == -1) {
        return null
    }
    return "$host:$port"
}
