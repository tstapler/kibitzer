package pay

type Client struct{ calls int }

func (c *Client) Charge(cents int) error  { c.calls++; return nil }
func (c *Client) Refund(cents int) error  { c.calls++; return nil }
func (c *Client) Void(id string) error    { c.calls++; return nil }
func (c *Client) Status(id string) string { return "ok" }
