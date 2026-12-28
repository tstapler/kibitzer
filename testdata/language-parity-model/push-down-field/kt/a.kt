open class Base {
    protected var secret = 1
}

class A : Base() {
    fun get(): Int { return secret }
}

class B : Base() {
    fun other(): Int { return 2 }
}
