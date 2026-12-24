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
	if o == nil {
		return 0, errors.New("nil order")
	}
	if !o.Paid {
		return 0, errors.New("order unpaid")
	}
	if len(o.Items) == 0 {
		return 0, errors.New("empty order")
	}
	total := 0
	for _, it := range o.Items {
		total += itemRefund(it, restock)
	}
	return total, nil
}

func itemRefund(it Item, restock bool) int {
	if !it.Returnable || it.DaysOwned > 30 {
		return 0
	}
	if !it.Opened {
		return it.Cents
	}
	if restock {
		return it.Cents * 8 / 10
	}
	return it.Cents / 2
}
