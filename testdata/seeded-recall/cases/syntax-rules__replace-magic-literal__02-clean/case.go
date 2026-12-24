package fetcher

import (
	"net/http"
	"time"
)

const (
	maxAttempts  = 5
	initialDelay = 250 * time.Millisecond
	maxDelay     = 8 * time.Second
	backoffRatio = 2
)

// Get fetches url, retrying transient failures.
func Get(client *http.Client, url string) (*http.Response, error) {
	var lastErr error
	delay := initialDelay
	for attempt := 0; attempt < maxAttempts; attempt++ {
		resp, err := client.Get(url)
		if err == nil && resp.StatusCode != http.StatusTooManyRequests && resp.StatusCode != http.StatusServiceUnavailable {
			return resp, nil
		}
		if err == nil {
			resp.Body.Close()
		}
		lastErr = err
		time.Sleep(delay)
		delay *= backoffRatio
		if delay > maxDelay {
			delay = maxDelay
		}
	}
	return nil, lastErr
}
