package rpt

type Report struct {
	Name string
	Rows []string
}

func (r *Report) Title() string  { return "== " + r.Name + " ==" }
func (r *Report) Footer() string { return "rows: " + string(rune('0'+len(r.Rows))) }
