package cache

type LFU struct {
	Stats
	freq map[string]int
}

func (l *LFU) Touch(k string) { l.freq[k]++ }
