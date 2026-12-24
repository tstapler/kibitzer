package cli

import "m/stats"

func Reset() int { return stats.Take() }
