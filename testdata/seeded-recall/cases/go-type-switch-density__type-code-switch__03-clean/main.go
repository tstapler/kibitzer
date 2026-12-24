package geom

import (
	"math"
)

type Variant interface {
	Area() float64
}

type Circle struct{ R float64 }
type Rect struct{ W, H float64 }
type Square struct{ S float64 }
type Triangle struct{ B, H float64 }
type Ellipse struct{ A, B float64 }
type Sector struct{ R, Deg float64 }
type Trapezoid struct{ A, B, H float64 }

func (n Circle) Area() float64 {
	return math.Pi * n.R * n.R
}

func (n Rect) Area() float64 {
	return n.W * n.H
}

func (n Square) Area() float64 {
	return n.S * n.S
}

func (n Triangle) Area() float64 {
	return 0.5 * n.B * n.H
}

func (n Ellipse) Area() float64 {
	return math.Pi * n.A * n.B
}

func (n Sector) Area() float64 {
	return math.Pi * n.R * n.R * n.Deg / 360
}

func (n Trapezoid) Area() float64 {
	return (n.A + n.B) / 2 * n.H
}

func Apply(v Variant) float64 {
	return v.Area()
}
