package shipping

// Quote returns the shipping cost in cents for a parcel.
func Quote(weightGrams int, zone int, express bool) int {
	cost := 0
	if weightGrams <= 500 {
		cost = 495
	} else if weightGrams <= 2000 {
		cost = 795 + (weightGrams-500)/100*12
	} else {
		cost = 1650 + (weightGrams-2000)/250*40
	}
	if zone == 3 {
		cost = cost * 135 / 100
	} else if zone == 4 {
		cost = cost * 180 / 100
	}
	if express {
		cost += 899
	}
	if cost > 9999 {
		cost = 9999
	}
	return cost
}
