package hotel

type Hotel struct {
	rooms, occupied, floors int
	guests, vip, banned     []string
	lateCheckout            int
	Billing                 Billing
	Staff                   Staff
	Housekeeping            Housekeeping
}

func (h *Hotel) AddGuest(n string) { h.guests = append(h.guests, n) }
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
