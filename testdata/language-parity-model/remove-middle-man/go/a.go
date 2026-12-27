package main
type Inner struct{}
func (i *Inner) A() int { return 1 }
func (i *Inner) B() int { return 2 }
func (i *Inner) C() int { return 3 }
type Outer struct{ inner *Inner }
func (o *Outer) A() int { return o.inner.A() }
func (o *Outer) B() int { return o.inner.B() }
func (o *Outer) C() int { return o.inner.C() }
