package refunds

import "errors"

type Order struct {
	Paid     bool
	Shipped  bool
	Items    []Item
	Currency string
}

type Item struct {
	Returnable bool
	Opened     bool
	Cents      int
	DaysOwned  int
}

func RefundTotal(o *Order, restock bool) (int, error) {
	total := 0
	if o != nil {
		if o.Paid {
			if len(o.Items) > 0 {
				for _, it := range o.Items {
					if it.Returnable {
						if it.DaysOwned <= 30 {
							if it.Opened {
								if restock {
									total += it.Cents * 8 / 10
								} else {
									total += it.Cents / 2
								}
							} else {
								total += it.Cents
							}
						}
					}
				}
				return total, nil
			}
			return 0, errors.New("empty order")
		}
		return 0, errors.New("order unpaid")
	}
	return 0, errors.New("nil order")
}
