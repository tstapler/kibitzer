package cache

type Stats struct{ Hits, Misses int }

func (s *Stats) HitRate() float64 { return float64(s.Hits) / float64(s.Hits+s.Misses+1) }
