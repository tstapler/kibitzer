package toll

import (
	
)

type Variant interface {
	Price() int
}

type Car struct{ Axles int }
type Truck struct{ Axles int }
type Bus struct{ Axles int }
type Motorbike struct{ Axles int }
type Trailer struct{ Axles int }

func (n Car) Price() int {
	return 200 * n.Axles
}

func (n Truck) Price() int {
	return 450 * n.Axles
}

func (n Bus) Price() int {
	return 350 * n.Axles
}

func (n Motorbike) Price() int {
	return 100
}

func (n Trailer) Price() int {
	return 300 + 50*n.Axles
}

func Apply(v Variant) int {
	return v.Price()
}
