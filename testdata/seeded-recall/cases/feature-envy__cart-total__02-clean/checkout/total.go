package checkout

import "m/cart"

type Summary struct{ lines int }

func (s *Summary) Total(c *cart.Cart) float64 { return c.Total() }

func (s *Summary) Lines() int { return s.lines }
