package limiter

import "time"

// Bucket is a token bucket; tokens refill continuously at rate per second up to capacity.
type Bucket struct {
	tokens   float64
	capacity float64
	rate     float64
	last     time.Time
}

// Allow reports whether one token was available at now and consumes it if so.
func (b *Bucket) Allow(now time.Time) bool {
	elapsed := now.Sub(b.last).Seconds()
	b.last = now
	b.tokens += elapsed * b.rate
	if b.tokens > b.capacity {
		b.tokens = b.capacity
	}
	if b.tokens < 1 {
		return false
	}
	b.tokens--
	return true
}
