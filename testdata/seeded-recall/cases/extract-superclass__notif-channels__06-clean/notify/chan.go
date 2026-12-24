package notify

type Chan struct {
	Enabled bool
	Retries int
}

func (c *Chan) Attempt() bool { c.Retries++; return c.Enabled && c.Retries < 4 }
