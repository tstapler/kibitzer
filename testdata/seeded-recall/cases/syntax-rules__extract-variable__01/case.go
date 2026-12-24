package finance

import (
	"fmt"
	"math"
)

// MonthlyPayment returns the loan payment for the given terms.
func MonthlyPayment(principal, annualRate float64, years int) float64 {
	return principal * (annualRate / 12) * math.Pow(1+annualRate/12, float64(years*12)) / (math.Pow(1+annualRate/12, float64(years*12)) - 1)
}

// TotalInterest returns interest paid over the life of the loan.
func TotalInterest(principal, annualRate float64, years int) float64 {
	return principal*(annualRate/12)*math.Pow(1+annualRate/12, float64(years*12))/(math.Pow(1+annualRate/12, float64(years*12))-1)*float64(years*12) - principal
}

// Describe renders the payment as a short line.
func Describe(principal, annualRate float64, years int) string {
	if years <= 0 {
		return "no term"
	}
	return fmt.Sprintf("%.2f per month over %d years", MonthlyPayment(principal, annualRate, years), years)
}
