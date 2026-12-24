package metrics

import "fmt"

type Counter struct{ Hits, Misses uint64 }

// Summary renders cache health for a dashboard line.
func Summary(c Counter) string {
	total := c.Hits + c.Misses
	if total == 0 {
		return "cache: idle"
	}
	hitRate := float64(c.Hits) / float64(total)
	if hitRate < 0.5 {
		return fmt.Sprintf("cache: cold (%.1f%% hit rate)", hitRate*100)
	}
	return fmt.Sprintf("cache: warm (%.1f%% hit rate)", hitRate*100)
}
