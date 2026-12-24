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
	if err := validate(c, lines); err != nil {
		return "", err
	}
	sorted := sortedCopy(lines)
	subtotal := sumLines(sorted)
	discount, err := discountFor(c, subtotal, coupon)
	if err != nil {
		return "", err
	}
	taxable := subtotal - discount
	tax := int(float64(taxable) * taxRate(c.Region))
	shipping := shippingFor(taxable)
	return render(c, sorted, subtotal, discount, tax, shipping), nil
}

func validate(c Customer, lines []Line) error {
	if c.Name == "" {
		return fmt.Errorf("missing customer name")
	}
	if len(lines) == 0 {
		return fmt.Errorf("no lines")
	}
	seen := map[string]bool{}
	for _, l := range lines {
		if l.Qty <= 0 || l.Cents < 0 {
			return fmt.Errorf("bad line %s", l.SKU)
		}
		if seen[l.SKU] {
			return fmt.Errorf("duplicate sku %s", l.SKU)
		}
		seen[l.SKU] = true
	}
	return nil
}

func sortedCopy(lines []Line) []Line {
	out := make([]Line, len(lines))
	copy(out, lines)
	sort.Slice(out, func(i, j int) bool { return out[i].SKU < out[j].SKU })
	return out
}

func sumLines(lines []Line) int {
	total := 0
	for _, l := range lines {
		total += l.Qty * l.Cents
	}
	return total
}

func discountFor(c Customer, subtotal int, coupon string) (int, error) {
	d := 0
	switch strings.ToUpper(coupon) {
	case "":
	case "WELCOME10":
		d = subtotal / 10
	case "BULK25":
		if subtotal > 100000 {
			d = subtotal / 4
		}
	case "FLAT5":
		d = 500
	default:
		return 0, fmt.Errorf("unknown coupon %q", coupon)
	}
	if c.Premium {
		d += subtotal / 20
	}
	return min(d, subtotal), nil
}

func taxRate(region string) float64 {
	switch region {
	case "CA":
		return 0.0725
	case "NY":
		return 0.04
	case "TX":
		return 0.0625
	case "OR":
		return 0
	}
	return 0.05
}

func shippingFor(taxable int) int {
	switch {
	case taxable == 0:
		return 0
	case taxable < 5000:
		return 799
	case taxable < 20000:
		return 399
	}
	return 0
}

func money(c int) string { return fmt.Sprintf("%10.2f", float64(c)/100) }

func render(c Customer, lines []Line, subtotal, discount, tax, shipping int) string {
	var sb strings.Builder
	fmt.Fprintf(&sb, "INVOICE\n=======\nCustomer: %s (%s)\n\n", c.Name, c.Region)
	for _, l := range lines {
		fmt.Fprintf(&sb, "%-12s x%-3d %8.2f\n", l.SKU, l.Qty, float64(l.Qty*l.Cents)/100)
	}
	fmt.Fprintf(&sb, "\nSubtotal: %s\n", money(subtotal))
	if discount > 0 {
		fmt.Fprintf(&sb, "Discount: %s\n", money(-discount))
	}
	total := subtotal - discount + tax + shipping
	fmt.Fprintf(&sb, "Tax:      %s\nShipping: %s\nTotal:    %s\n", money(tax), money(shipping), money(total))
	if total > 100000 {
		sb.WriteString("NOTE: orders over 1000.00 require manual approval\n")
	}
	if c.Premium {
		sb.WriteString("Thank you for being a premium customer\n")
	}
	return sb.String()
}
