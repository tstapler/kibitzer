package shop

type OrderProcessor struct {
	stock          map[string]int
	prices         map[string]float64
	coupons        map[string]float64
	shipRates      map[string]float64
	carrier        string
	smtpHost, from string
	sent           []string
	errors         []string
	taxRate        float64
	maxQty         int
}

func (p *OrderProcessor) Validate(sku string, q int) bool {
	if q <= 0 || q > p.maxQty {
		p.errors = append(p.errors, "qty")
		return false
	}
	return p.stock[sku] >= q
}
func (p *OrderProcessor) Errors() []string                   { return p.errors }
func (p *OrderProcessor) Subtotal(sku string, q int) float64 { return p.prices[sku] * float64(q) }
func (p *OrderProcessor) Coupon(c string, v float64) float64 { return v * (1 - p.coupons[c]) }
func (p *OrderProcessor) Tax(v float64) float64              { return v * p.taxRate }
func (p *OrderProcessor) Reserve(sku string, q int)          { p.stock[sku] -= q }
func (p *OrderProcessor) Restock(sku string, q int)          { p.stock[sku] += q }
func (p *OrderProcessor) Low(sku string) bool                { return p.stock[sku] < 5 }
func (p *OrderProcessor) ShipCost(zone string) float64       { return p.shipRates[zone] }
func (p *OrderProcessor) SetCarrier(c string)                { p.carrier = c }
func (p *OrderProcessor) Label(zone string) string           { return p.carrier + ":" + zone }
func (p *OrderProcessor) Email(to, body string)              { p.sent = append(p.sent, p.from+">"+to+":"+body) }
func (p *OrderProcessor) Receipt(to string, v float64)       { p.Email(to, "total"); _ = v }
func (p *OrderProcessor) Outbox() int                        { return len(p.sent) }
