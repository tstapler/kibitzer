package billing

type ProPlan struct{ Plan }

func (p *ProPlan) Price() int { return 20 }
