package telem

type Counter struct {
	Metric
	N int
}

func NewCounter(name string) *Counter { return &Counter{Metric: newMetric(name, "1")} }
