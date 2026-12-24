package cart

type Item struct {
	Price float64
	Qty   int
}

type Cart struct {
	Items    []Item
	Discount float64
	TaxRate  float64
}

func (c *Cart) Total() float64 {
	var sum float64
	for _, it := range c.Items {
		sum += it.Price * float64(it.Qty)
	}
	sum -= sum * c.Discount
	return sum * (1 + c.TaxRate)
}
