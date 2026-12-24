package inventory

import "slices"

type Slot struct {
	Bin string
	Qty int
}

type shelf struct {
	slots []Slot
}

type Warehouse struct {
	Name  string
	shelf shelf
}

func (w *Warehouse) Stock(s Slot) { w.shelf.slots = append(w.shelf.slots, s) }

func (w *Warehouse) Slots() []Slot { return slices.Clone(w.shelf.slots) }
