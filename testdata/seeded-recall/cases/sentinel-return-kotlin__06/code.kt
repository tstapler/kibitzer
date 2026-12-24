fun sumLines(lines: List<String>): Int {
    var total = 0
    for (line in lines) {
        try {
            total += line.trim().toInt()
        } catch (e: NumberFormatException) {
            return -1
        }
    }
    return total
}

fun report(lines: List<String>): String {
    val total = sumLines(lines)
    return if (total == -1) "invalid input" else "total=$total"
}
