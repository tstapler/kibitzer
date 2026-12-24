package hotel

type Hotel struct {
	rooms, occupied, floors          int
	guests, vip, banned              []string
	rate, taxRate, discount, deposit float64
	revenue, refunds, outstanding    float64
	cleaners, porters, managers      []string
	cleaned, dirty, maintenance      map[int]bool
	shiftStart, shiftEnd             int
	breakfastCount, lateCheckout     int
}

func (h *Hotel) AddGuest(n string) { h.guests = append(h.guests, n) }
func (h *Hotel) AddVIP(n string)   { h.vip = append(h.vip, n) }
func (h *Hotel) Ban(n string)      { h.banned = append(h.banned, n) }
func (h *Hotel) IsBanned(n string) bool {
	for _, b := range h.banned {
		if b == n {
			return true
		}
	}
	return false
}
func (h *Hotel) CheckIn(n string) bool {
	if h.IsBanned(n) || h.occupied >= h.rooms {
		return false
	}
	h.occupied++
	h.AddGuest(n)
	return true
}
func (h *Hotel) CheckOut()          { h.occupied--; h.lateCheckout++ }
func (h *Hotel) Occupancy() float64 { return float64(h.occupied) / float64(h.rooms) }
func (h *Hotel) Price(nights int) float64 {
	return float64(nights) * h.rate * (1 - h.discount) * (1 + h.taxRate)
}
func (h *Hotel) Charge(nights int)       { h.revenue += h.Price(nights) }
func (h *Hotel) Refund(a float64)        { h.refunds += a; h.revenue -= a }
func (h *Hotel) TakeDeposit()            { h.deposit += h.rate }
func (h *Hotel) Bill(nights int)         { h.outstanding += h.Price(nights) }
func (h *Hotel) Settle(a float64)        { h.outstanding -= a }
func (h *Hotel) NetRevenue() float64     { return h.revenue - h.refunds }
func (h *Hotel) HireCleaner(n string)    { h.cleaners = append(h.cleaners, n) }
func (h *Hotel) HirePorter(n string)     { h.porters = append(h.porters, n) }
func (h *Hotel) HireManager(n string)    { h.managers = append(h.managers, n) }
func (h *Hotel) OnShift(t int) bool      { return t >= h.shiftStart && t < h.shiftEnd }
func (h *Hotel) MarkDirty(r int)         { h.dirty[r] = true; h.cleaned[r] = false }
func (h *Hotel) MarkClean(r int)         { h.cleaned[r] = true; h.dirty[r] = false }
func (h *Hotel) Maintain(r int)          { h.maintenance[r] = true }
func (h *Hotel) Fixed(r int)             { h.maintenance[r] = false }
func (h *Hotel) DirtyCount() int         { return len(h.dirty) }
func (h *Hotel) ServeBreakfast()         { h.breakfastCount++ }
func (h *Hotel) StaffCount() int         { return len(h.cleaners) + len(h.porters) + len(h.managers) }
func (h *Hotel) FloorLoad(f int) float64 { return float64(h.occupied) / float64(h.floors*(f+1)) }
func (h *Hotel) VIPRatio() float64       { return float64(len(h.vip)) / float64(len(h.guests)+1) }
func (h *Hotel) LateRatio() float64      { return float64(h.lateCheckout) / float64(len(h.guests)+1) }
