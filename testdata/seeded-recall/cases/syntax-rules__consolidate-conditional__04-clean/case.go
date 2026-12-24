package triage

type Ticket struct {
	Severity int
	Customer string
	Age      int
	Security bool
}

// NeedsPage reports whether on-call should be paged.
func NeedsPage(t Ticket, vip map[string]bool) bool {
	return t.Severity >= 4 ||
		t.Security ||
		(vip[t.Customer] && t.Severity >= 2) ||
		(t.Age > 48 && t.Severity >= 3)
}
