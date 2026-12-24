package home

type Door struct {
	locked bool
	Code   string
	Hinge  string
}

func (d *Door) Lock()          { d.locked = true }
func (d *Door) Unlock()        { d.locked = false }
func (d *Door) IsLocked() bool { return d.locked }
func (d *Door) Swing() string  { return d.Hinge }
