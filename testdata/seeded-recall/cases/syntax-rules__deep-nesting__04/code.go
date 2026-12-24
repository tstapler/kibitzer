package inventory

import "fmt"

type Stock struct {
	Qty      int
	Reserved int
	Disabled bool
}

func Reserve(stock map[string]*Stock, want map[string]int) error {
	for sku, n := range want {
		s, ok := stock[sku]
		if ok {
			if !s.Disabled {
				if n > 0 {
					if s.Qty-s.Reserved >= n {
						s.Reserved += n
					} else {
						return fmt.Errorf("insufficient stock for %s", sku)
					}
				} else {
					return fmt.Errorf("bad quantity for %s", sku)
				}
			} else {
				return fmt.Errorf("%s is disabled", sku)
			}
		} else {
			return fmt.Errorf("unknown sku %s", sku)
		}
	}
	return nil
}
