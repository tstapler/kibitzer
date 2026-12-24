package finance

import (
	"fmt"
	"math"
)

// MonthlyPayment returns the loan payment for the given terms.
func MonthlyPayment(principal, annualRate float64, years int) float64 {
	monthlyRate := annualRate / 12
	months := float64(years * 12)
	growth := math.Pow(1+monthlyRate, months)
	return principal * monthlyRate * growth / (growth - 1)
}

// TotalInterest returns interest paid over the life of the loan.
func TotalInterest(principal, annualRate float64, years int) float64 {
	months := float64(years * 12)
	return MonthlyPayment(principal, annualRate, years)*months - principal
}

// Describe renders the payment as a short line.
func Describe(principal, annualRate float64, years int) string {
	if years <= 0 {
		return "no term"
	}
	return fmt.Sprintf("%.2f per month over %d years", MonthlyPayment(principal, annualRate, years), years)
}
