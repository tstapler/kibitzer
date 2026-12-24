package shop

import "slices"

type Item struct {
	SKU string
	Qty int
}

type Cart struct {
	items []Item
}

func (c *Cart) Add(it Item) { c.items = append(c.items, it) }

func (c *Cart) Items() []Item {
	return slices.Clone(c.items)
}

func (c *Cart) Total() int {
	n := 0
	for _, it := range c.items {
		n += it.Qty
	}
	return n
}
