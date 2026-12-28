package main
type A struct{ x, y int }
func (r *A) M0() int { return r.x + r.y }
func (r *A) M1() int { return r.x + r.y }
func (r *A) M2() int { return r.x + r.y }
func (r *A) M3() int { return r.x + r.y }
type B struct{ x, y int }
func (r *B) M0() int { return r.x + r.y }
func (r *B) M1() int { return r.x + r.y }
func (r *B) M2() int { return r.x + r.y }
func (r *B) M3() int { return r.x + r.y }
func main() {}
