package ship

import "m/addr"

type Label struct{ copies int }

func (l *Label) Render(a *addr.Address) string { return a.Render() }

func (l *Label) Copies() int { return l.copies }
