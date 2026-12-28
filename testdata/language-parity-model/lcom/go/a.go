package main
type T struct{ a, b, c, d int }
func (t *T) M1() int { return t.a }
func (t *T) M2() int { return t.a + 1 }
func (t *T) M3() int { return t.b }
func (t *T) M4() int { return t.b + 1 }
func main() {}
