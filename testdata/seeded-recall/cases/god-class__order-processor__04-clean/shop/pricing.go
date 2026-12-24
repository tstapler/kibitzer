package shop

type Pricing struct {
	prices  map[string]float64
	coupons map[string]float64
	taxRate float64
}

func (p *Pricing) Subtotal(sku string, q int) float64 { return p.prices[sku] * float64(q) }
func (p *Pricing) Coupon(c string, v float64) float64 { return v * (1 - p.coupons[c]) }
func (p *Pricing) Tax(v float64) float64              { return v * p.taxRate }
