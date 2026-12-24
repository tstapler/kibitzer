package level

import "log"

func Label(n int) string {
	switch {
	case n < 10:
		return "low"
	case n < 100:
		return "mid"
	default:
		return "high"
	}
	log.Printf("unclassified %d", n)
	return "unknown"
}
