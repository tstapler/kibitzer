package pricing

type Cart struct {
	Cents   []int
	TaxRate float64
}

func (c Cart) Subtotal() int {
	sum := 0
	for _, v := range c.Cents {
		sum += v
	}
	return sum
}

func (c Cart) Total() int {
	sub := c.Subtotal()
	return sub + int(float64(sub)*c.TaxRate)
}
