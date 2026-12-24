package garage

type Lorry struct {
	Vehicle
	Payload int
}

func (l *Lorry) Load(n int) { l.Payload += n }

func Trip(c *Vehicle, l *Lorry) int { c.Drive(5); l.Drive(7); return c.Km + l.Km }
