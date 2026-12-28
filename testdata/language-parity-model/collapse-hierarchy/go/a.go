package main
type Base struct{}
func (b *Base) A() int { return 1 }
func (b *Base) B() int { return 2 }
func (b *Base) C() int { return 3 }
type S struct{ Base }
func (s *S) A() int { return 4 }
func (s *S) B() int { return 5 }
func (s *S) C() int { return 6 }
func main() {}
