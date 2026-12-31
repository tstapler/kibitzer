class Inner {
    fun a(): Int { return 1 }
    fun b(): Int { return 2 }
    fun c(): Int { return 3 }
}

class Outer {
    private val inner = Inner()
    fun a(): Int { return this.inner.a() }
    fun b(): Int { return this.inner.b() }
    fun c(): Int { return this.inner.c() }
}
