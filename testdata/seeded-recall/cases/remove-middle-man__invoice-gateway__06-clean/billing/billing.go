package billing

import "m/pay"

func StatusWithRetry(c *pay.Client, id string) string {
	for i := 0; i < 3; i++ {
		if s := c.Status(id); s != "" {
			return s
		}
	}
	return "unknown"
}
