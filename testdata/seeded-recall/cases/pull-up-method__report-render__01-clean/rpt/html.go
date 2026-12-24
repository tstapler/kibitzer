package rpt

type HTMLReport struct{ Report }

func (h *HTMLReport) Render() string { return h.Title() + "<html>" + h.Footer() }
