package draw

type Circle struct {
	Pos
	R float64
}

func (c *Circle) Area() float64 { return 3.14 * c.R * c.R }
