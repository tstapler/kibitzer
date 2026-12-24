package history

type Entry struct {
	Cmd string
	At  int64
}

type History struct {
	entries []Entry
	limit   int
}

func (h *History) Push(e Entry) {
	h.entries = append(h.entries, e)
	if len(h.entries) > h.limit {
		h.entries = h.entries[1:]
	}
}

func (h *History) Recent(n int) []Entry {
	if n > len(h.entries) {
		n = len(h.entries)
	}
	out := make([]Entry, n)
	copy(out, h.entries[len(h.entries)-n:])
	return out
}
