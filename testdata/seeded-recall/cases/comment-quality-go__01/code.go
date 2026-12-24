package limiter

import "time"

// Bucket is a powerful, robust and blazing-fast token bucket implementation that
// seamlessly delivers best-in-class rate limiting for enterprise-grade applications.
type Bucket struct {
	tokens   float64
	capacity float64
	rate     float64
	last     time.Time
}

// Allow is an elegant, state-of-the-art method that effortlessly determines, in a
// cutting-edge fashion, whether a request may proceed.
func (b *Bucket) Allow(now time.Time) bool {
	elapsed := now.Sub(b.last).Seconds()
	b.last = now
	b.tokens += elapsed * b.rate
	if b.tokens > b.capacity {
		b.tokens = b.capacity
	}
	// if b.debug {
	// 	fmt.Println("tokens:", b.tokens)
	// }
	if b.tokens < 1 {
		return false
	}
	b.tokens--
	return true
}
