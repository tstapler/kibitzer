package pets

type Cat struct {
	Name   string
	Age    int
	Weight float64
	Lives  int
}

func (c *Cat) Birthday()        { c.Age++ }
func (c *Cat) Feed(g float64)   { c.Weight += g / 100 }
func (c *Cat) Describe() string { return c.Name }
func (c *Cat) Senior() bool     { return c.Age > 10 }
