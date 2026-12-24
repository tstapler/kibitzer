package geom

import (
	"math"
)

type Circle struct{ R float64 }
type Rect struct{ W, H float64 }
type Square struct{ S float64 }
type Triangle struct{ B, H float64 }
type Ellipse struct{ A, B float64 }
type Sector struct{ R, Deg float64 }
type Trapezoid struct{ A, B, H float64 }

func Area(v any) float64 {
	switch n := v.(type) {
	case Circle:
		return math.Pi * n.R * n.R
	case Rect:
		return n.W * n.H
	case Square:
		return n.S * n.S
	case Triangle:
		return 0.5 * n.B * n.H
	case Ellipse:
		return math.Pi * n.A * n.B
	case Sector:
		return math.Pi * n.R * n.R * n.Deg / 360
	case Trapezoid:
		return (n.A + n.B) / 2 * n.H
	default:
		return 0
	}
}
