package shop

type Inventory struct{ stock map[string]int }

func (i *Inventory) Reserve(sku string, q int) { i.stock[sku] -= q }
func (i *Inventory) Restock(sku string, q int) { i.stock[sku] += q }
func (i *Inventory) Low(sku string) bool       { return i.stock[sku] < 5 }
