package telem

type Gauge struct {
	Metric
	V float64
}

func NewGauge(name, unit string) *Gauge { return &Gauge{Metric: newMetric(name, unit)} }
