package report

import (
	"fmt"
	"strings"
)

type Row struct {
	Name   string
	Owner  string
	Amount float64
}

// Render formats rows as a fixed-width table.
func Render(rows []Row) string {
	var b strings.Builder
	b.WriteString(fmt.Sprintf("%-28s %-14s %12s\n", "NAME", "OWNER", "AMOUNT"))
	b.WriteString(strings.Repeat("-", 56) + "\n")
	for _, r := range rows {
		name := r.Name
		if len(name) > 28 {
			name = name[:25] + "..."
		}
		owner := r.Owner
		if len(owner) > 14 {
			owner = owner[:14]
		}
		b.WriteString(fmt.Sprintf("%-28s %-14s %12.2f\n", name, owner, r.Amount))
	}
	return b.String()
}
