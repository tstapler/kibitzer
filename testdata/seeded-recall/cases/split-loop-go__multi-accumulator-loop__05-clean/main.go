package crm

type Customer struct {
	Name    string
	Active  bool
	Revenue int
	Paid    bool
}

func CountActive(cs []Customer) int {
	n := 0
	for _, c := range cs {
		if c.Active {
			n++
		}
	}
	return n
}

func PaidRevenue(cs []Customer) int {
	sum := 0
	for _, c := range cs {
		if c.Paid {
			sum += c.Revenue
		}
	}
	return sum
}

func Roll(cs []Customer) (active, revenue int) {
	return CountActive(cs), PaidRevenue(cs)
}
