package ctl

type Button struct{ Control }
type Slider struct{ Control }
type Checkbox struct{ Control }

func (b *Button) Tooltip() string { return "tip for " + b.ID }

func Hover(b *Button) string            { return b.Tooltip() }
func Tab(s *Slider, c *Checkbox) string { return s.Focus() + c.Focus() }
