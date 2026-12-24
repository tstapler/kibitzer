package ship

import "m/addr"

type Label struct{ copies int }

func (l *Label) Render(a *addr.Address) string {
	s := a.Name + "\n" + a.Street + "\n" + a.City + ", " + a.State + " " + a.Zip
	if a.Country != "US" {
		s += "\n" + a.Country
	}
	return s
}

func (l *Label) Copies() int { return l.copies }
