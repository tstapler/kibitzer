package shipping

const (
	lightLimitGrams  = 500
	mediumLimitGrams = 2000

	lightRateCents       = 495
	mediumBaseCents      = 795
	mediumStepGrams      = 100
	mediumStepCents      = 12
	heavyBaseCents       = 1650
	heavyStepGrams       = 250
	heavyStepCents       = 40
	farZone              = 3
	remoteZone           = 4
	farZonePercent       = 135
	remoteZonePercent    = 180
	expressSurchargeCent = 899
	maxQuoteCents        = 9999
)

// Quote returns the shipping cost in cents for a parcel.
func Quote(weightGrams int, zone int, express bool) int {
	cost := 0
	if weightGrams <= lightLimitGrams {
		cost = lightRateCents
	} else if weightGrams <= mediumLimitGrams {
		cost = mediumBaseCents + (weightGrams-lightLimitGrams)/mediumStepGrams*mediumStepCents
	} else {
		cost = heavyBaseCents + (weightGrams-mediumLimitGrams)/heavyStepGrams*heavyStepCents
	}
	if zone == farZone {
		cost = cost * farZonePercent / 100
	} else if zone == remoteZone {
		cost = cost * remoteZonePercent / 100
	}
	if express {
		cost += expressSurchargeCent
	}
	if cost > maxQuoteCents {
		cost = maxQuoteCents
	}
	return cost
}
