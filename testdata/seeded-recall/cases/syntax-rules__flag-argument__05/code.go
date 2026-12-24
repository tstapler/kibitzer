package pricing

type Cart struct {
	Cents   []int
	TaxRate float64
}

func (c Cart) Total(includeTax bool) int {
	sum := 0
	for _, v := range c.Cents {
		sum += v
	}
	if includeTax {
		sum += int(float64(sum) * c.TaxRate)
	}
	return sum
}
