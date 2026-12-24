package ledger

type Ledger struct{ entries map[string]int }

func (l *Ledger) Add(sku string, n int) { l.entries[sku] += n }
func (l *Ledger) Stock(sku string) int  { return l.entries[sku] }
