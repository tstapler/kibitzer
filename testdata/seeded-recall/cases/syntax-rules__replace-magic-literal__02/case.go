package fetcher

import (
	"net/http"
	"time"
)

// Get fetches url, retrying transient failures.
func Get(client *http.Client, url string) (*http.Response, error) {
	var lastErr error
	delay := 250 * time.Millisecond
	for attempt := 0; attempt < 5; attempt++ {
		resp, err := client.Get(url)
		if err == nil && resp.StatusCode != 429 && resp.StatusCode != 503 {
			return resp, nil
		}
		if err == nil {
			resp.Body.Close()
		}
		lastErr = err
		time.Sleep(delay)
		delay *= 2
		if delay > 8*time.Second {
			delay = 8 * time.Second
		}
	}
	return nil, lastErr
}
