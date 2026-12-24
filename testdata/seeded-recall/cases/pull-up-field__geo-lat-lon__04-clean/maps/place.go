package maps

type Place struct {
	Name     string
	Lat, Lon float64
}

func (p *Place) Coord() [2]float64 { return [2]float64{p.Lat, p.Lon} }
