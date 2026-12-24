package draw2

type Dot struct {
	Style
	R float64
}

func NewDot(r float64) *Dot { return &Dot{Style: defaultStyle(), R: r} }
