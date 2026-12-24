package billing

import (
	"fmt"
	"sort"
	"strings"
)

type Line struct {
	SKU   string
	Qty   int
	Cents int
}

type Customer struct {
	Name    string
	Region  string
	Premium bool
}

func BuildInvoice(c Customer, lines []Line, coupon string) (string, error) {
	if c.Name == "" {
		return "", fmt.Errorf("missing customer name")
	}
	if len(lines) == 0 {
		return "", fmt.Errorf("no lines")
	}
	seen := map[string]bool{}
	for _, l := range lines {
		if l.Qty <= 0 {
			return "", fmt.Errorf("bad qty for %s", l.SKU)
		}
		if l.Cents < 0 {
			return "", fmt.Errorf("bad price for %s", l.SKU)
		}
		if seen[l.SKU] {
			return "", fmt.Errorf("duplicate sku %s", l.SKU)
		}
		seen[l.SKU] = true
	}
	sorted := make([]Line, len(lines))
	copy(sorted, lines)
	sort.Slice(sorted, func(i, j int) bool { return sorted[i].SKU < sorted[j].SKU })
	subtotal := 0
	for _, l := range sorted {
		subtotal += l.Qty * l.Cents
	}
	discount := 0
	switch strings.ToUpper(coupon) {
	case "":
	case "WELCOME10":
		discount = subtotal / 10
	case "BULK25":
		if subtotal > 100000 {
			discount = subtotal / 4
		}
	case "FLAT5":
		discount = 500
	default:
		return "", fmt.Errorf("unknown coupon %q", coupon)
	}
	if c.Premium {
		discount += subtotal / 20
	}
	if discount > subtotal {
		discount = subtotal
	}
	taxable := subtotal - discount
	rate := 0.0
	switch c.Region {
	case "CA":
		rate = 0.0725
	case "NY":
		rate = 0.04
	case "TX":
		rate = 0.0625
	case "OR":
		rate = 0
	default:
		rate = 0.05
	}
	tax := int(float64(taxable) * rate)
	shipping := 0
	switch {
	case taxable == 0:
		shipping = 0
	case taxable < 5000:
		shipping = 799
	case taxable < 20000:
		shipping = 399
	default:
		shipping = 0
	}
	total := taxable + tax + shipping
	var sb strings.Builder
	sb.WriteString("INVOICE\n")
	sb.WriteString("=======\n")
	sb.WriteString(fmt.Sprintf("Customer: %s (%s)\n", c.Name, c.Region))
	sb.WriteString("\n")
	for _, l := range sorted {
		sb.WriteString(fmt.Sprintf("%-12s x%-3d %8.2f\n", l.SKU, l.Qty, float64(l.Qty*l.Cents)/100))
	}
	sb.WriteString("\n")
	sb.WriteString(fmt.Sprintf("Subtotal: %10.2f\n", float64(subtotal)/100))
	if discount > 0 {
		sb.WriteString(fmt.Sprintf("Discount: %10.2f\n", -float64(discount)/100))
	}
	sb.WriteString(fmt.Sprintf("Tax:      %10.2f\n", float64(tax)/100))
	sb.WriteString(fmt.Sprintf("Shipping: %10.2f\n", float64(shipping)/100))
	sb.WriteString(fmt.Sprintf("Total:    %10.2f\n", float64(total)/100))
	if total > 100000 {
		sb.WriteString("NOTE: orders over 1000.00 require manual approval\n")
	}
	if c.Premium {
		sb.WriteString("Thank you for being a premium customer\n")
	}
	return sb.String(), nil
}
