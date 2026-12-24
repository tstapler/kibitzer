package net

import "time"

type Client struct{ Timeout time.Duration }

func (c *Client) Do(path string) string { return path }

type retryPolicy struct {
	max     int
	backoff time.Duration
}

func newRetryPolicy(max int) *retryPolicy { return &retryPolicy{max: max, backoff: time.Second} }

func (r *retryPolicy) next(attempt int) time.Duration {
	return r.backoff * time.Duration(1<<attempt)
}
