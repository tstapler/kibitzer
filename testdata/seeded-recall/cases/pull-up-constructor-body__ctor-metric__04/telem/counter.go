package telem

type Counter struct {
	Metric
	N int
}

func NewCounter(name string) *Counter {
	c := &Counter{}
	c.Name = name
	c.Unit = "1"
	c.Labels = map[string]string{}
	return c
}
