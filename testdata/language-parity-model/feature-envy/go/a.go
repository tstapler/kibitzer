package main
type Data struct{ a, b, c, d, e, f int }
func (d *Data) Sum() int { return d.a }
type U struct{ n int }
func (u *U) Calc(d *Data) int { return d.a + d.b + d.c + d.d + d.e + d.f + u.n }
func main() {}
