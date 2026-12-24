package hotel

type Billing struct {
	rate, taxRate, discount, deposit float64
	revenue, refunds, outstanding    float64
}

func (b *Billing) Price(nights int) float64 {
	return float64(nights) * b.rate * (1 - b.discount) * (1 + b.taxRate)
}
func (b *Billing) Charge(nights int) { b.revenue += b.Price(nights) }
func (b *Billing) Refund(a float64)  { b.refunds += a; b.revenue -= a }
func (b *Billing) TakeDeposit()      { b.deposit += b.rate }
func (b *Billing) Bill(nights int)   { b.outstanding += b.Price(nights) }
func (b *Billing) Settle(a float64)  { b.outstanding -= a }
func (b *Billing) Net() float64      { return b.revenue - b.refunds }
