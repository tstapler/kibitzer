package retry

import "time"

func Backoff(attempt int) time.Duration {
	d := time.Duration(1<<attempt) * 100 * time.Millisecond
	// cap keeps a long outage from stalling shutdown
	if d > 30*time.Second {
		d = 30 * time.Second
	}
	return d
}
