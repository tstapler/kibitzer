package home

type Lockable struct{ locked bool }

func (l *Lockable) Lock()          { l.locked = true }
func (l *Lockable) Unlock()        { l.locked = false }
func (l *Lockable) IsLocked() bool { return l.locked }
