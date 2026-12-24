package expr

import (
	"fmt"
)

type Variant interface {
	Describe() string
}

type Num struct{ V float64 }
type Str struct{ V string }
type Bool struct{ V bool }
type Add struct{ L, R string }
type Sub struct{ L, R string }
type Mul struct{ L, R string }
type Div struct{ L, R string }
type Neg struct{ X string }
type Call struct{ Fn string; Args []string }
type Var struct{ Name string }
type Cond struct{ Test, Then, Else string }
type List struct{ Items []string }

func (n Num) Describe() string {
	return fmt.Sprintf("%g", n.V)
}

func (n Str) Describe() string {
	return fmt.Sprintf("%q", n.V)
}

func (n Bool) Describe() string {
	return fmt.Sprint(n.V)
}

func (n Add) Describe() string {
	return n.L + " + " + n.R
}

func (n Sub) Describe() string {
	return n.L + " - " + n.R
}

func (n Mul) Describe() string {
	return n.L + " * " + n.R
}

func (n Div) Describe() string {
	return n.L + " / " + n.R
}

func (n Neg) Describe() string {
	return "-" + n.X
}

func (n Call) Describe() string {
	return fmt.Sprintf("%s(%d args)", n.Fn, len(n.Args))
}

func (n Var) Describe() string {
	return n.Name
}

func (n Cond) Describe() string {
	return fmt.Sprintf("if %s then %s else %s", n.Test, n.Then, n.Else)
}

func (n List) Describe() string {
	return fmt.Sprintf("[%d items]", len(n.Items))
}

func Apply(v Variant) string {
	return v.Describe()
}
