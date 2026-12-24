package shapes

type Shape struct {
	KindName string
	NSides   int
}

func (s Shape) Kind() string { return s.KindName }
func (s Shape) Sides() int   { return s.NSides }

func NewSquare() Shape   { return Shape{"square", 4} }
func NewTriangle() Shape { return Shape{"triangle", 3} }
