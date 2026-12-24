package invoices

import "strings"

type Address struct{ Country, Region string }
type Customer struct{ Billing Address }
type Order struct {
	Customer *Customer
	Notes    string
}

// TaxLabel names the tax regime for an order.
func TaxLabel(o *Order) string {
	country := strings.ToUpper(strings.TrimSpace(o.Customer.Billing.Country))
	region := strings.ToUpper(strings.TrimSpace(o.Customer.Billing.Region))
	if country == "US" && region == "CA" {
		return "CA sales tax"
	}
	if country == "US" {
		return "no sales tax collected (" + region + ")"
	}
	return "VAT"
}
