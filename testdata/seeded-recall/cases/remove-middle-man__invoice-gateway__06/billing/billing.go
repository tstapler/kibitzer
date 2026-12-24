package billing

import "m/pay"

type Billing struct{ c *pay.Client }

func (b *Billing) Charge(cents int) error { return b.c.Charge(cents) }
func (b *Billing) Refund(cents int) error { return b.c.Refund(cents) }
func (b *Billing) Void(id string) error   { return b.c.Void(id) }

func (b *Billing) Status(id string) string {
	for i := 0; i < 3; i++ {
		if s := b.c.Status(id); s != "" {
			return s
		}
	}
	return "unknown"
}
