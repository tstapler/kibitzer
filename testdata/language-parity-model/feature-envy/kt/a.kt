class Data {
    var a = 1
    var b = 2
    var c = 3
    var d = 4
    var e = 5
    var f = 6
    fun sum(): Int { return a }
}

class U {
    var n = 0
    fun calc(d: Data): Int { return d.a + d.b + d.c + d.d + d.e + d.f + n }
}
