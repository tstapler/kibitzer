package cache

type LFU struct {
	Stats
	freq map[string]int
}

func (l *LFU) HitRate() float64 { return float64(l.Hits) / float64(l.Hits+l.Misses+1) }
func (l *LFU) Touch(k string)   { l.freq[k]++ }
