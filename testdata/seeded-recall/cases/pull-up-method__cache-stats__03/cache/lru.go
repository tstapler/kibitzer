package cache

type LRU struct {
	Stats
	order []string
}

func (l *LRU) HitRate() float64 { return float64(l.Hits) / float64(l.Hits+l.Misses+1) }
func (l *LRU) Touch(k string)   { l.order = append(l.order, k) }
