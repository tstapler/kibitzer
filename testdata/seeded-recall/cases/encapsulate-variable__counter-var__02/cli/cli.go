package cli

import "m/stats"

func Reset() int { n := stats.Hits; stats.Hits = 0; return n }
