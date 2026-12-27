package main
type Base struct{ n int }
func (b *Base) log() {}
type A struct{ Base }
type B struct{ Base }
func (a *A) Do() {
	a.n++
	a.n++
	a.log()
}
func (b *B) Do() {
	b.n++
	b.n++
	b.log()
}
func main() {}
