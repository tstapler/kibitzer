package checkout

import "m/cart"

type Summary struct{ lines int }

func (s *Summary) Total(c *cart.Cart) float64 {
	var sum float64
	for _, it := range c.Items {
		sum += it.Price * float64(it.Qty)
	}
	sum -= sum * c.Discount
	return sum * (1 + c.TaxRate)
}

func (s *Summary) Lines() int { return s.lines }
