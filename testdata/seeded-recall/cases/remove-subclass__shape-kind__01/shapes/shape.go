package shapes

type Shape struct{}

func (Shape) Kind() string { return "shape" }
func (Shape) Sides() int   { return 0 }
