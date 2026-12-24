package fetch

import (
	"errors"
	"net/http"
	"time"
)

func attempt(c *http.Client, url string) (*http.Response, error) {
	resp, err := c.Get(url)
	if err != nil {
		return nil, err
	}
	if resp.StatusCode == 429 {
		resp.Body.Close()
		time.Sleep(time.Second)
		return nil, errors.New("rate limited")
	}
	if resp.StatusCode >= 500 {
		resp.Body.Close()
		return nil, errors.New(resp.Status)
	}
	return resp, nil
}

func GetWithRetry(c *http.Client, url string, tries int) (*http.Response, error) {
	var lastErr error
	for i := 0; i < tries; i++ {
		resp, err := attempt(c, url)
		if err == nil {
			return resp, nil
		}
		lastErr = err
	}
	return nil, lastErr
}
