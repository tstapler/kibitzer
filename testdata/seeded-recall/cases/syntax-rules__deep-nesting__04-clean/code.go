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
		if !ok {
			return fmt.Errorf("unknown sku %s", sku)
		}
		if s.Disabled {
			return fmt.Errorf("%s is disabled", sku)
		}
		if n <= 0 {
			return fmt.Errorf("bad quantity for %s", sku)
		}
		if s.Qty-s.Reserved < n {
			return fmt.Errorf("insufficient stock for %s", sku)
		}
		s.Reserved += n
	}
	return nil
}
