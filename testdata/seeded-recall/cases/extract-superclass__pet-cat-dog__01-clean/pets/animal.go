package pets

type Animal struct {
	Name   string
	Age    int
	Weight float64
}

func (a *Animal) Birthday()        { a.Age++ }
func (a *Animal) Feed(g float64)   { a.Weight += g / 100 }
func (a *Animal) Describe() string { return a.Name }
func (a *Animal) Senior() bool     { return a.Age > 10 }
