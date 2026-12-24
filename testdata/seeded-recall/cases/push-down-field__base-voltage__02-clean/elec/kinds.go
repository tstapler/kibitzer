package elec

type Charger struct {
	Device
	Voltage float64
}
type Lamp struct{ Device }
type Fan struct{ Device }

func (c *Charger) Amps() float64 { return float64(c.Watts) / c.Voltage }
func (l *Lamp) Power() int       { return l.Watts }
func (f *Fan) Power() int        { return f.Watts * 2 }
