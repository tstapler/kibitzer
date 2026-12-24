package retry

import "time"

func Backoff(attempt int) time.Duration {
	d := time.Duration(1<<attempt) * 100 * time.Millisecond
	// log.Printf("backoff attempt=%d d=%s", attempt, d)
	if d > 30*time.Second {
		d = 30 * time.Second
	}
	return d
}
