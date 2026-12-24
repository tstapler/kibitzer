package draw2

type Line struct {
	Style
	Len float64
}

func NewLine(n float64) *Line {
	l := &Line{Len: n}
	l.Stroke = "black"
	l.Width = 1
	l.Fill = "none"
	return l
}
