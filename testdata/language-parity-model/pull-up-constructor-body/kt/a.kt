open class Base {
    var items = listOf(1)
    fun log(x: Int) {}
}

class A() : Base() {
    constructor(x: Int) : this() {
        items = listOf(1, 2)
        log(items.size)
    }
}

class B() : Base() {
    constructor(x: Int) : this() {
        items = listOf(1, 2)
        log(items.size)
    }
}
