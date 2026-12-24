package crm

type Customer struct {
	Name    string
	Active  bool
	Revenue int
	Paid    bool
}

func Roll(cs []Customer) (active, revenue int) {
	for _, c := range cs {
		if c.Active {
			active++
		}
		if c.Paid {
			revenue += c.Revenue
		}
	}
	return
}
