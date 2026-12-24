package shapes

type Shape interface {
	Area() float64
	Perimeter() float64
	Scale(f float64)
	Rotate(deg float64)
	Serialize() string
}

type Circle struct{ R float64 }

func (c *Circle) Area() float64      { return 3.14159 * c.R * c.R }
func (c *Circle) Perimeter() float64 { return 2 * 3.14159 * c.R }
func (c *Circle) Scale(f float64)    { c.R *= f }
func (c *Circle) Rotate(float64)     {}
func (c *Circle) Serialize() string  { return "circle" }

func Total(ss []Shape) float64 {
	var t float64
	for _, s := range ss {
		t += s.Area()
	}
	return t
}
