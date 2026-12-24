package pets

type Dog struct {
	Name   string
	Age    int
	Weight float64
	Tricks []string
}

func (d *Dog) Birthday()        { d.Age++ }
func (d *Dog) Feed(g float64)   { d.Weight += g / 100 }
func (d *Dog) Describe() string { return d.Name }
func (d *Dog) Senior() bool     { return d.Age > 10 }
