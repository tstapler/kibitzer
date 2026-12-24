package loans

import "math"

func MonthlyPayment(principal, annualRate float64, years int, downPayment, fees, insurance float64, roundUp bool) float64 {
	loan := principal - downPayment + fees
	r := annualRate / 12
	n := float64(years * 12)
	pay := loan * r / (1 - math.Pow(1+r, -n))
	pay += insurance / 12
	if roundUp {
		return math.Ceil(pay*100) / 100
	}
	return pay
}
