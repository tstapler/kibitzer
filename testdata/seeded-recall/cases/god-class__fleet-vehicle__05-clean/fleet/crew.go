package fleet

type Crew struct {
	driver     string
	shifts     []string
	hoursToday float64
}

func (c *Crew) Assign(d string)    { c.driver = d; c.shifts = append(c.shifts, d) }
func (c *Crew) Unassign()          { c.driver = "" }
func (c *Crew) LogHours(h float64) { c.hoursToday += h }
func (c *Crew) Overtime() bool     { return c.hoursToday > 10 }
func (c *Crew) DriverCount() int   { return len(c.shifts) }
