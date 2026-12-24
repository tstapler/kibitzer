package draw2

type Dot struct {
	Style
	R float64
}

func NewDot(r float64) *Dot {
	d := &Dot{R: r}
	d.Stroke = "black"
	d.Width = 1
	d.Fill = "none"
	return d
}
