private fun target(x: Int): Int { return x + 1 }
private fun helper(x: Int): Int { return target(x) }
fun run(): Int { return helper(1) }
