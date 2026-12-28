open class Base {
    fun log(x: Int) {}
}

class A : Base() {
    fun doIt(): Int {
        val total = 2
        log(total)
        return total + 1
    }
}

class B : Base() {
    fun doIt(): Int {
        val total = 2
        log(total)
        return total + 1
    }
}
