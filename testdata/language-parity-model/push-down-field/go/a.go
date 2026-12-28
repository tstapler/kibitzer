package main
type Base struct{ secret int }
type A struct{ Base }
type B struct{ Base }
func (a *A) Get() int { return a.secret }
func (b *B) Other() int { return 2 }
func main() {}
