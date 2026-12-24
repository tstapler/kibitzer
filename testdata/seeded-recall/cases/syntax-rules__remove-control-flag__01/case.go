package inventory

type Item struct {
	SKU string
	Qty int
}

// Reserve takes qty units of sku, reporting whether stock sufficed.
func Reserve(items []Item, sku string, qty int) bool {
	done := false
	ok := false
	i := 0
	for i < len(items) && !done {
		if items[i].SKU == sku {
			done = true
			if items[i].Qty >= qty {
				items[i].Qty -= qty
				ok = true
			}
		}
		i++
	}
	return ok
}
