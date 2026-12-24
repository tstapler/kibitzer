package draw

type Square struct {
	X, Y, Side float64
}

func (s *Square) Move(dx, dy float64) { s.X += dx; s.Y += dy }
func (s *Square) Area() float64       { return s.Side * s.Side }
