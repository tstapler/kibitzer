package toll

import (
	
)

type Car struct{ Axles int }
type Truck struct{ Axles int }
type Bus struct{ Axles int }
type Motorbike struct{ Axles int }
type Trailer struct{ Axles int }

func Price(v any) int {
	switch n := v.(type) {
	case Car:
		return 200 * n.Axles
	case Truck:
		return 450 * n.Axles
	case Bus:
		return 350 * n.Axles
	case Motorbike:
		return 100
	case Trailer:
		return 300 + 50*n.Axles
	default:
		return 0
	}
}
