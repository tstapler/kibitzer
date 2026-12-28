package main

type Big interface {
	A()
	B()
	C()
	D()
	E()
	F()
}

func U1(x Big) { x.A() }
func U2(x Big) { x.B() }
func U3(x Big) { x.C() }
func main() {}
