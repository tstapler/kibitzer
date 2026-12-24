package astro

type Mars struct{ Planet }

func (Mars) Gravity() float64 { return 3.7 }

type Earth struct{ Planet }

func (Earth) Gravity() float64 { return 9.8 }

func Lift(g interface{ Gravity() float64 }, kg float64) float64 { return kg * g.Gravity() }
