package main
type Base struct{ n int }
type A struct{ Base }
type B struct{ Base }
func NewA() *A { a := &A{}; a.n = 1; a.n++; return a }
func NewB() *B { b := &B{}; b.n = 1; b.n++; return b }
func main() {}
