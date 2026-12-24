package audit

import "time"

type Event struct {
	At     time.Time
	Source string
}

func newEvent(src string) Event { return Event{At: time.Now(), Source: src} }
