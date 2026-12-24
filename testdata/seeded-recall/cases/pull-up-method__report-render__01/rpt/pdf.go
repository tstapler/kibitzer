package rpt

type PDFReport struct{ Report }

func (p *PDFReport) Title() string  { return "== " + p.Name + " ==" }
func (p *PDFReport) Footer() string { return "rows: " + string(rune('0'+len(p.Rows))) }
func (p *PDFReport) Render() string { return p.Title() + "[pdf]" + p.Footer() }
