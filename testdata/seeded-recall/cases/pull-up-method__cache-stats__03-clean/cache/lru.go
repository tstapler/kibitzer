package cache

type LRU struct {
	Stats
	order []string
}

func (l *LRU) Touch(k string) { l.order = append(l.order, k) }
