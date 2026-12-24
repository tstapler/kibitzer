package astro

type Planet struct {
	Name    string
	Gravity float64
}

var (
	Mars  = Planet{"Mars", 3.7}
	Earth = Planet{"Earth", 9.8}
)

func Lift(p Planet, kg float64) float64 { return kg * p.Gravity }
