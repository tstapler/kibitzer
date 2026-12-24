package home

type Window struct {
	Lockable
	Panes int
}

func (w *Window) Tilt() int { return w.Panes }
