package main
func target(x int) int { return x + 1 }
func helper(x int) int { return target(x) }
func main() { helper(1) }
