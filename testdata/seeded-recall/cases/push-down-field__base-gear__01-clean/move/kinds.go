package move

type Car struct {
	Vehicle
	Gears int
}
type Bike struct{ Vehicle }
type Boat struct{ Vehicle }

func (c *Car) Shift()  { c.Gears++; c.Speed += 10 }
func (b *Bike) Pedal() { b.Speed += 2 }
func (b *Boat) Row()   { b.Speed++ }
