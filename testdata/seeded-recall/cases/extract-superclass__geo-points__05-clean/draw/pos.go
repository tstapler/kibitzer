package draw

type Pos struct{ X, Y float64 }

func (p *Pos) Move(dx, dy float64) { p.X += dx; p.Y += dy }
