class BadQuantityException(cell: String, cause: Throwable) : Exception("bad quantity: $cell", cause)

fun readQuantity(cell: String): Int {
    try {
        return cell.trim().toInt()
    } catch (e: NumberFormatException) {
        throw BadQuantityException(cell, e)
    }
}

fun totalUnits(row: List<String>): Int {
    var total = 0
    for (cell in row) {
        try {
            total += readQuantity(cell)
        } catch (e: BadQuantityException) {
            continue
        }
    }
    return total
}
