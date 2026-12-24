package ctl

type Control struct{ ID string }

func (c *Control) Focus() string { return "focus:" + c.ID }
