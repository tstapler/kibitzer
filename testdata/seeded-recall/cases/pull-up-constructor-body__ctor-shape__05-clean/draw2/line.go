package draw2

type Line struct {
	Style
	Len float64
}

func NewLine(n float64) *Line { return &Line{Style: defaultStyle(), Len: n} }
