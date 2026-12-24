package telem

type Gauge struct {
	Metric
	V float64
}

func NewGauge(name, unit string) *Gauge {
	g := &Gauge{}
	g.Name = name
	g.Unit = unit
	g.Labels = map[string]string{}
	return g
}
