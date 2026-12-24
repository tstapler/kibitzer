package ctl

type Control struct{ ID string }

func (c *Control) Focus() string   { return "focus:" + c.ID }
func (c *Control) Tooltip() string { return "tip for " + c.ID }
