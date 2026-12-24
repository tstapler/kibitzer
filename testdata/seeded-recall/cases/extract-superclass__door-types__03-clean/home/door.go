package home

type Door struct {
	Lockable
	Code  string
	Hinge string
}

func (d *Door) Swing() string { return d.Hinge }
