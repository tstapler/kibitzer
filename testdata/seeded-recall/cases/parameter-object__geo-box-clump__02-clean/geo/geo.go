package geo

type Box struct{ MinLat, MaxLat, MinLon, MaxLon float64 }

func (b Box) Contains(lat, lon float64) bool {
	return lat >= b.MinLat && lat <= b.MaxLat && lon >= b.MinLon && lon <= b.MaxLon
}

func (b Box) Area() float64 { return (b.MaxLat - b.MinLat) * (b.MaxLon - b.MinLon) }

func (b Box) CenterLat() float64 { return (b.MinLat + b.MaxLat) / 2 }

func (b Box) CenterLon() float64 { return (b.MinLon + b.MaxLon) / 2 }

func (b Box) Expand(by float64) Box {
	return Box{b.MinLat - by, b.MaxLat + by, b.MinLon - by, b.MaxLon + by}
}
