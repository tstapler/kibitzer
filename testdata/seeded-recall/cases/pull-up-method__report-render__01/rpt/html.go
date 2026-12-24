package rpt

type HTMLReport struct{ Report }

func (h *HTMLReport) Title() string  { return "== " + h.Name + " ==" }
func (h *HTMLReport) Footer() string { return "rows: " + string(rune('0'+len(h.Rows))) }
func (h *HTMLReport) Render() string { return h.Title() + "<html>" + h.Footer() }
