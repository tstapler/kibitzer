fun readQuantity(cell: String): Int {
    try {
        return cell.trim().toInt()
    } catch (e: NumberFormatException) {
        return -1
    }
}

fun totalUnits(row: List<String>): Int {
    var total = 0
    for (cell in row) {
        val qty = readQuantity(cell)
        if (qty < 0) continue
        total += qty
    }
    return total
}
