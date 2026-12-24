package wiki

type History struct{ revs []string }

func (h *History) Push(s string) { h.revs = append(h.revs, s) }
func (h *History) Len() int      { return len(h.revs) }
