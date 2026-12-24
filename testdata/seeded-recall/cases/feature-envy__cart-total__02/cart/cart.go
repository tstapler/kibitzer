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
