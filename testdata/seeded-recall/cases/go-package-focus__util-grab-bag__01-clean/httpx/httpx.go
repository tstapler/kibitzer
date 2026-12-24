package httpx

import "net/http"

func Retry(url string, n int) (*http.Response, error) {
	var err error
	for i := 0; i < n; i++ {
		var r *http.Response
		if r, err = http.Get(url); err == nil {
			return r, nil
		}
	}
	return nil, err
}
