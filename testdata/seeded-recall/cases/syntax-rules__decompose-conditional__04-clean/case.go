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

func qualifiesForAir(o Order) bool {
	return o.Express && o.WeightKg < 20 && !o.International
}

func airPlan(o Order) Plan {
	p := Plan{Carrier: "AirNow", Days: 1, Labels: []string{"PRIORITY"}}
	for _, it := range o.Items {
		p.Labels = append(p.Labels, "ITEM:"+it)
	}
	return p
}

func groundPlan(o Order) Plan {
	p := Plan{Carrier: "GroundCo", Days: 5}
	if o.International {
		p.Days += 7
		p.Labels = append(p.Labels, "CUSTOMS")
	}
	if o.WeightKg >= 20 {
		p.Labels = append(p.Labels, "HEAVY")
	}
	return p
}

// Route chooses carrier and labels for an order.
func Route(o Order) Plan {
	if qualifiesForAir(o) {
		return airPlan(o)
	}
	return groundPlan(o)
}
