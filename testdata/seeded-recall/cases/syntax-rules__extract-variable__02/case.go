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
	if strings.ToUpper(strings.TrimSpace(o.Customer.Billing.Country)) == "US" && strings.ToUpper(strings.TrimSpace(o.Customer.Billing.Region)) == "CA" {
		return "CA sales tax"
	}
	if strings.ToUpper(strings.TrimSpace(o.Customer.Billing.Country)) == "US" {
		return "no sales tax collected (" + strings.ToUpper(strings.TrimSpace(o.Customer.Billing.Region)) + ")"
	}
	return "VAT"
}
