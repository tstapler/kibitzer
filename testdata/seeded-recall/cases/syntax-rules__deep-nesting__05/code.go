package fetch

import (
	"errors"
	"net/http"
	"time"
)

func GetWithRetry(c *http.Client, url string, tries int) (*http.Response, error) {
	var lastErr error
	for i := 0; i < tries; i++ {
		resp, err := c.Get(url)
		if err == nil {
			if resp.StatusCode < 500 {
				if resp.StatusCode == 429 {
					resp.Body.Close()
					time.Sleep(time.Second)
					lastErr = errors.New("rate limited")
				} else {
					return resp, nil
				}
			} else {
				resp.Body.Close()
				lastErr = errors.New(resp.Status)
			}
		} else {
			lastErr = err
		}
	}
	return nil, lastErr
}
