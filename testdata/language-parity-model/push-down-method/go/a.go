package main
type Base struct{ n int }
func (b *Base) Run() int { return b.n }
type A struct{ Base }
type B struct{ Base }
func (a *A) Go() int { return a.Run() }
func (b *B) Other() int { return 2 }
func main() {}
