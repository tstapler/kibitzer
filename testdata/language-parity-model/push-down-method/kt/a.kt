open class Base {
    fun run(): Int { return 1 }
}

class A : Base() {
    fun go(): Int { return run() }
}

class B : Base() {
    fun other(): Int { return 2 }
}
