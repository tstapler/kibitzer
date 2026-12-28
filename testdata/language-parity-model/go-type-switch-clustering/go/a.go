package main
type T struct{ k any }
func (t T) A() int { switch t.k.(type) { case int: return 1; case string: return 2 }; return 0 }
func (t T) B() int { switch t.k.(type) { case int: return 1; case string: return 2 }; return 0 }
func (t T) C() int { switch t.k.(type) { case int: return 1; case string: return 2 }; return 0 }
func main() {}
