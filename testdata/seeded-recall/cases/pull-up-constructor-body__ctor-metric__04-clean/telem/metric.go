package telem

type Metric struct {
	Name   string
	Unit   string
	Labels map[string]string
}

func newMetric(name, unit string) Metric {
	return Metric{Name: name, Unit: unit, Labels: map[string]string{}}
}
