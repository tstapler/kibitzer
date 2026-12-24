package inventory

type Item struct {
	SKU   string
	Qty   int
	Price float64
}

func TotalValue(items []Item) float64 {
	// initialize total to zero
	total := 0.0
	// loop over each item in the items slice
	for _, it := range items {
		// check if the quantity is less than or equal to zero
		if it.Qty <= 0 {
			// skip this item and go to the next one
			continue
		}
		// add quantity times price to the total
		total += float64(it.Qty) * it.Price
	}
	// return the total
	return total
}
