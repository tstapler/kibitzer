package shop

type OrderProcessor struct {
	Inventory Inventory
	Pricing   Pricing
	Shipping  Shipping
	Mailer    Mailer
	errors    []string
	maxQty    int
}

func (p *OrderProcessor) Validate(sku string, q int) bool {
	if q <= 0 || q > p.maxQty {
		p.errors = append(p.errors, "qty")
		return false
	}
	return p.Inventory.stock[sku] >= q
}

func (p *OrderProcessor) Errors() []string { return p.errors }
