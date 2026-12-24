package inventory

type Item struct {
	SKU string
	Qty int
}

// Reserve takes qty units of sku, reporting whether stock sufficed.
func Reserve(items []Item, sku string, qty int) bool {
	for i := range items {
		if items[i].SKU != sku {
			continue
		}
		if items[i].Qty >= qty {
			items[i].Qty -= qty
			return true
		}
		return false
	}
	return false
}
