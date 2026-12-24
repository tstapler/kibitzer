package metrics

import "fmt"

type Counter struct{ Hits, Misses uint64 }

// Summary renders cache health for a dashboard line.
func Summary(c Counter) string {
	if c.Hits+c.Misses == 0 {
		return "cache: idle"
	}
	if float64(c.Hits)/float64(c.Hits+c.Misses) < 0.5 {
		return fmt.Sprintf("cache: cold (%.1f%% hit rate)", float64(c.Hits)/float64(c.Hits+c.Misses)*100)
	}
	return fmt.Sprintf("cache: warm (%.1f%% hit rate)", float64(c.Hits)/float64(c.Hits+c.Misses)*100)
}
