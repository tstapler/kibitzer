package triage

type Ticket struct {
	Severity int
	Customer string
	Age      int
	Security bool
}

// NeedsPage reports whether on-call should be paged.
func NeedsPage(t Ticket, vip map[string]bool) bool {
	page := false
	if t.Severity >= 4 {
		page = true
	} else if t.Security {
		page = true
	} else if vip[t.Customer] && t.Severity >= 2 {
		page = true
	} else if t.Age > 48 && t.Severity >= 3 {
		page = true
	}
	return page
}
