open class Base {
    open fun a(): Int { return 1 }
    open fun b(): Int { return 2 }
    open fun c(): Int { return 3 }
}

class S : Base() {
    override fun a(): Int { return 4 }
    override fun b(): Int { return 5 }
    override fun c(): Int { return 6 }
}
