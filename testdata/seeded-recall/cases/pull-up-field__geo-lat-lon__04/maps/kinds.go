package maps

type City struct {
	Place
	Lat, Lon   float64
	Population int
}

type Landmark struct {
	Place
	Lat, Lon float64
	Era      string
}

func (c *City) Coord() [2]float64     { return [2]float64{c.Lat, c.Lon} }
func (l *Landmark) Coord() [2]float64 { return [2]float64{l.Lat, l.Lon} }
