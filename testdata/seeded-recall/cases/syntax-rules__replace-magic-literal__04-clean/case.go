package report

import (
	"fmt"
	"strings"
)

const (
	nameWidth  = 28
	ownerWidth = 14
	amountWide = 12
	ellipsis   = "..."
	ruleWidth  = nameWidth + ownerWidth + amountWide + 2
)

type Row struct {
	Name   string
	Owner  string
	Amount float64
}

// Render formats rows as a fixed-width table.
func Render(rows []Row) string {
	var b strings.Builder
	b.WriteString(fmt.Sprintf("%-*s %-*s %*s\n", nameWidth, "NAME", ownerWidth, "OWNER", amountWide, "AMOUNT"))
	b.WriteString(strings.Repeat("-", ruleWidth) + "\n")
	for _, r := range rows {
		name := r.Name
		if len(name) > nameWidth {
			name = name[:nameWidth-len(ellipsis)] + ellipsis
		}
		owner := r.Owner
		if len(owner) > ownerWidth {
			owner = owner[:ownerWidth]
		}
		b.WriteString(fmt.Sprintf("%-*s %-*s %*.2f\n", nameWidth, name, ownerWidth, owner, amountWide, r.Amount))
	}
	return b.String()
}
