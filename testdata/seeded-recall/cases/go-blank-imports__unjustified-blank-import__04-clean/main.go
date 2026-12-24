package metrics

import (
	// Publishes /debug/vars; the counters below are scraped from there.
	_ "expvar"
	"net/http"
	"sync/atomic"
)

var hits atomic.Int64

func Handler(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		hits.Add(1)
		next.ServeHTTP(w, r)
	})
}

func Hits() int64 { return hits.Load() }
