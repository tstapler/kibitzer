open class Base {
    val x = 1
}

class S : Base() {
    fun kind(): String { return "x" }
}
