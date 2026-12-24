fun sumLines(lines: List<String>): Int {
    var total = 0
    for ((index, line) in lines.withIndex()) {
        try {
            total += line.trim().toInt()
        } catch (e: NumberFormatException) {
            throw IllegalArgumentException("line ${index + 1}: $line", e)
        }
    }
    return total
}

fun report(lines: List<String>): String =
    try {
        "total=${sumLines(lines)}"
    } catch (e: IllegalArgumentException) {
        "invalid input"
    }
