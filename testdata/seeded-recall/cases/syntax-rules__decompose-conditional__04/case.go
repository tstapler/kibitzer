package fulfil

type Order struct {
	Express       bool
	WeightKg      float64
	International bool
	Items         []string
}

type Plan struct {
	Carrier string
	Labels  []string
	Days    int
}

// Route chooses carrier and labels for an order.
func Route(o Order) Plan {
	var p Plan
	if o.Express && o.WeightKg < 20 && !o.International {
		p.Carrier = "AirNow"
		p.Days = 1
		p.Labels = append(p.Labels, "PRIORITY")
		for _, it := range o.Items {
			p.Labels = append(p.Labels, "ITEM:"+it)
		}
	} else {
		p.Carrier = "GroundCo"
		p.Days = 5
		if o.International {
			p.Days += 7
			p.Labels = append(p.Labels, "CUSTOMS")
		}
		if o.WeightKg >= 20 {
			p.Labels = append(p.Labels, "HEAVY")
		}
	}
	return p
}
