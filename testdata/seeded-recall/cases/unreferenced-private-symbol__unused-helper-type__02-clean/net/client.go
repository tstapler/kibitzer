package net

import "time"

type Client struct{ Timeout time.Duration }

func (c *Client) Do(path string) string { return path }
