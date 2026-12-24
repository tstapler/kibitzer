package rpt

type PDFReport struct{ Report }

func (p *PDFReport) Render() string { return p.Title() + "[pdf]" + p.Footer() }
