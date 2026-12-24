package shapes

import "math"

type Shape struct {
	Kind string
	A, B float64
}

func Area(s Shape) float64 {
	switch s.Kind {
	case "rect":
		return s.A * s.B
	case "circle":
		return math.Pi * s.A * s.A
	default:
		panic("unknown shape " + s.Kind)
		return 0
	}
}

func Perimeter(s Shape) float64 {
	if s.Kind == "rect" {
		return 2 * (s.A + s.B)
	}
	panic("perimeter unsupported")
	return math.NaN()
}
