package volume

type Knob struct{ level int }

func (k *Knob) Set(v int) { k.level = k.limit(v) }

func (k *Knob) limit(v int) int { return clampInt(v, 0, 100) }

func clampInt(v, lo, hi int) int {
	if v < lo {
		return lo
	}
	if v > hi {
		return hi
	}
	return v
}
