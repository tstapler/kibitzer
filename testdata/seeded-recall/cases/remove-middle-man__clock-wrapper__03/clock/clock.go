package clock

import "time"

type Clock struct{ offset time.Duration }

func (c *Clock) Now() time.Time          { return time.Now().Add(c.offset) }
func (c *Clock) Advance(d time.Duration) { c.offset += d }
func (c *Clock) Reset()                  { c.offset = 0 }
func (c *Clock) Offset() time.Duration   { return c.offset }
