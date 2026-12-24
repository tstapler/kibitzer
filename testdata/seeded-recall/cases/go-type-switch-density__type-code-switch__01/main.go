package expr

import (
	"fmt"
)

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

func Describe(v any) string {
	switch n := v.(type) {
	case Num:
		return fmt.Sprintf("%g", n.V)
	case Str:
		return fmt.Sprintf("%q", n.V)
	case Bool:
		return fmt.Sprint(n.V)
	case Add:
		return n.L + " + " + n.R
	case Sub:
		return n.L + " - " + n.R
	case Mul:
		return n.L + " * " + n.R
	case Div:
		return n.L + " / " + n.R
	case Neg:
		return "-" + n.X
	case Call:
		return fmt.Sprintf("%s(%d args)", n.Fn, len(n.Args))
	case Var:
		return n.Name
	case Cond:
		return fmt.Sprintf("if %s then %s else %s", n.Test, n.Then, n.Else)
	case List:
		return fmt.Sprintf("[%d items]", len(n.Items))
	default:
		return "?"
	}
}
