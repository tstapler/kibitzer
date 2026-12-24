package astro

type Planet struct{ Name string }

func (p Planet) Weight(kg float64) float64 { return kg * 9.8 }
