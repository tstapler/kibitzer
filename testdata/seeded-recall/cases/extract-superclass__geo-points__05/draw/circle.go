package draw

type Circle struct {
	X, Y, R float64
}

func (c *Circle) Move(dx, dy float64) { c.X += dx; c.Y += dy }
func (c *Circle) Area() float64       { return 3.14 * c.R * c.R }
