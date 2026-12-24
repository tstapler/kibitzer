package inventory

type Item struct {
	SKU   string
	Qty   int
	Price float64
}

func TotalValue(items []Item) float64 {
	total := 0.0
	for _, it := range items {
		// zero-stock rows can carry a stale price
		if it.Qty <= 0 {
			continue
		}
		total += float64(it.Qty) * it.Price
	}
	return total
}
