package home

type Window struct {
	locked bool
	Panes  int
}

func (w *Window) Lock()          { w.locked = true }
func (w *Window) Unlock()        { w.locked = false }
func (w *Window) IsLocked() bool { return w.locked }
func (w *Window) Tilt() int      { return w.Panes }
